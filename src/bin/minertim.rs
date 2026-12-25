use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use minertim::donate;
use minertim::pool_connection::{parse_cert_fingerprints, CertPins, WorkerIdentity};
use minertim::miner::{HashrateSnapshot, Miner};

mod keep_awake;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_secs()
        .init();

    let args: Vec<String> = std::env::args().collect();
    let help = args.iter().any(|a| a == "--help" || a == "-h");

    // Before the usage checks: `--version` is valid as the only argument.
    if !help && version_requested(&args) {
        println!("minertim {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.len() < 3 || help {
        eprintln!("MinerTim - Monero (XMR) CPU miner (pure Rust, rx/0 full mode)");
        eprintln!();
        eprintln!("Usage: {} <pool:port|stratum+tcp://pool:port|stratum+ssl://pool:port> <wallet> [threads] [--donate-level N] [--native-loop on|off]", args[0]);
        eprintln!("       {:width$}  [--verify-shares on|off] [--tls-fingerprint <sha256-hex>[,<sha256-hex>...]]", "", width = args[0].len());
        eprintln!("       {:width$}  [--pass <s>] [--rig-id <s>] [--backup-pool <addr>]...", "", width = args[0].len());
        eprintln!("       {:width$}  [--keep-awake] [--version]", "", width = args[0].len());
        eprintln!();
        eprintln!("Examples:");
        eprintln!("  {} monerohash.com:9999 4...address 4", args[0]);
        eprintln!("  {} pool.hashvault.pro:443 4...address --donate-level 1", args[0]);
        eprintln!("  {} pool.hashvault.pro:443 4...address --tls-fingerprint a1b2...  # self-signed pool", args[0]);
        eprintln!("  {} pool.supportxmr.com:443 4...address --tls-fingerprint a1b2...,c3d4...,e5f6...  # one pin per server", args[0]);
        eprintln!("  {} stratum+tcp://127.0.0.1:3333 4...address  # local P2Pool (plaintext)", args[0]);
        eprintln!();
        eprintln!("Arguments:");
        eprintln!("  pool:port    Mining pool address with port: pool:port, or stratum+tcp://pool:port /");
        eprintln!("               stratum+ssl://pool:port to choose plaintext or TLS explicitly");
        eprintln!("               (otherwise TLS is guessed from the port)");
        eprintln!("  wallet       Monero wallet address");
        eprintln!("  threads      Number of mining threads (default: {} = cores minus one,",
            minertim::miner::recommended_thread_count());
        eprintln!("               leaving a core for the pool receiver; max: {}). Using all",
            thread::available_parallelism().map(|n| n.get()).unwrap_or(4));
        eprintln!("               cores raises hashrate marginally but causes stale-share rejects.");
        eprintln!("  --donate-level N  Percent of mining time donated (default: {}, min: {}).",
            donate::DEFAULT_DONATE_LEVEL, donate::MIN_DONATE_LEVEL);
        eprintln!("                    Split 50/50 between the MinerTim author and XMRig.");
        eprintln!("  --pass <s>        Login password (default: x). Many pools read it as the");
        eprintln!("                    worker name. Also MINERTIM_PASS.");
        eprintln!("  --rig-id <s>      Rig identifier sent at login (default: not sent).");
        eprintln!("                    Also MINERTIM_RIG_ID. Neither is sent during donation time.");
        eprintln!("                    An empty value is ignored with a warning.");
        eprintln!("  --keep-awake      Stop an idle Mac from sleeping while the miner runs (default:");
        eprintln!("                    off; takes no value). The display may still sleep. Closing");
        eprintln!("                    the lid and running on battery are not covered. macOS only.");
        eprintln!("                    Also MINERTIM_KEEP_AWAKE=on|off.");
        eprintln!("  --version         Print the version and exit.");
        eprintln!("  --backup-pool <addr>  Pool to fail over to, written like <pool:port>. Repeat it");
        eprintln!("                    for several, in order. After 3 failed reconnects in a row");
        eprintln!("                    the miner moves to the next pool, wrapping around, and");
        eprintln!("                    stays there until it fails too. At startup each is tried");
        eprintln!("                    once. Wallet, pass, rig-id and pins are shared. Also");
        eprintln!("                    MINERTIM_BACKUP_POOLS (comma-separated; flags replace it).");
        eprintln!("  --tls-fingerprint <sha256-hex>[,<sha256-hex>...]");
        eprintln!("                    Pin the pool's TLS certificate by its SHA-256 fingerprint,");
        eprintln!("                    64 hex characters (colons optional). Also settable via");
        eprintln!("                    MINERTIM_TLS_FINGERPRINT.");
        eprintln!("                    Several pins: comma-separated; a certificate matching any of them is accepted.");
        eprintln!();
        eprintln!("                    By DEFAULT, certificates are fully verified: trust chain,");
        eprintln!("                    hostname and expiry. Use a pin only for pools that cannot");
        eprintln!("                    satisfy that — several Monero pools ship a self-signed");
        eprintln!("                    certificate named CN=mining.pool or CN=mining.proxy, which");
        eprintln!("                    fails on both trust and hostname. A pin still authenticates:");
        eprintln!("                    it accepts only the pinned certificates and rejects a substitute.");
        eprintln!();
        eprintln!("                    Read a pool's fingerprint with:");
        eprintln!("                      openssl s_client -connect <host>:<port> -servername <host> \\");
        eprintln!("                        </dev/null 2>/dev/null | openssl x509 -noout -fingerprint -sha256");
        eprintln!();
        eprintln!("                    Two caveats. You are trusting whatever you saw the first");
        eprintln!("                    time, so read it from a network you trust. And a pin breaks");
        eprintln!("                    when the pool renews — expected for Let's Encrypt pools,");
        eprintln!("                    which rotate every ~90 days, and for some self-signed ones");
        eprintln!("                    too (supportxmr's are valid one year). A pool behind several");
        eprintln!("                    servers may need one pin per server.");
        eprintln!("  --native-loop on|off  Use the native-loop JIT (default: on). Also settable");
        eprintln!("                    via MINERTIM_NATIVE_LOOP=0/1. This is a fallback switch:");
        eprintln!("                    if shares start being rejected, turn it off and restart to");
        eprintln!("                    rule the JIT out without rebuilding. aarch64 rx/0 full mode");
        eprintln!("                    only; ignored everywhere else.");
        eprintln!("  --verify-shares on|off  Re-check every candidate share on the reference");
        eprintln!("                    path before submitting, and withhold any the two paths");
        eprintln!("                    disagree on (default: on). Costs ~0.005% of mining time");
        eprintln!("                    because shares are rare. Catches faults in the native-loop");
        eprintln!("                    machinery; both paths share an instruction generator, so a");
        eprintln!("                    fault common to both would pass. Also MINERTIM_VERIFY_SHARES.");
        eprintln!();
        eprintln!("Switch values (--native-loop, --verify-shares):");
        eprintln!("  on/off, true/false, yes/no, 1/0. An empty value is treated as unset: it is");
        eprintln!("  ignored with a warning rather than overriding an earlier setting, so");
        eprintln!("  `--native-loop \"$VAR\"` with $VAR unset will not silently undo one, and");
        eprintln!("  neither will `MINERTIM_NATIVE_LOOP=\"$VAR\"` if $VAR is empty.");
        std::process::exit(if args.len() < 3 { 1 } else { 0 });
    }

    // Before anything below can log: the pool and wallet are logged, and
    // `--pass=...` in either position would be logged with them.
    if let Err(e) = check_positionals(&args) {
        eprintln!("{e}");
        std::process::exit(2);
    }
    let threads = match check_args(&args) {
        Ok(threads) => threads.unwrap_or_else(minertim::miner::recommended_thread_count),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let pool = &args[1];
    let wallet = &args[2];
    // Before the option parsers, which can log warnings of their own.
    let wallet_check = check_wallet(wallet);
    if wallet_check == WalletCheck::Unset {
        eprintln!(
            "Usage error: the <wallet> argument is not set. Use your own Monero wallet \
             address (WALLET in mining.conf). See --help."
        );
        std::process::exit(2);
    }
    let donate_level = parse_donate_level(&args);
    let tls_fingerprint = match parse_tls_fingerprint(&args) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let native_loop = parse_native_loop(&args);
    let verify_shares = parse_verify_shares(&args);
    let identity = parse_worker_identity(&args);
    let backup_pools = match parse_backup_pools_with(
        &args,
        std::env::var("MINERTIM_BACKUP_POOLS").ok().as_deref(),
    ) {
        Ok(pools) => pools,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    let mining_active = Arc::new(AtomicBool::new(false));

    // Set up Ctrl+C handler
    let shutdown = mining_active.clone();
    ctrlc::set_handler(move || {
        if !shutdown.load(Ordering::SeqCst) {
            // Already stopped or not started
            std::process::exit(0);
        }
        eprintln!("\nShutting down...");
        shutdown.store(false, Ordering::SeqCst);
    })
    .expect("Failed to set Ctrl+C handler");

    // Emitted at info, which is the default filter — but it is NOT
    // unconditional, and an earlier comment wrongly said so: `RUST_LOG=warn`
    // suppresses it. The warnings below fire only in the non-default direction,
    // so at that level the state is again inferable from the absence of a line.
    // Anyone running at warn should read the switch back from their own config.
    log::info!("MinerTim {}", env!("CARGO_PKG_VERSION"));
    log::info!("{}", startup_state_line(native_loop, verify_shares, cfg!(target_arch = "aarch64")));

    let mut miner = Miner::new(mining_active.clone());
    miner.set_native_loop(native_loop);
    miner.set_verify_shares(verify_shares);
    miner.set_worker_identity(identity);
    miner.set_backup_pools(backup_pools);
    // `native_requested_here` is still only one of the guard's four terms — the
    // other three are not knowable in `main`. That is fine for a warning whose
    // point is that the operator switched off their own safety net: it errs
    // conservative (it can fire when the native loop turns out not to be
    // running, never the reverse). The wording says "requested on" rather than
    // "is on" so that this line does not repeat the claim issue #4 was about.
    let native_requested_here = native_loop && cfg!(target_arch = "aarch64");
    if !verify_shares && native_requested_here {
        log::warn!(
            "Share verification DISABLED while the native-loop JIT is requested on. A \
             native-loop defect would now be submitted to the pool as a wrong \
             share instead of being withheld, and the only symptom would be \
             rejects climbing on the pool side."
        );
    }
    if !native_loop {
        // Logged at warn, not info: this halves nothing and breaks nothing, but
        // it silently gives up ~7% hashrate, and someone who set it during an
        // incident should not discover it months later in a config file.
        log::warn!("{}", native_loop_disabled_warning_for_target());
    }
    // Before `initialize`, so that the dataset build is covered too.
    let mut caffeinate = keep_awake::requested(&args).then(keep_awake::enable).flatten();

    log::info!(
        "Donation: donate-level {}% of mining time, split 50/50 between the MinerTim \
         author and XMRig. MinerTim is an AI-assisted Rust translation of XMRig. \
         Adjust with --donate-level (minimum {}); see README.",
        donate_level,
        donate::MIN_DONATE_LEVEL,
    );

    // The text is fixed: the argument may be a proxy login or a secret.
    if wallet_check == WalletCheck::Unrecognized {
        log::warn!(
            "The wallet does not look like a Monero address; mining continues. Check it \
             unless your pool or proxy expects this login."
        );
    }

    log::info!("Connecting to {}...", pool);
    if let Err(e) = miner.initialize(pool, wallet, threads, donate_level, tls_fingerprint) {
        eprintln!("Failed to initialize: {}", e);
        std::process::exit(1);
    }

    mining_active.store(true, Ordering::SeqCst);
    if let Err(e) = miner.start() {
        eprintln!("Failed to start mining: {}", e);
        std::process::exit(1);
    }

    log::info!("Mining started with {} threads. Press Ctrl+C to stop.", threads);

    // Stats loop
    while mining_active.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_secs(10));
        if !mining_active.load(Ordering::SeqCst) {
            break;
        }
        // After the break: Ctrl+C reaches `caffeinate` too.
        keep_awake::check(&mut caffeinate);

        let snap = miner.snapshot_hashrates();
        let accepted = miner.get_accepted_shares();
        let rejected = miner.get_rejected_shares();
        let lost = miner.get_lost_shares();
        let unsent = miner.get_unsent_shares();
        let pending = miner.get_pending_shares();
        let verify_failures = miner.get_verify_failures();
        let difficulty = miner.get_difficulty();
        let best = miner.get_best_hash_val();
        let share_stats = miner.get_share_stats();

        // Elapsed since last share (or since start if no shares yet)
        let elapsed_str = match share_stats.last_found_elapsed_secs {
            Some(e) => format_duration(e),
            None => "?".to_string(),
        };

        let avg_str = average_share_time(&snap, difficulty);

        let target_val = 0xFFFFFFFF_u64.checked_div(difficulty).unwrap_or(0);
        let progress = if target_val > 0 && best < u32::MAX {
            let pct = (target_val as f64 / best as f64 * 100.0).min(999.0);
            format!("best={} target={} ({:.0}%)", best, target_val, pct)
        } else {
            "waiting".to_string()
        };

        // Only ever non-zero if the JIT is miscomputing. Appended to the normal
        // stats line so it cannot be missed by someone watching the miner rather
        // than the pool dashboard.
        if verify_failures > 0 {
            log::error!(
                "{} share(s) WITHHELD so far because the native-loop JIT disagreed with \
                 the reference path. Restart with --native-loop off and report this.",
                verify_failures
            );
        }

        let share_label = if share_stats.total_found > 0 {
            "since last share"
        } else {
            "no shares yet"
        };

        // Shown only when non-zero: a share is "lost" (its connection was
        // torn down and replaced before the pool answered) far less often
        // than it is accepted or rejected, and the common case should not
        // carry an always-zero field (#17).
        let lost_str = if lost > 0 {
            format!(" (lost:{})", lost)
        } else {
            String::new()
        };

        // Shown only when non-zero, same pattern as `lost_str`: never written
        // at all, because the connection was down at submit time (#32).
        let unsent_str = if unsent > 0 {
            format!(" (unsent:{})", unsent)
        } else {
            String::new()
        };

        // Shown only when non-zero, same reasoning as `lost_str`: an
        // outstanding submission is the normal, momentary state between
        // write and response, not something worth a line on every tick.
        let pending_str = if pending > 0 {
            format!(" (pending:{})", pending)
        } else {
            String::new()
        };

        // Shown only when there is more than one pool it could be.
        let pool_str = match miner.active_pool() {
            Some(pool) => format!(" | Pool: {}", pool),
            None => String::new(),
        };

        log::info!(
            "{}{} | Shares: {}/{}{}{}{} (found:{}) | Diff: {} | {} elapsed ({}, avg {}) | {}{}",
            snap.state.line_prefix(),
            snap.rates(),
            accepted,
            rejected,
            lost_str,
            unsent_str,
            pending_str,
            share_stats.total_found,
            difficulty,
            elapsed_str,
            share_label,
            avg_str,
            progress,
            pool_str,
        );
    }

    miner.stop();
    log::info!(
        "Miner stopped. Final stats: {} accepted, {} rejected, {} lost, {} unsent, {} pending",
        miner.get_accepted_shares(),
        miner.get_rejected_shares(),
        miner.get_lost_shares(),
        miner.get_unsent_shares(),
        miner.get_pending_shares(),
    );
}

