//! Opt-in macOS power assertion, held by a `caffeinate` child (#107).

use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub const FLAG: &str = "--keep-awake";
const ENV: &str = "MINERTIM_KEEP_AWAKE";
const CAFFEINATE: &str = "/usr/bin/caffeinate";
/// How long startup watches the child for an early exit.
const GRACE: Duration = Duration::from_millis(500);

/// Whether keep-awake was asked for. Call only after `check_args`, which refuses
/// the flag where another option's value belongs.
pub fn requested(args: &[String]) -> bool {
    requested_with(args, std::env::var(ENV).ok().as_deref())
}

/// The flag turns it on; otherwise the environment decides, defaulting to off.
fn requested_with(args: &[String], env_value: Option<&str>) -> bool {
    args.iter().any(|a| a == FLAG) || super::parse_switch_with(&[], ENV, ENV, env_value, false, false)
}

/// Keep the system awake for as long as this process lives. A failure only
/// warns. Hold the returned child until exit; `-w` releases the assertion.
pub fn enable() -> Option<Child> {
    if !cfg!(target_os = "macos") {
        log::warn!("Keep-awake is unsupported on this platform; the system may still sleep.");
        return None;
    }
    acquire(CAFFEINATE)
}

/// Run `program` for this process and report the outcome.
fn acquire(program: &str) -> Option<Child> {
    match start(program, std::process::id(), GRACE) {
        Ok(child) => {
            log::info!(
                "Keep-awake is on: idle system sleep is held off while the miner runs. \
                 The display may still sleep."
            );
            Some(child)
        }
        Err(e) => {
            log::warn!("Keep-awake failed, the system may sleep: {e}");
            None
        }
    }
}

/// Warn if the child has exited since startup. Reaps it and clears `child`, so
/// the warning is given once.
pub fn check(child: &mut Option<Child>) {
    let Some(running) = child else { return };
    let why = match running.try_wait() {
        Ok(None) => return,
        Ok(Some(status)) => format!("caffeinate exited ({status})"),
        Err(e) => format!("could not check caffeinate: {e}"),
    };
    log::warn!("Keep-awake is no longer on, the system may sleep: {why}");
    *child = None;
}

