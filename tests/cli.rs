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