/// Refuse an option where `<pool>` or `<wallet>` belongs. The message must not
/// repeat the argument: it may hold a password.
fn check_positionals(args: &[String]) -> Result<(), String> {
    for (i, name) in [(1, "pool"), (2, "wallet")] {
        if args.get(i).is_some_and(|a| a.starts_with('-')) {
            return Err(format!(
                "Usage error: the <{name}> argument starts with '-'. <pool> and <wallet> \
                 must come first, with options after them. See --help."
            ));
        }
    }
    Ok(())
}

/// The wallet `mining.conf.example` ships, to be replaced by the user's own.
const PLACEHOLDER_WALLET: &str = "YOUR_WALLET_ADDRESS_HERE";

#[derive(Debug, PartialEq)]
enum WalletCheck {
    /// Shaped like a mainnet address.
    Mainnet,
    /// Anything else. A proxy may accept it, so it is only warned about.
    Unrecognized,
    /// Empty or still the placeholder: never worth mining to.
    Unset,
}

/// Classify the `<wallet>` argument. A pool's `.worker` or `+difficulty` suffix
/// is not part of the address. The checksum is not verified.
fn check_wallet(wallet: &str) -> WalletCheck {
    let base = |s: &str| s.split(['.', '+']).next().unwrap_or("").to_string();
    if wallet.trim().is_empty() || base(wallet.trim()).trim() == PLACEHOLDER_WALLET {
        return WalletCheck::Unset;
    }
    // Not trimmed: the pool is sent the argument as it is.
    let address = base(wallet);
    let base58 = address
        .chars()
        .all(|c| c.is_ascii_alphanumeric() && !matches!(c, '0' | 'O' | 'I' | 'l'));
    // 95 characters: a standard address (4) or a subaddress (8). 106: an
    // integrated address (4).
    let shaped = match address.len() {
        95 => address.starts_with(['4', '8']),
        106 => address.starts_with('4'),
        _ => false,
    };
    if base58 && shaped {
        WalletCheck::Mainnet
    } else {
        WalletCheck::Unrecognized
    }
}