/// Start `program` as `caffeinate`, watching `pid`, and fail if it exits within
/// `grace`. No `-d`: the display may sleep.
fn start(program: &str, pid: u32, grace: Duration) -> Result<Child, String> {
    let mut child = Command::new(program)
        .args(["-i", "-s", "-w", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Err(format!("{program} exited at once ({status})")),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => return Ok(child),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("could not check {program}: {e}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(extra: &[&str]) -> Vec<String> {
        ["minertim", "pool:1", "wallet"]
            .iter()
            .chain(extra)
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn keep_awake_is_off_unless_asked_for() {
        assert!(!requested_with(&argv(&[]), None));
        for off in ["", " ", "off", "false", "no", "0", "OFF", "maybe", "2"] {
            assert!(!requested_with(&argv(&[]), Some(off)), "{off:?}");
        }
        // Only the exact flag counts.
        assert!(!requested_with(&argv(&["--pass=--keep-awake"]), None));
    }

    #[test]
    fn keep_awake_is_turned_on_by_the_flag_or_the_environment() {
        for on in ["on", "true", "yes", "1", " ON "] {
            assert!(requested_with(&argv(&[]), Some(on)), "{on:?}");
        }
        for env in [None, Some(""), Some("off"), Some("maybe")] {
            assert!(requested_with(&argv(&["--keep-awake"]), env), "{env:?}");
        }
    }

    #[test]
    fn a_program_that_cannot_run_or_exits_at_once_is_a_failure() {
        let long = Duration::from_secs(10);
        let err = start("/nonexistent/caffeinate", std::process::id(), long).unwrap_err();
        assert!(err.starts_with("could not run"), "{err}");
        for program in ["/usr/bin/false", "/usr/bin/true"] {
            let err = start(program, std::process::id(), long).map(|mut c| c.wait()).unwrap_err();
            assert!(err.contains("exited at once"), "{program}: {err}");
        }
    }

    /// Records what the current thread logs; other tests run in parallel.
    struct Capture;

    thread_local! {
        static LOGGED: std::cell::RefCell<Vec<(log::Level, String)>> = Default::default();
    }

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, record: &log::Record) {
            LOGGED.with_borrow_mut(|l| l.push((record.level(), record.args().to_string())));
        }
        fn flush(&self) {}
    }

    fn capture_logs() {
        static INSTALL: std::sync::Once = std::sync::Once::new();
        INSTALL.call_once(|| {
            log::set_logger(&Capture).expect("no other test installs a logger");
            log::set_max_level(log::LevelFilter::Trace);
        });
    }

    #[test]
    fn a_child_that_exits_later_is_warned_about_once_and_reaped() {
        capture_logs();
        let mut child = Some(Command::new("/bin/sleep").arg("60").spawn().expect("sleep"));
        check(&mut child);
        check(&mut child);
        assert!(child.is_some(), "a running child was given up");
        assert_eq!(LOGGED.take(), [], "warned about a running child");

        child.as_mut().unwrap().kill().expect("kill");
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.is_some() {
            assert!(Instant::now() < deadline, "the exit was not noticed");
            check(&mut child);
            thread::sleep(Duration::from_millis(20));
        }
        check(&mut child);
        let logged = LOGGED.take();
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert_eq!(logged[0].0, log::Level::Warn, "{logged:?}");
        assert!(logged[0].1.starts_with("Keep-awake is no longer on"), "{logged:?}");
    }

    #[test]
    fn a_failure_to_acquire_warns_once_and_carries_on() {
        capture_logs();
        assert!(acquire("/usr/bin/false").is_none());
        let logged = LOGGED.take();
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert_eq!(logged[0].0, log::Level::Warn, "{logged:?}");
        assert!(logged[0].1.starts_with("Keep-awake failed"), "{logged:?}");
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::*;

        /// Kills and reaps, so a failed assert leaves no stray process.
        struct Reap(Child);

        impl Drop for Reap {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        /// The `pmset` lines for assertions held by exactly `pid`.
        fn held_by(pid: u32) -> Vec<String> {
            let out = Command::new("/usr/bin/pmset")
                .args(["-g", "assertions"])
                .output()
                .expect("pmset");
            assert!(out.status.success());
            let holder = format!("pid {pid}(");
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter(|l| l.trim_start().starts_with(&holder))
                .map(str::to_string)
                .collect()
        }

        fn on_ac_power() -> bool {
            let out = Command::new("/usr/bin/pmset").args(["-g", "batt"]).output().expect("pmset");
            String::from_utf8_lossy(&out.stdout).contains("'AC Power'")
        }

        #[test]
        fn the_child_holds_an_idle_sleep_assertion_and_not_a_display_one() {
            let child = Reap(start(CAFFEINATE, std::process::id(), GRACE).expect("start"));
            let pid = child.0.id();
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut held = held_by(pid);
            while !held.iter().any(|l| l.contains("PreventUserIdleSystemSleep"))
                && Instant::now() < deadline
            {
                thread::sleep(Duration::from_millis(50));
                held = held_by(pid);
            }
            assert!(held.iter().any(|l| l.contains("PreventUserIdleSystemSleep")), "{held:?}");
            // `-s` is documented as valid on AC power only.
            if on_ac_power() {
                assert!(held.iter().any(|l| l.contains(" PreventSystemSleep ")), "{held:?}");
            }
            assert!(!held.iter().any(|l| l.contains("DisplaySleep")), "{held:?}");
        }

        #[test]
        fn the_child_exits_when_the_watched_process_is_killed() {
            let mut watched = Reap(Command::new("/bin/sleep").arg("60").spawn().expect("sleep"));
            let mut child = Reap(start(CAFFEINATE, watched.0.id(), GRACE).expect("start"));
            assert!(child.0.try_wait().expect("wait").is_none());

            watched.0.kill().expect("kill");
            watched.0.wait().expect("wait");
            let deadline = Instant::now() + Duration::from_secs(10);
            while child.0.try_wait().expect("wait").is_none() {
                assert!(Instant::now() < deadline, "caffeinate outlived the watched process");
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}
