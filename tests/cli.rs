//! Argument handling of the `minertim` binary, which unit tests cannot reach.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Run the binary and return its exit code and everything it printed.
fn run(args: &[&str]) -> (Option<i32>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_minertim"))
        .args(args)
        .env("RUST_LOG", "trace")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn minertim");
    // A build that accepts the arguments goes on to connect, and might not exit.
    let deadline = Instant::now() + Duration::from_secs(20);
    while child.try_wait().expect("wait").is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let status = child.wait().expect("wait");
    let mut output = String::new();
    child.stdout.take().unwrap().read_to_string(&mut output).unwrap();
    child.stderr.take().unwrap().read_to_string(&mut output).unwrap();
    (status.code(), output)
}

#[test]
fn an_option_in_the_pool_or_wallet_position_is_refused_without_echoing_it() {
    for args in [
        ["--pass=s3cret", "127.0.0.1:1"],
        ["127.0.0.1:1", "--pass=s3cret"],
    ] {
        let (code, output) = run(&args);
        assert!(!output.contains("s3cret"), "{args:?}: {output}");
        assert_eq!(code, Some(2), "{args:?}: {output}");
        // The usage error is the only line: nothing was logged first.
        assert_eq!(output.lines().count(), 1, "{args:?}: {output}");
        assert!(output.starts_with("Usage error:"), "{args:?}: {output}");
    }
}

#[test]
fn help_is_still_printed_wherever_it_appears() {
    for (args, expected) in [
        (&["--help"][..], 1),
        (&["-h"][..], 1),
        (&["--help", "wallet"][..], 0),
        (&["127.0.0.1:1", "-h"][..], 0),
    ] {
        let (code, output) = run(args);
        assert_eq!(code, Some(expected), "{args:?}: {output}");
        assert!(output.contains("Usage:"), "{args:?}: {output}");
    }
}

const POOL: &str = "127.0.0.1:1";

#[test]
fn a_bad_argument_exits_2_with_one_line_that_echoes_no_value() {
    for (extra, named) in [
        (&["--paswd=s3cret"][..], "argument 3"),
        (&["--paswd", "s3cret"], "argument 3"),
        (&["--passs3cret"], "argument 3"),
        (&["--pass:s3cret"], "argument 3"),
        (&["--native-loop", "--paswd=s3cret"], "--native-loop is missing"),
        (&["--tls-fingerprint", "--passs3cret"], "--tls-fingerprint is missing"),
        (&["-ps3cret"], "argument 3"),
        (&["4", "s3cret"], "too many"),
        (&["", "s3cret"], "too many"),
        (&["--pass", "p", "s3cret"], "thread count"),
        (&["--donate-level", "s3cret"], "--donate-level"),
        (&["--donate-level=s3cret"], "--donate-level"),
        (&["--native-loop", "--pass=s3cret"], "--native-loop is missing"),
        (&["--verify-shares", "--pass=s3cret"], "--verify-shares is missing"),
        (&["--tls-fingerprint", "--pass=s3cret"], "--tls-fingerprint is missing"),
        (&["--pass", "--version"], "--pass is missing"),
        (&["--rig-id", "--native-loop", "off"], "--rig-id is missing"),
    ] {
        let mut args = vec![POOL, "wallet"];
        args.extend_from_slice(extra);
        let (code, output) = run(&args);
        assert_eq!(code, Some(2), "{args:?}: {output}");
        assert!(!output.contains("s3cret"), "{args:?}: {output}");
        assert_eq!(output.lines().count(), 1, "{args:?}: {output}");
        assert!(output.starts_with("Usage error:"), "{args:?}: {output}");
        assert!(output.contains(named), "{args:?}: {output}");
    }
}