/// The options that take a value, as `--flag value` or `--flag=value`.
const VALUE_OPTIONS: [&str; 7] = [
    "--donate-level",
    "--native-loop",
    "--verify-shares",
    "--tls-fingerprint",
    "--pass",
    "--rig-id",
    "--backup-pool",
];

/// The values the `on|off` switches take.
const SWITCH_WORDS: [&str; 8] = ["on", "off", "true", "false", "yes", "no", "1", "0"];

/// The options that stand alone.
const FLAG_OPTIONS: [&str; 4] = ["--help", "-h", "--version", keep_awake::FLAG];

/// Whether `--version` appears other than as another option's value.
fn version_requested(args: &[String]) -> bool {
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        if arg == "--version" {
            return true;
        }
        if VALUE_OPTIONS.contains(&arg.as_str()) {
            rest.next();
        }
    }
    false
}

/// Refuse unknown options, extra positionals, and a thread count or donate
/// level that does not parse. Returns the thread count, if one was given.
///
/// A value option consumes the next argument, as each of the option parsers
/// does. Where the next argument is a known option it is refused, and so is any
/// `--` argument after an option whose parser might print it (all but `--pass`
/// and `--rig-id`). No message here repeats an argument, known
/// or not: it may be a password, or have one attached.
fn check_args(args: &[String]) -> Result<Option<u32>, String> {
    let check_donate_level = |value: &str| {
        if value.trim().is_empty() || value.parse::<u8>().is_ok() {
            Ok(())
        } else {
            Err("Usage error: --donate-level needs a whole number from 0 to 255. See --help."
                .to_string())
        }
    };

    let mut threads = None;
    // Warned about only on success, so that a refusal stays one line.
    let mut empty_threads = false;
    let mut positionals = 0;
    let mut rest = args.iter().enumerate().skip(1);
    while let Some((i, arg)) = rest.next() {
        if VALUE_OPTIONS.contains(&arg.as_str()) {
            let value = rest.next().map_or("", |(_, v)| v.as_str());
            let name = value.split('=').next().unwrap_or("");
            // The `--pass` and `--rig-id` parsers never print their value, and
            // `make run` passes `--rig-id <value>` whatever it starts with, so
            // those two refuse only an option the miner knows.
            let missing = if arg == "--pass" || arg == "--rig-id" {
                VALUE_OPTIONS.contains(&name) || FLAG_OPTIONS.contains(&name)
            } else {
                value.starts_with("--") || name == "-h"
            };
            if missing {
                return Err(format!("Usage error: {arg} is missing its value. See --help."));
            }
            if arg == "--donate-level" {
                check_donate_level(value)?;
            }
            continue;
        }
        if let Some((name, value)) = arg.split_once('=')
            && VALUE_OPTIONS.contains(&name)
        {
            if name == "--donate-level" {
                check_donate_level(value)?;
            }
            continue;
        }
        if FLAG_OPTIONS.contains(&arg.as_str()) {
            // `--keep-awake 1` would otherwise mine with one thread.
            let next = args.get(i + 1).map_or("", String::as_str).trim();
            if arg == keep_awake::FLAG && SWITCH_WORDS.iter().any(|w| next.eq_ignore_ascii_case(w)) {
                return Err("Usage error: --keep-awake takes no value. See --help.".to_string());
            }
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("Usage error: argument {i} is an unknown option. See --help."));
        }

        positionals += 1;
        match positionals {
            1 | 2 => {}
            3 if arg.trim().is_empty() => empty_threads = true,
            3 => {
                threads = Some(arg.parse().map_err(|_| {
                    "Usage error: the thread count is not a whole number. See --help.".to_string()
                })?);
            }
            _ => {
                return Err("Usage error: too many arguments; only <pool>, <wallet> and \
                            [threads] are positional. See --help."
                    .to_string());
            }
        }
    }
    if empty_threads {
        eprintln!("warning: the thread count is empty - ignoring it; the default applies.");
    }
    Ok(threads)
}

/// Parse `--donate-level N` or `--donate-level=N` from the args, defaulting to
/// `donate::DEFAULT_DONATE_LEVEL`. The value is clamped to the permitted range;
/// going below the minimum requires recompiling.
fn parse_donate_level(args: &[String]) -> u8 {
    let mut level = donate::DEFAULT_DONATE_LEVEL;
    let mut i = 0;
    while i < args.len() {
        if let Some(v) = args[i].strip_prefix("--donate-level=") {
            if let Ok(n) = v.parse() {
                level = n;
            }
        } else if args[i] == "--donate-level" {
            if let Some(n) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                level = n;
            }
            i += 1;
        }
        i += 1;
    }
    donate::clamp_level(level)
}

/// Parse `--pass` and `--rig-id`, falling back to `MINERTIM_PASS` and
/// `MINERTIM_RIG_ID`.
fn parse_worker_identity(args: &[String]) -> WorkerIdentity {
    parse_worker_identity_with(args, |name| std::env::var(name).ok())
}

/// The testable half, with the environment injected.
fn parse_worker_identity_with(
    args: &[String],
    env: impl Fn(&str) -> Option<String>,
) -> WorkerIdentity {
    let value = |flag: &str, var: &str| parse_text_with(args, flag, var, env(var));
    WorkerIdentity {
        pass: value("--pass", "MINERTIM_PASS"),
        rig_id: value("--rig-id", "MINERTIM_RIG_ID"),
    }
}

/// Resolve a free-text `--flag value` or `--flag=value`. The last non-empty
/// occurrence beats the environment. An empty or missing value warns and keeps
/// the earlier setting.
///
/// The warnings never include a value: `--pass` is a password.
fn parse_text_with(
    args: &[String],
    flag: &str,
    env_label: &str,
    env_value: Option<String>,
) -> Option<String> {
    let usable = |label: &str, v: &str| -> Option<String> {
        if v.trim().is_empty() {
            eprintln!(
                "warning: {label} given an empty value - ignoring it; the previous \
                 setting or the default applies."
            );
            return None;
        }
        Some(v.to_string())
    };

    let mut value = env_value.and_then(|v| usable(env_label, &v));
    let eq_prefix = format!("{flag}=");

    let mut i = 0;
    while i < args.len() {
        if let Some(v) = args[i].strip_prefix(&eq_prefix) {
            value = usable(flag, v).or(value);
        } else if args[i] == flag {
            match args.get(i + 1) {
                Some(v) => value = usable(flag, v).or(value),
                None => eprintln!(
                    "warning: {flag} given with no value - ignoring it; the previous \
                     setting or the default applies."
                ),
            }
            i += 1;
        }
        i += 1;
    }
    value
}

/// Parse every `--backup-pool <addr>` or `--backup-pool=<addr>`, in order.
/// With no usable flag, the comma-separated `MINERTIM_BACKUP_POOLS` applies;
/// flags replace it rather than adding to it.
///
/// The messages never repeat an argument that starts with `-`: it may be a
/// `--pass=...` that was meant to follow a pool address.
fn parse_backup_pools_with(
    args: &[String],
    env_value: Option<&str>,
) -> Result<Vec<String>, String> {
    const EMPTY: &str = "warning: --backup-pool given no address - ignoring it.";
    let mut flags = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let value = if let Some(v) = args[i].strip_prefix("--backup-pool=") {
            Some(v)
        } else if args[i] == "--backup-pool" {
            i += 1;
            Some(args.get(i).map_or("", String::as_str))
        } else {
            None
        };
        if let Some(v) = value {
            let v = v.trim();
            if v.starts_with('-') {
                return Err("Usage error: --backup-pool needs a pool address, not an \
                            option. See --help."
                    .to_string());
            }
            if v.is_empty() {
                eprintln!("{EMPTY}");
            } else {
                flags.push(v.to_string());
            }
        }
        i += 1;
    }
    if !flags.is_empty() {
        return Ok(flags);
    }

    let Some(list) = env_value.filter(|v| !v.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    list.split(',')
        .enumerate()
        .map(|(i, entry)| match entry.trim() {
            "" => Err(format!("MINERTIM_BACKUP_POOLS: entry {} is empty", i + 1)),
            entry => Ok(entry.to_string()),
        })
        .collect()
}

/// Parse `--tls-fingerprint <hex>[,<hex>...]`, falling back to `MINERTIM_TLS_FINGERPRINT`.
///
/// Returns `Err` on a malformed value rather than ignoring it. A pin is a
/// security control the operator deliberately asked for: silently dropping an
/// unparseable one would connect *without* the protection they believe they
/// configured, which is the worst of both outcomes. An absent value is fine and
/// means standard verification.
fn parse_tls_fingerprint(args: &[String]) -> Result<Option<CertPins>, String> {
    parse_tls_fingerprint_with(args, std::env::var("MINERTIM_TLS_FINGERPRINT").ok().as_deref())
}

/// The testable half, so the environment variable can be supplied directly.
///
/// Empty-value handling follows `parse_switch_with`'s rule — a later source
/// wins, but an *empty* or absent value declines to have an opinion rather than
/// erasing one already resolved. It is not identical to that function and the
/// claim that it "matches" was withdrawn after review: `parse_switch_with`
/// resolves a bare flag at the end of argv to its fail-safe value, overriding
/// the environment, whereas a bare flag here declines; and a malformed
/// environment value aborts startup here before argv could override it. Both
/// differences are deliberate — a pin has no safe default to fall back to, and a
/// malformed one must not be silently discarded. Without the `.or(resolved)`
/// below, `MINERTIM_TLS_FINGERPRINT=<pin> minertim … --tls-fingerprint ""` would
/// silently drop the pin and connect with ordinary verification — the operator
/// believing they were pinned. That is R10-F2, the same defect this file already
/// documents for `--native-loop`, and review found it had been reintroduced here.
/// Both empty forms warn, because silently ignoring part of a security setting is
/// exactly what must not happen quietly.
fn parse_tls_fingerprint_with(
    args: &[String],
    env_value: Option<&str>,
) -> Result<Option<CertPins>, String> {
    let parse = |v: &str| -> Result<Option<CertPins>, String> {
        if v.trim().is_empty() {
            return Ok(None);
        }
        parse_cert_fingerprints(v.trim()).map(Some).map_err(|e| {
            format!(
                "--tls-fingerprint: {e}. Expected one or more comma-separated \
                 64-hex-character SHA-256 fingerprints, got {:?}.\n\
                 Read a pool's fingerprint with:\n  \
                 openssl s_client -connect <host>:<port> -servername <host> </dev/null \\\n    \
                 2>/dev/null | openssl x509 -noout -fingerprint -sha256\n\
                 Paste only the hex after the '=' — colons are fine, the label is not.",
                v.trim()
            )
        })
    };

    let mut resolved: Option<CertPins> = match env_value {
        Some(v) if v.trim().is_empty() => {
            eprintln!(
                "WARNING: MINERTIM_TLS_FINGERPRINT is set but empty; ignoring it. \
                 The pool's certificate will be verified normally."
            );
            None
        }
        Some(v) => parse(v)?,
        None => None,
    };

    let mut i = 0;
    while i < args.len() {
        let value: Option<&str> = if let Some(v) = args[i].strip_prefix("--tls-fingerprint=") {
            Some(v)
        } else if args[i] == "--tls-fingerprint" {
            i += 1;
            match args.get(i) {
                Some(v) => Some(v.as_str()),
                None => {
                    eprintln!(
                        "WARNING: --tls-fingerprint given with no value; ignoring it. Any pin set \
                         earlier on the command line, or in MINERTIM_TLS_FINGERPRINT, \
                         still applies; if neither is set the certificate is verified \
                         normally."
                    );
                    None
                }
            }
        } else {
            None
        };

        if let Some(v) = value {
            if v.trim().is_empty() {
                eprintln!(
                    "WARNING: --tls-fingerprint given an empty value; ignoring it. Any pin set \
                     earlier on the command line, or in MINERTIM_TLS_FINGERPRINT, still \
                     applies; if neither is set the certificate is verified normally."
                );
            }
            // `.or(resolved)` is the load-bearing part: an empty value must not
            // erase a pin resolved from the environment.
            resolved = parse(v)?.or(resolved);
        }
        i += 1;
    }
    Ok(resolved)
}

/// Resolve an `--flag on|off` switch with an environment-variable fallback.
///
/// Precedence: the flag beats `env`, which beats `default_on`. Values are
/// `on/off`, `true/false`, `yes/no`, `1/0`, case-insensitively. The last
/// occurrence of the flag wins, so a wrapper script can append an override.
///
/// # Malformed input resolves to `fail_safe`, never aborts
///
/// A bad value must not stop the miner booting — these are the switches someone
/// reaches for during an incident, and refusing to start over a typo would be
/// the wrong failure mode. But it must not resolve to `default_on` either: if
/// the value failed to parse, we already know the operator was trying to
/// *change* something, so the default is the one answer they probably did not
/// want.
///
/// `fail_safe` is per-switch because the conservative direction differs, and
/// getting this backwards is easy — it was, until review round 7 (R7-F2):
///
/// * `--native-loop` -> `false`. Off is slower but cannot mine wrong hashes.
/// * `--verify-shares` -> `true`. This one is a *safety net*, so off is the
///   dangerous direction; a malformed value must leave the net in place.
///
/// The "no value at all" case (`--flag` as the final argument) is treated the
/// same way, and warns. Previously it was silently ignored, which was the one
/// shape that could leave an operator believing they had changed a setting when
/// they had not. A script writing `--flag $VAR` with `$VAR` unset gets here only
/// if nothing follows: when the next argument starts `--` or is `-h=...`,
/// `check_args` refuses the command, and an exact `-h` or `--help` prints usage.
fn parse_switch(args: &[String], flag: &str, env: &str, default_on: bool, fail_safe: bool) -> bool {
    parse_switch_with(args, flag, env, std::env::var(env).ok().as_deref(), default_on, fail_safe)
}

/// The switch logic, with the environment value injected.
///
/// Split out so tests never call `std::env::set_var`. That call is unsound if
/// any other thread is inside `getenv` while it reallocates `environ`, and this
/// binary's other switch tests all reach `std::env::var` through
/// `parse_switch` — so an earlier "no other test reads the environment"
/// justification was simply wrong (review round 9, R9-F5). Injection removes
/// the hazard rather than reasoning about it.
/// Warn when a switch is handed an empty value.
///
/// Silence is what made R10-F2 hard to notice: the operator wrote an explicit
/// setting, it was discarded, and nothing said so. `label` is the flag or the
/// environment variable name — **both** arms warn, because
/// `--native-loop "$NL"` and `MINERTIM_NATIVE_LOOP="$NL"` come from the same
/// shell idiom and one warning without the other is arbitrary (R11-F1).
fn warn_if_empty(label: &str, v: &str) {
    if v.trim().is_empty() {
        eprintln!(
            "warning: {label} given an empty value - ignoring it; the previous \
             setting or the default applies. Use on|off."
        );
    }
}

fn parse_switch_with(
    args: &[String],
    flag: &str,
    env_label: &str,
    env_value: Option<&str>,
    default_on: bool,
    fail_safe: bool,
) -> bool {
    let word = if fail_safe { "ON" } else { "OFF" };
    let as_bool = |v: &str| -> Option<bool> {
        // An empty value is "unset" — it declines to have an opinion rather
        // than failing to parse. The path that produces one is a wrapper script
        // writing `--native-loop "$NL"` with `$NL` unset: quoted, the shell
        // leaves an empty argument. Unquoted, the token vanishes entirely: at
        // the end of the command that hits the warned bare-flag arm below;
        // before a `--` option or `-h` the command has already stopped; and
        // before anything else, that argument is read as the value.
        // `NATIVE_LOOP=` in mining.conf does NOT reach here — that is a
        // Makefile variable, and the `run` target emits no flag for an unset or
        // blank key.
        //
        // Returning `None` here is only safe because both call sites below
        // preserve any previously resolved value with `.or(value)`. Without
        // that, an empty token ERASES an explicit setting: `--native-loop off
        // --native-loop ""` resolved to `on`, silently (review round 10,
        // R10-F2).
        if v.trim().is_empty() {
            return None;
        }
        match v.trim().to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" | "1" => Some(true),
            "off" | "false" | "no" | "0" => Some(false),
            _ => {
                eprintln!(
                    "warning: unrecognised {flag} value {v:?} - assuming {word} \
                     (the safe direction); use on|off"
                );
                Some(fail_safe)
            }
        }
    };

    let mut value = env_value.and_then(|v| {
        warn_if_empty(env_label, v);
        as_bool(v)
    });
    let eq_prefix = format!("{flag}=");

    let mut i = 0;
    while i < args.len() {
        if let Some(v) = args[i].strip_prefix(&eq_prefix) {
            warn_if_empty(flag, v);
            // `.or(value)`: an empty value must not erase an earlier one.
            value = as_bool(v).or(value);
        } else if args[i] == flag {
            match args.get(i + 1) {
                Some(v) => {
                    warn_if_empty(flag, v);
                    value = as_bool(v).or(value);
                }
                None => {
                    eprintln!(
                        "warning: {flag} given with no value - assuming {word} \
                         (the safe direction); use on|off"
                    );
                    value = Some(fail_safe);
                }
            }
            i += 1;
        }
        i += 1;
    }

    value.unwrap_or(default_on)
}