#[test]
fn version_is_printed_and_nothing_else_happens() {
    let expected = format!("minertim {}\n", env!("CARGO_PKG_VERSION"));
    for args in [
        &["--version"][..],
        &[POOL, "--version"],
        &[POOL, "wallet", "--version"],
        &["--version", "wallet"],
    ] {
        let (code, output) = run(args);
        assert_eq!(code, Some(0), "{args:?}: {output}");
        assert_eq!(output, expected, "{args:?}");
    }
    let (code, output) = run(&[POOL, "wallet", "--help", "--version"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(output.contains("Usage:"), "{output}");
    assert!(output.contains("--version"), "{output}");
}

/// Arguments that pass the check go on to connect, which fails: nothing
/// listens on the port.
#[test]
fn accepted_arguments_reach_the_connection_and_log_the_version() {
    let pin = "ab".repeat(32);
    let tls_pool = format!("stratum+ssl://{POOL}");
    for args in [
        vec![POOL, "wallet"],
        // Everything `make run` can put on the command line.
        vec![
            &tls_pool, "wallet", "2", "--donate-level", "5", "--native-loop", "off",
            "--verify-shares", "on", "--tls-fingerprint", &pin, "--rig-id", "-my rig",
        ],
        // One dash and no option, so it is the password.
        vec![POOL, "wallet", "--pass", "-x"],
        // Trailing bare flags and empty values are tolerated.
        vec![POOL, "wallet", " ", "--donate-level", " ", "--native-loop", "", "--pass"],
    ] {
        let (code, output) = run(&args);
        assert_eq!(code, Some(1), "{args:?}: {output}");
        assert!(!output.contains("Usage error"), "{args:?}: {output}");
        assert!(output.contains("Failed to initialize"), "{args:?}: {output}");
        let version = format!("MinerTim {}", env!("CARGO_PKG_VERSION"));
        assert!(output.contains(&version), "{args:?}: {output}");
    }
}

/// Asking for every core draws a warning before the connection is tried, which
/// shows the count was used. The default leaves a core free and draws none.
#[test]
fn a_thread_count_after_an_option_is_used() {
    if std::thread::available_parallelism().map_or(1, |n| n.get()) < 2 {
        return;
    }
    let (_, output) = run(&[POOL, "wallet", "--pass", "p", "100000"]);
    assert!(output.contains("leaves none for the pool receiver"), "{output}");
}

#[test]
fn an_empty_thread_count_warns_and_uses_the_default() {
    for empty in ["", " "] {
        let (code, output) = run(&[POOL, "wallet", empty]);
        assert_eq!(code, Some(1), "{empty:?}: {output}");
        assert!(output.contains("the thread count is empty"), "{empty:?}: {output}");
        assert!(!output.contains("Usage error"), "{empty:?}: {output}");
    }
}

#[test]
fn an_unset_wallet_is_refused_before_anything_else_happens() {
    for wallet in [
        "",
        " ",
        "YOUR_WALLET_ADDRESS_HERE",
        "YOUR_WALLET_ADDRESS_HERE.rig",
        "YOUR_WALLET_ADDRESS_HERE+1000",
    ] {
        // The second run has an option whose parser warns, which must not come
        // out ahead of the refusal.
        for extra in [&[][..], &["--native-loop", ""]] {
            let mut args = vec![POOL, wallet];
            args.extend_from_slice(extra);
            let (code, output) = run(&args);
            assert_eq!(code, Some(2), "{args:?}: {output}");
            assert_eq!(output.lines().count(), 1, "{args:?}: {output}");
            assert!(output.starts_with("Usage error:"), "{args:?}: {output}");
            assert!(output.contains("wallet"), "{args:?}: {output}");
        }
    }
}

const WALLET_WARNING: &str = "does not look like a Monero address";

#[test]
fn an_unrecognised_wallet_warns_without_echoing_it_and_continues() {
    let (code, output) = run(&[POOL, "s3cretlogin.rig"]);
    assert_eq!(code, Some(1), "{output}");
    assert!(!output.contains("s3cret"), "{output}");
    assert_eq!(output.matches(WALLET_WARNING).count(), 1, "{output}");
    let warning = output.find(WALLET_WARNING).unwrap();
    let connecting = output.find("Connecting to").expect("connects");
    assert!(warning < connecting, "{output}");
    let line = output.lines().find(|l| l.contains(WALLET_WARNING)).unwrap();
    assert!(line.contains("WARN"), "{output}");
    assert!(output.contains("Failed to initialize"), "{output}");
}

#[test]
fn a_mainnet_shaped_wallet_draws_no_warning() {
    let wallet = format!("4{}.rig+1000", "A".repeat(94));
    let (code, output) = run(&[POOL, &wallet]);
    assert_eq!(code, Some(1), "{output}");
    assert!(!output.contains(WALLET_WARNING), "{output}");
    assert!(output.contains("Failed to initialize"), "{output}");
}