/// The startup configuration line.
///
/// This reports what was *requested* and whether the target can honour it. It
/// deliberately does NOT claim to know the effective state: three of the four
/// preconditions in the native-loop guard — the RandomX version, full mode, and
/// whether `mmap(MAP_JIT)` succeeded — are not knowable here, and modelling one
/// of four is what let a failed JIT allocation be announced as "on" while the
/// miner ran the interpreter (issue #4). Each worker logs its own effective
/// state once its VM exists; that line is the authority.
///
/// `target_has_native_loop` is a parameter rather than a `cfg!` inside so that
/// both targets can be exercised from the one runner we have. Nothing tested
/// this path on either target before, which is how the missing `cfg!` term in
/// the verifier's composition (issue #3) got in.
fn startup_state_line(native_loop: bool, verify_shares: bool, target_has_native_loop: bool) -> String {
    let on_off = |b: bool| if b { "on" } else { "off" };
    let unavailable = native_loop && !target_has_native_loop;
    // The qualifier is attached to the `Native-loop JIT:` field rather than
    // trailing the whole line, because that is the field issue #4 was filed
    // about over-claiming. Trailing the line it read as if it qualified share
    // verification, which was never the field in question.
    format!(
        "Native-loop JIT: {} ({}) | share verification: {} — requested state only; \
         each worker reports its own effective state once its VM is built",
        on_off(native_loop && target_has_native_loop),
        if unavailable { "requested on; unavailable on this target" } else { "requested" },
        on_off(verify_shares && native_loop && target_has_native_loop),
    )
}

/// The warning this build actually emits, with the target baked in.
///
/// The `cfg!` lives here rather than at the call site so the **wiring** is
/// testable, not merely the formatting: a test can call this and assert the
/// arm matching its own target. Review of PR #30 found the previous shape —
/// `native_loop_disabled_warning(cfg!(...))` inline at the call site — passed
/// the whole bin suite when the `cfg!` was negated, which is PR #22's
/// tested-the-helper-not-the-wiring defect in miniature.
fn native_loop_disabled_warning_for_target() -> String {
    native_loop_disabled_warning(cfg!(target_arch = "aarch64"))
}

/// The native-loop-disabled warning, target-aware.
///
/// On aarch64, the JIT exists and can be restored. On other targets, the JIT is
/// cfg'd out entirely, so there's nothing to turn on — the message must say so
/// rather than giving non-actionable advice.
fn native_loop_disabled_warning(target_has_native_loop: bool) -> String {
    if target_has_native_loop {
        // aarch64: the JIT exists but is turned off.
        "Native-loop JIT DISABLED — running the per-iteration body JIT. \
         Expect roughly 7% lower hashrate. Unset --native-loop / \
         MINERTIM_NATIVE_LOOP to restore it."
            .to_string()
    } else {
        // Other targets: the JIT doesn't exist on this architecture at all.
        "Native-loop JIT unavailable on this architecture (aarch64 only)."
            .to_string()
    }
}

/// The native-loop JIT switch. Malformed input falls back to **off**: slower,
/// but it cannot mine wrong hashes.
fn parse_native_loop(args: &[String]) -> bool {
    parse_switch(args, "--native-loop", "MINERTIM_NATIVE_LOOP", true, false)
}

/// The share-verification switch. Malformed input falls back to **on**: this is
/// a safety net, so leaving it in place is the conservative direction.
fn parse_verify_shares(args: &[String]) -> bool {
    parse_switch(args, "--verify-shares", "MINERTIM_VERIFY_SHARES", true, true)
}


/// Average time between shares at the current hashrate, marked like the rate
/// it is computed from.
fn average_share_time(snap: &HashrateSnapshot, difficulty: u64) -> String {
    match snap.share_interval(difficulty) {
        Some((secs, paused)) => format_duration(secs) + if paused { "*" } else { "" },
        None => "?".to_string(),
    }
}

fn format_duration(secs: f64) -> String {
    let secs = secs.max(0.0) as u64;
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m{}s", secs / 60, secs % 60)
    } else {
        format!("{}h{}m", secs / 3600, (secs % 3600) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minertim::pool_connection::parse_cert_fingerprint;

    #[test]
    fn the_average_share_time_is_marked_with_its_rate() {
        let mut snap = HashrateSnapshot {
            state: minertim::miner::MinerState::Mining,
            rate_1m: Some(100.0),
            rate_5m: None,
            rate_10m: None,
            paused_1m: false,
            paused_5m: false,
            paused_10m: false,
        };
        assert_eq!(average_share_time(&snap, 9000), "1m30s");
        snap.paused_1m = true;
        assert_eq!(average_share_time(&snap, 9000), "1m30s*");
        assert_eq!(average_share_time(&snap, 0), "?");
    }

    // --- wallet checking -------------------------------------------------

    /// A made-up address of the given prefix and total length.
    fn address(prefix: char, len: usize) -> String {
        format!("{prefix}{}", "A".repeat(len - 1))
    }

    const SUFFIXES: [&str; 5] = ["", ".rig", "+1000", ".rig+1000", "+1000.rig"];

    fn assert_wallet(wallet: &str, expected: WalletCheck) {
        assert_eq!(check_wallet(wallet), expected, "{wallet:?}");
    }

    #[test]
    fn mainnet_shaped_wallets_are_recognised_with_or_without_suffixes() {
        // Standard, subaddress, integrated.
        for wallet in [address('4', 95), address('8', 95), address('4', 106)] {
            for suffix in SUFFIXES {
                assert_wallet(&format!("{wallet}{suffix}"), WalletCheck::Mainnet);
            }
        }
        // A worker name may hold characters that base58 does not.
        assert_wallet(&format!("{}.rig-0 OIl", address('4', 95)), WalletCheck::Mainnet);
    }

    #[test]
    fn a_wrong_length_or_prefix_is_unrecognised() {
        for (prefix, len) in [
            ('4', 94),
            ('4', 96),
            ('4', 105),
            ('4', 107),
            ('8', 94),
            ('8', 106),
            ('5', 95),
            ('5', 106),
            ('9', 95),
        ] {
            for suffix in SUFFIXES {
                let wallet = format!("{}{suffix}", address(prefix, len));
                assert_wallet(&wallet, WalletCheck::Unrecognized);
            }
        }
    }

    #[test]
    fn a_character_outside_base58_is_unrecognised() {
        for c in ['0', 'O', 'I', 'l', '-', '_', ' ', '@'] {
            let wallet = format!("{}{c}", address('4', 94));
            assert_wallet(&wallet, WalletCheck::Unrecognized);
        }
        // Two bytes, so that the length in bytes is still 95.
        assert_wallet(&format!("{}é", address('4', 93)), WalletCheck::Unrecognized);
        let valid = address('4', 95);
        for wallet in [format!(" {valid}"), format!("{valid} "), format!("{valid}/rig")] {
            assert_wallet(&wallet, WalletCheck::Unrecognized);
        }
    }

    #[test]
    fn a_proxy_login_is_unrecognised_but_not_refused() {
        for wallet in [
            "wallet",
            "user@example.com",
            "rig1.office",
            ".rig",
            "+1000",
            "YOUR_WALLET_ADDRESS",
            "YOUR_WALLET_ADDRESS_HERE2",
        ] {
            assert_wallet(wallet, WalletCheck::Unrecognized);
        }
    }

    #[test]
    fn an_empty_or_placeholder_wallet_is_unset() {
        for wallet in ["", " ", "\t"] {
            assert_wallet(wallet, WalletCheck::Unset);
        }
        for suffix in SUFFIXES {
            assert_wallet(&format!("{PLACEHOLDER_WALLET}{suffix}"), WalletCheck::Unset);
            assert_wallet(&format!(" {PLACEHOLDER_WALLET} {suffix} "), WalletCheck::Unset);
        }
    }

    /// The refusal is of no use if the example config ships something else.
    #[test]
    fn the_placeholder_is_what_the_example_config_ships() {
        let example = include_str!("../../mining.conf.example");
        let line = format!("WALLET={PLACEHOLDER_WALLET}");
        assert!(example.lines().any(|l| l == line), "{line}");
    }

    // --- argument checking -----------------------------------------------

    fn checked(extra: &[&str]) -> Result<Option<u32>, String> {
        let mut all = vec!["minertim", "pool:1", "wallet"];
        all.extend_from_slice(extra);
        check_args(&argv(&all))
    }

    #[test]
    fn every_known_option_is_accepted_in_both_forms() {
        for flag in VALUE_OPTIONS {
            assert_eq!(checked(&[flag, "1"]), Ok(None), "{flag}");
            assert_eq!(checked(&[&format!("{flag}=1")]), Ok(None), "{flag}=");
            // Missing and empty values are the parsers' business.
            assert_eq!(checked(&[flag]), Ok(None), "{flag} bare");
            assert_eq!(checked(&[flag, ""]), Ok(None), "{flag} empty");
            assert_eq!(checked(&[&format!("{flag}=")]), Ok(None), "{flag}= empty");
        }
        assert_eq!(checked(&["--help", "-h", "--version", "--keep-awake"]), Ok(None));
        assert_eq!(checked(&["--keep-awake", "4"]), Ok(Some(4)));
    }

    #[test]
    fn a_value_for_keep_awake_is_refused_and_a_thread_count_is_not() {
        let refused = Err("Usage error: --keep-awake takes no value. See --help.".to_string());
        for word in ["0", "1", "on", "off", "true", "false", "yes", "no", "ON", " 1 "] {
            assert_eq!(checked(&["--keep-awake", word]), refused, "{word:?}");
            assert_eq!(checked(&["4", "--keep-awake", word]), refused, "4 {word:?}");
        }
        for (extra, threads) in [
            (&["--keep-awake", "8"][..], Some(8)),
            (&["--keep-awake", "10"], Some(10)),
            (&["--keep-awake", ""], None),
            // No other stand-alone option is affected.
            (&["--version", "1"], Some(1)),
            // Only the argument right after the flag.
            (&["1", "--keep-awake"], Some(1)),
            (&["--keep-awake", "--pass", "p", "1"], Some(1)),
        ] {
            assert_eq!(checked(extra), Ok(threads), "{extra:?}");
        }
    }

    #[test]
    fn a_value_is_consumed_whatever_it_looks_like() {
        for flag in VALUE_OPTIONS.into_iter().filter(|f| *f != "--donate-level") {
            assert_eq!(checked(&[flag, "-x"]), Ok(None), "{flag}");
            assert_eq!(checked(&[flag, "extra", "4"]), Ok(Some(4)), "{flag}");
        }
    }

    #[test]
    fn an_option_where_a_value_belongs_is_refused() {
        let known = VALUE_OPTIONS.into_iter().chain(["--help", "-h", "--version", "--keep-awake"]);
        let next: Vec<String> = known
            .flat_map(|o| [o.to_string(), format!("{o}=s3cret")])
            .collect();
        let unknown = ["--paswd=s3cret", "--passs3cret", "--pass:s3cret", "--"];
        for flag in VALUE_OPTIONS {
            for next in &next {
                assert_eq!(
                    checked(&[flag, next]),
                    Err(format!("Usage error: {flag} is missing its value. See --help.")),
                    "{flag} {next}"
                );
            }
            for next in unknown {
                let free_text = flag == "--pass" || flag == "--rig-id";
                let refused = checked(&[flag, next]).is_err();
                assert_eq!(refused, !free_text, "{flag} {next}");
            }
        }
    }

    #[test]
    fn a_single_dash_or_plain_value_is_consumed() {
        for flag in VALUE_OPTIONS.into_iter().filter(|f| *f != "--donate-level") {
            for value in ["-pass", "-passw=1", "-help", "pass", "p--pass", "-x=--pass"] {
                assert_eq!(checked(&[flag, value]), Ok(None), "{flag} {value}");
            }
            // The `=` form carries its value, whatever it starts with.
            assert_eq!(checked(&[&format!("{flag}=--pass")]), Ok(None), "{flag}=");
        }
    }

    #[test]
    fn the_third_positional_is_the_thread_count_wherever_it_is() {
        assert_eq!(checked(&[]), Ok(None));
        assert_eq!(checked(&["4"]), Ok(Some(4)));
        assert_eq!(checked(&["4", "--pass", "p"]), Ok(Some(4)));
        assert_eq!(checked(&["--pass", "p", "4"]), Ok(Some(4)));
        assert_eq!(checked(&["--pass=p", "4"]), Ok(Some(4)));
        for empty in ["", " ", "\t "] {
            assert_eq!(checked(&[empty]), Ok(None), "{empty:?}");
        }
    }

    #[test]
    fn a_bad_thread_count_or_extra_positional_is_refused_without_being_echoed() {
        for extra in [
            &["s3cret"][..],
            &[" s3cret"],
            &["--pass", "p", "s3cret"],
            &["4", "s3cret"],
            &["", "4"],
        ] {
            let e = checked(extra).expect_err(&format!("{extra:?}"));
            assert!(!e.contains("s3cret"), "{extra:?}: {e}");
        }
    }

    #[test]
    fn an_unknown_option_is_reported_by_position_only() {
        for arg in [
            "--paswd",
            "--paswd=s3cret",
            "--passs3cret",
            "--pass:s3cret",
            "--pass s3cret",
            "--help=s3cret",
            "--version=s3cret",
            "--",
            "-ps3cret",
            "-p=s3cret",
            "-s3cret",
            "-",
        ] {
            assert_eq!(
                checked(&[arg]),
                Err("Usage error: argument 3 is an unknown option. See --help.".to_string()),
                "{arg:?}"
            );
        }
    }

    #[test]
    fn a_donate_level_that_is_not_a_u8_is_refused_without_being_echoed() {
        for value in ["abc7", "256", "-1", "5%", " 5"] {
            for extra in [
                vec!["--donate-level".to_string(), value.to_string()],
                vec![format!("--donate-level={value}")],
            ] {
                let extra: Vec<&str> = extra.iter().map(String::as_str).collect();
                let e = checked(&extra).expect_err(&format!("{extra:?}"));
                assert!(e.contains("--donate-level"), "{e}");
                assert!(!e.contains(value), "{e}");
            }
        }
        // A good later occurrence does not excuse a bad earlier one.
        assert!(checked(&["--donate-level", "x", "--donate-level", "5"]).is_err());
        for value in ["0", "1", "100", "255", "", " ", "\t"] {
            assert_eq!(checked(&[&format!("--donate-level={value}")]), Ok(None), "{value:?}");
            assert_eq!(checked(&["--donate-level", value]), Ok(None), "{value}");
        }
    }

    #[test]
    fn version_is_seen_unless_it_is_another_options_value() {
        let seen = |items: &[&str]| version_requested(&argv(items));
        assert!(seen(&["minertim", "--version"]));
        assert!(seen(&["minertim", "pool:1", "--version"]));
        assert!(seen(&["minertim", "pool:1", "wallet", "--pass=p", "--version"]));
        assert!(!seen(&["minertim"]));
        assert!(!seen(&["--version"]));
        for flag in VALUE_OPTIONS {
            assert!(!seen(&["minertim", "pool:1", "wallet", flag, "--version"]), "{flag}");
        }
    }

    /// The argument shapes the Makefile `run` target builds: pool, wallet,
    /// optional threads, then each flag whose key is set. PASS and
    /// BACKUP_POOLS go through the environment.
    #[test]
    fn every_make_run_shape_is_accepted() {
        assert_eq!(checked(&[]), Ok(None));
        let flags = [
            "--donate-level", "5", "--native-loop", "off", "--verify-shares", "on",
            "--tls-fingerprint", "ab,cd", "--rig-id", "-my rig",
        ];
        assert_eq!(checked(&flags), Ok(None));
        let mut with_threads = vec!["8"];
        with_threads.extend_from_slice(&flags);
        assert_eq!(checked(&with_threads), Ok(Some(8)));
    }

    // --- --tls-fingerprint -----------------------------------------------
    // This function was split from `parse_tls_fingerprint` "so the environment
    // variable can be supplied directly" — and then had no tests, while
    // `parse_switch_with`, which solves the identical problem, has ten. Review
    // verified the behaviour by hand against the built binary; these pin it.

    const FP: &str = "3d587c824a6f6032e1767518f0f1db29cdf206ba29bd7cb1647f522f8ae3d420";
    const FP2: &str = "bdd5fe3031d2729cb79dc027441988f7b4c6a2c0258e0d382f7eb1a308890c7d";

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    // --- --backup-pool ---------------------------------------------------

    #[test]
    fn backup_pool_flags_are_collected_in_order_in_both_forms() {
        let args = argv(&["--backup-pool", "b:1", "--backup-pool=c:2", "--backup-pool", "d:3"]);
        assert_eq!(
            parse_backup_pools_with(&args, None),
            Ok(vec!["b:1".to_string(), "c:2".to_string(), "d:3".to_string()])
        );
    }

    #[test]
    fn backup_pools_env_is_split_on_commas_and_flags_replace_it() {
        let env = Some("b:1, c:2");
        assert_eq!(
            parse_backup_pools_with(&argv(&[]), env),
            Ok(vec!["b:1".to_string(), "c:2".to_string()])
        );
        assert_eq!(
            parse_backup_pools_with(&argv(&["--backup-pool", "d:3"]), env),
            Ok(vec!["d:3".to_string()])
        );
    }

    #[test]
    fn an_empty_backup_pool_flag_does_not_erase_the_env_list() {
        for args in [argv(&["--backup-pool="]), argv(&["--backup-pool"])] {
            assert_eq!(
                parse_backup_pools_with(&args, Some("b:1")),
                Ok(vec!["b:1".to_string()])
            );
        }
        assert_eq!(parse_backup_pools_with(&argv(&[]), Some("  ")), Ok(Vec::new()));
    }

    #[test]
    fn an_empty_entry_in_the_backup_pools_env_is_an_error() {
        let err = parse_backup_pools_with(&argv(&[]), Some("b:1,,c:2")).unwrap_err();
        assert!(err.contains("entry 2"), "{err}");
    }

    #[test]
    fn an_option_after_backup_pool_is_refused_without_being_echoed() {
        for args in [
            argv(&["--backup-pool", "--pass=hunter2"]),
            argv(&["--backup-pool=--pass=hunter2"]),
        ] {
            let err = parse_backup_pools_with(&args, None).unwrap_err();
            assert!(!err.contains("hunter2"), "{err}");
        }
    }

    #[test]
    fn tls_fingerprint_absent_means_normal_verification() {
        assert_eq!(parse_tls_fingerprint_with(&argv(&[]), None), Ok(None));
    }

    #[test]
    fn tls_fingerprint_env_is_used_when_no_flag_is_given() {
        let got = parse_tls_fingerprint_with(&argv(&[]), Some(FP)).unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP).unwrap()]));
    }

    #[test]
    fn tls_fingerprint_flag_overrides_env_and_the_last_flag_wins() {
        let got = parse_tls_fingerprint_with(&argv(&["--tls-fingerprint", FP2]), Some(FP)).unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP2).unwrap()]), "argv must win over the environment");

        let got = parse_tls_fingerprint_with(
            &argv(&["--tls-fingerprint", FP, "--tls-fingerprint", FP2]),
            None,
        )
        .unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP2).unwrap()]), "the last flag must win");
    }

    /// R10-F2, the defect this repo has now hit twice: an empty value must
    /// *decline* rather than erase. Silently dropping a pin connects without the
    /// protection the operator believes they configured.
    #[test]
    fn an_empty_value_never_erases_a_pin() {
        let got =
            parse_tls_fingerprint_with(&argv(&["--tls-fingerprint", ""]), Some(FP)).unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP).unwrap()]), "empty argv must not erase the env pin");

        let got = parse_tls_fingerprint_with(
            &argv(&["--tls-fingerprint", FP2, "--tls-fingerprint", ""]),
            None,
        )
        .unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP2).unwrap()]), "empty argv must not erase an earlier flag");

        let got = parse_tls_fingerprint_with(&argv(&["--tls-fingerprint="]), Some(FP)).unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP).unwrap()]), "empty --flag= must not erase either");
    }

    #[test]
    fn a_bare_flag_at_the_end_declines_rather_than_erasing() {
        let got =
            parse_tls_fingerprint_with(&argv(&["--tls-fingerprint"]), Some(FP)).unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP).unwrap()]));
    }

    /// A bare flag must not swallow the argument after it when that argument is
    /// another flag — otherwise `--tls-fingerprint --donate-level 1` would
    /// consume `--donate-level` and silently change two settings.
    #[test]
    fn a_bare_flag_followed_by_another_flag_is_an_error_not_a_silent_swallow() {
        let r = parse_tls_fingerprint_with(&argv(&["--tls-fingerprint", "--donate-level"]), None);
        assert!(r.is_err(), "'--donate-level' is not a fingerprint and must be rejected");
    }

    #[test]
    fn a_malformed_value_is_an_error_with_the_openssl_recipe() {
        let e = parse_tls_fingerprint_with(&argv(&["--tls-fingerprint", "nope"]), None)
            .expect_err("must reject");
        assert!(e.contains("64 hex"), "should say what was expected: {e}");
        assert!(e.contains("openssl"), "should tell the operator how to read one: {e}");
    }

    #[test]
    fn colons_and_case_survive_the_cli_path() {
        let spaced = FP.to_uppercase();
        let got = parse_tls_fingerprint_with(&argv(&["--tls-fingerprint", &spaced]), None).unwrap();
        assert_eq!(got, Some(vec![parse_cert_fingerprint(FP).unwrap()]));
    }

    #[test]
    fn a_comma_separated_flag_yields_every_pin() {
        let list = format!("{FP},{FP2}");
        let got = parse_tls_fingerprint_with(&argv(&["--tls-fingerprint", &list]), None).unwrap();
        assert_eq!(
            got,
            Some(vec![
                parse_cert_fingerprint(FP).unwrap(),
                parse_cert_fingerprint(FP2).unwrap(),
            ]),
            "both pins, in order"
        );
        // The environment variable takes the same list.
        let got = parse_tls_fingerprint_with(&argv(&[]), Some(&list)).unwrap();
        assert_eq!(
            got,
            Some(vec![
                parse_cert_fingerprint(FP).unwrap(),
                parse_cert_fingerprint(FP2).unwrap(),
            ]),
            "both pins from the environment, in order"
        );
    }

    #[test]
    fn a_malformed_second_pin_aborts() {
        // Must abort, not silently connect pinned to the first entry alone.
        let list = format!("{FP},{}", &FP2[..63]);
        let e = parse_tls_fingerprint_with(&argv(&["--tls-fingerprint", &list]), None)
            .expect_err("a malformed second pin must be an error");
        assert!(e.contains("entry 2"), "should name the bad entry: {e}");
        let e = parse_tls_fingerprint_with(&argv(&[]), Some(&list))
            .expect_err("the same list from the environment must also be an error");
        assert!(e.contains("entry 2"), "should name the bad entry: {e}");
    }

    use super::{parse_native_loop, parse_switch_with, parse_verify_shares, startup_state_line};

    fn args(extra: &[&str]) -> Vec<String> {
        let mut v = vec!["minertim".to_string(), "pool:1".into(), "wallet".into()];
        v.extend(extra.iter().map(|s| s.to_string()));
        v
    }

    fn identity(extra: &[&str], env: &[(&str, &str)]) -> (Option<String>, Option<String>) {
        let id = super::parse_worker_identity_with(&args(extra), |name| {
            env.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
        });
        (id.pass, id.rig_id)
    }

    fn some(a: &str, b: &str) -> (Option<String>, Option<String>) {
        (Some(a.into()), Some(b.into()))
    }

    #[test]
    fn pass_and_rig_id_default_to_unset() {
        assert_eq!(identity(&[], &[]), (None, None));
    }

    #[test]
    fn pass_and_rig_id_accept_both_flag_forms_and_the_environment() {
        let env = [("MINERTIM_PASS", "ep"), ("MINERTIM_RIG_ID", "er")];
        assert_eq!(identity(&["--pass", "p", "--rig-id", "r"], &[]), some("p", "r"));
        assert_eq!(identity(&["--pass=a=b", "--rig-id=r 1"], &[]), some("a=b", "r 1"));
        assert_eq!(identity(&[], &env), some("ep", "er"));
        assert_eq!(identity(&["--pass", "p", "--rig-id=r"], &env), some("p", "r"));
        assert_eq!(
            identity(&["--pass=1", "--rig-id", "1", "--pass", "2", "--rig-id=2"], &[]),
            some("2", "2")
        );
    }

    #[test]
    fn an_empty_or_missing_pass_or_rig_id_keeps_the_earlier_setting() {
        let env = [("MINERTIM_PASS", "ep"), ("MINERTIM_RIG_ID", "er")];
        for extra in [
            &["--pass", "", "--rig-id", "  "][..],
            &["--pass=", "--rig-id="],
            &["--pass"],
            &["--rig-id"],
        ] {
            assert_eq!(identity(extra, &env), some("ep", "er"), "{extra:?}");
            assert_eq!(identity(extra, &[]), (None, None), "{extra:?}");
        }
        assert_eq!(
            identity(&["--pass", "p", "--pass="], &[("MINERTIM_RIG_ID", "")]),
            (Some("p".into()), None)
        );
    }

    #[test]
    fn native_loop_defaults_on() {
        assert!(parse_native_loop(&args(&[])));
    }

    #[test]
    fn native_loop_accepts_the_documented_spellings() {
        for off in ["off", "OFF", "false", "no", "0"] {
            assert!(!parse_native_loop(&args(&["--native-loop", off])), "{off}");
            assert!(
                !parse_native_loop(&args(&[&format!("--native-loop={off}")])),
                "{off} (= form)"
            );
        }
        for on in ["on", "true", "yes", "1"] {
            assert!(parse_native_loop(&args(&["--native-loop", on])), "{on}");
        }
    }

    /// A typo must not refuse to boot, but it must fail SAFE — resolving to
    /// `on` would continue the exact behaviour the operator was trying to stop.
    #[test]
    fn native_loop_unrecognised_value_fails_safe_to_off() {
        assert!(!parse_native_loop(&args(&["--native-loop", "maybe"])));
        assert!(!parse_native_loop(&args(&["--native-loop=maybe"])));
    }

    /// Bare `--native-loop` with no value used to be silently ignored, leaving
    /// the JIT ON with no diagnostic — the one shape that could leave an
    /// operator believing they had turned it off. Reachable by a wrapper script
    /// writing `--native-loop $NL` with $NL unset.
    #[test]
    fn native_loop_with_no_value_fails_safe_to_off() {
        assert!(!parse_native_loop(&args(&["--native-loop"])));
    }

    /// An empty value declines to have an opinion; it must NOT erase one.
    ///
    /// Introduced as a regression by the round-9 fix and caught in round 10
    /// (R10-F2): `--native-loop off --native-loop ""` resolved to **on**,
    /// silently. The realistic source is a wrapper writing
    /// `--native-loop "$NL"` with `$NL` unset — and the *careful* quoting style
    /// is the one that breaks, since unquoted the token vanishes and hits the
    /// warned bare-flag path instead. Two opposite outcomes decided by quoting.
    #[test]
    fn an_empty_value_does_not_erase_an_explicit_setting() {
        // Explicit flag, then an empty one: the explicit setting stands.
        assert!(!parse_native_loop(&args(&["--native-loop", "off", "--native-loop", ""])));
        assert!(!parse_native_loop(&args(&["--native-loop=off", "--native-loop="])));
        // An explicit `on` likewise survives.
        assert!(parse_native_loop(&args(&["--native-loop", "on", "--native-loop", ""])));

        // An empty environment value must not erase an explicit flag either,
        // nor vice versa.
        assert!(
            !parse_switch_with(&args(&["--x", ""]), "--x", "X_ENV", Some("off"), true, false),
            "an empty flag erased an explicit environment setting"
        );

        // With nothing else to fall back on, empty means "unset" -> default.
        assert!(parse_native_loop(&args(&["--native-loop", ""])));
        assert!(parse_switch_with(&args(&[]), "--x", "X_ENV", Some(""), true, false));
    }

    /// Last flag wins, so a wrapper script can append an override.
    #[test]
    fn native_loop_last_flag_wins() {
        assert!(parse_native_loop(&args(&["--native-loop", "off", "--native-loop", "on"])));
        assert!(!parse_native_loop(&args(&["--native-loop=on", "--native-loop=off"])));
    }

    /// The environment-variable branch, and that an explicit flag beats it.
    ///
    /// Injects the value rather than calling `std::env::set_var`, which is
    /// unsound under a concurrent `getenv` — and every other switch test in
    /// this binary reaches `std::env::var` through `parse_switch` (R9-F5).
    #[test]
    fn switch_reads_the_environment_and_the_flag_overrides_it() {
        fn env(v: &str) -> Option<&str> {
            Some(v)
        }
        assert!(!parse_switch_with(&args(&[]), "--x", "X_ENV", env("off"), true, false), "env beats default");
        assert!(
            parse_switch_with(&args(&["--x", "on"]), "--x", "X_ENV", env("off"), true, false),
            "flag beats env"
        );

        // An unparseable env value takes the switch's fail-safe direction, not
        // the default — and that direction is per-switch (R7-F2).
        assert!(!parse_switch_with(&args(&[]), "--x", "X_ENV", env("wat"), true, false));
        assert!(parse_switch_with(&args(&[]), "--x", "X_ENV", env("wat"), true, true));

        // An EMPTY value is "unset", not a typo. `NATIVE_LOOP=` in mining.conf
        // and an unset shell variable both land here, and neither expresses an
        // intent to change anything — so both must fall through to the default
        // rather than to the fail-safe direction, which would silently disable
        // the native loop for anyone who left the key blank.
        assert!(parse_switch_with(&args(&[]), "--x", "X_ENV", env(""), true, false), "empty env is unset");
        assert!(parse_switch_with(&args(&[]), "--x", "X_ENV", env("  "), true, false), "blank env is unset");

        assert!(parse_switch_with(&args(&[]), "--x", "X_ENV", None, true, false), "default applies unset");
    }

    #[test]
    fn verify_shares_fails_safe_on_because_it_is_a_safety_net() {
        // Real switch, real fail-safe direction: ON, because it is a safety net.
        assert!(parse_verify_shares(&args(&[])));
        assert!(!parse_verify_shares(&args(&["--verify-shares", "off"])));
        assert!(parse_verify_shares(&args(&["--verify-shares=yes"])));
        // R7-F2: a typo must NOT switch the safety net off.
        assert!(parse_verify_shares(&args(&["--verify-shares", "nonsense"])));
        assert!(parse_verify_shares(&args(&["--verify-shares"])));
        // ...whereas the native-loop switch fails safe the other way.
        assert!(!parse_native_loop(&args(&["--native-loop", "nonsense"])));
    }

    /// The startup line, on both targets, from the one runner we have.
    ///
    /// Before issue #4 nothing exercised this path at all — which is how the
    /// verifier's composition drifted out of step with it (issue #3). The line
    /// must never claim the native loop is active on a target that has none,
    /// and must never claim verification is on when the thing it verifies is
    /// off.
    #[test]
    fn startup_line_reports_the_request_and_the_target() {
        let aarch64 = startup_state_line(true, true, true);
        assert!(aarch64.contains("Native-loop JIT: on"), "{aarch64}");
        assert!(!aarch64.contains("unavailable"), "{aarch64}");
        assert!(aarch64.contains("share verification: on"), "{aarch64}");
        // Not `contains("requested")`: that literal is unconditional in the
        // format string, so it held for every input and asserted a constant
        // against itself (review of this branch, F3). This form is
        // input-dependent — the `(requested on; unavailable on this target)`
        // arm renders instead whenever the target cannot honour the request —
        // and it also pins the qualifier to the native-loop field rather than
        // to whichever field happens to be last.
        assert!(
            aarch64.contains("Native-loop JIT: on (requested)"),
            "the native-loop field must carry its own 'requested' qualifier and not \
             read as effective state: {aarch64}"
        );

        // Same request, target without the native loop.
        let other = startup_state_line(true, true, false);
        assert!(other.contains("Native-loop JIT: off"), "{other}");
        assert!(other.contains("unavailable on this target"), "{other}");
        assert!(
            other.contains("share verification: off"),
            "verification must follow the native loop, not the switch alone: {other}"
        );
    }

    /// Verification is only meaningful while the mining path differs from the
    /// reference path, so it can never be reported on with the native loop off.
    #[test]
    fn startup_line_never_reports_verification_without_the_native_loop() {
        for &target in &[false, true] {
            for &verify in &[false, true] {
                let line = startup_state_line(false, verify, target);
                assert!(line.contains("Native-loop JIT: off"), "{line}");
                assert!(
                    line.contains("share verification: off"),
                    "verification claimed on with the native loop off: {line}"
                );
            }
        }
        assert!(startup_state_line(true, false, true).contains("share verification: off"));
    }

    /// The native-loop-disabled warning differs between aarch64 and other targets.
    ///
    /// On aarch64, it describes how to restore the JIT. On other targets, it
    /// acknowledges the architecture doesn't have one rather than suggesting
    /// a switch the operator cannot flip.
    /// Covers the *wiring*, which the test below does not: this one calls what
    /// `main` calls and asserts the arm for the target it is compiled on. It is
    /// the aarch64 half on an aarch64 host and the other half everywhere else,
    /// so CI's x86_64 jobs exercise the non-aarch64 arm for real — the case no
    /// aarch64 host can reach. Negating the `cfg!` fails this on both.
    #[test]
    fn the_warning_this_build_emits_matches_its_target() {
        let msg = native_loop_disabled_warning_for_target();
        if cfg!(target_arch = "aarch64") {
            assert!(
                msg.contains("Unset --native-loop"),
                "aarch64 build must give the restorable advice: {msg}"
            );
        } else {
            assert!(
                msg.contains("unavailable on this architecture"),
                "non-aarch64 build must say the native loop is unavailable: {msg}"
            );
        }
    }

    #[test]
    fn native_loop_warning_is_target_aware() {
        let aarch64_msg = native_loop_disabled_warning(true);
        assert!(
            aarch64_msg.contains("Unset --native-loop"),
            "aarch64 arm must give actionable advice: {aarch64_msg}"
        );
        assert!(
            aarch64_msg.contains("7% lower hashrate"),
            "aarch64 arm must mention the performance cost: {aarch64_msg}"
        );
        assert!(
            !aarch64_msg.contains("architecture"),
            "aarch64 arm must not say 'unavailable on this architecture': {aarch64_msg}"
        );

        let other_msg = native_loop_disabled_warning(false);
        assert!(
            other_msg.contains("unavailable on this architecture"),
            "non-aarch64 arm must say the JIT is unavailable: {other_msg}"
        );
        assert!(
            !other_msg.contains("Unset --native-loop"),
            "non-aarch64 arm must not suggest unsetting the flag: {other_msg}"
        );
        assert!(
            !other_msg.contains("hashrate"),
            "non-aarch64 arm must not mention aarch64 performance figures: {other_msg}"
        );
    }
}
