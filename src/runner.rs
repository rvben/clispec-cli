use std::io::Read;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

pub struct RunResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    /// The probe was given stdin and the timeout ended it. The timeout
    /// covers writing that input, so a tool that takes its input slowly can
    /// run out of time it would have had after the write, and such a probe
    /// shows nothing about the tool.
    pub timed_out_with_input: bool,
}

/// Safety ceiling for a single probe. Generous on purpose: it exists only to
/// stop a genuinely hung tool from hanging the scorer, not to penalize a tool
/// that is merely slow (e.g. one that does a network lookup before erroring).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

pub fn run(binary: &str, args: &[&str], timeout: Duration) -> RunResult {
    run_full(binary, args, timeout, &[], None)
}

/// Run a binary, feeding `stdin` to its standard input. Used to probe tools
/// whose representative command reads from stdin (declared via a schema
/// `example`).
pub fn run_with_stdin(
    binary: &str,
    args: &[&str],
    stdin: Option<&str>,
    timeout: Duration,
) -> RunResult {
    run_full(binary, args, timeout, &[], stdin)
}

/// Forcibly terminate a probed child and reap it. On Unix the child runs in its
/// own process group (see `process_group(0)` at spawn), so we signal the whole
/// group: a probed tool that forked grandchildren (e.g. a shell running
/// `sleep`) would otherwise keep the stdout/stderr pipes open and block the
/// reader threads past the timeout.
fn kill_and_reap(child: &mut Child) {
    #[cfg(unix)]
    {
        let pgid = child.id() as i32;
        // SAFETY: kill(2) with a negative pid signals the process group; an
        // invalid/exited group is a harmless ESRCH.
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Run a binary with additional environment variable overrides.
/// Used to probe behavior in a sanitized environment (e.g. `schema` with
/// HOME pointing at an empty directory to prove it needs no config).
pub fn run_with_env(
    binary: &str,
    args: &[&str],
    timeout: Duration,
    envs: &[(&str, &str)],
) -> RunResult {
    run_full(binary, args, timeout, envs, None)
}

fn run_full(
    binary: &str,
    args: &[&str],
    timeout: Duration,
    envs: &[(&str, &str)],
    stdin: Option<&str>,
) -> RunResult {
    let mut command = Command::new(binary);
    command
        .args(args)
        .stdin(if stdin.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    // Put the child in its own process group so a timeout can signal the whole
    // group, taking any grandchildren (and the pipes they hold) down with it.
    #[cfg(unix)]
    command.process_group(0);
    for (key, value) in envs {
        command.env(key, value);
    }

    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            return RunResult {
                stdout: String::new(),
                stderr: format!("Failed to execute {binary}: {e}"),
                exit_code: -1,
                timed_out_with_input: false,
            };
        }
    };

    // Drain stdout/stderr on threads so a chatty child can't deadlock on a full
    // pipe buffer while we poll for completion.
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = stdout_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = stderr_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    // Wait up to `timeout`, killing the child if it overruns. A hanging probed
    // tool must never hang the scorer. Output captured before the kill is kept
    // as-is (no synthetic message that would clobber a tool's last-line error
    // envelope); the -1 exit code signals the abnormal termination.
    let start = Instant::now();

    // Feed stdin (if any) on its own thread, then close it so the child sees
    // EOF. A child that stops reading would block the write once the pipe
    // buffer fills, so the write runs inside the timeout rather than before
    // it; killing the child closes the pipe and ends the write.
    let writer = stdin.zip(child.stdin.take()).map(|(input, mut pipe)| {
        let input = input.to_string();
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = pipe.write_all(input.as_bytes());
        })
    });
    // The exit code, and whether the scorer ended the child itself: a child
    // killed by a signal of its own also reports -1, but finished on its own.
    let had_input = writer.is_some();
    let mut timed_out = false;
    let (exit_code, killed) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (status.code().unwrap_or(-1), false),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    kill_and_reap(&mut child);
                    break (-1, true);
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            // try_wait errored (e.g. the child was already reaped). Make sure
            // the child is gone and its pipes are closed so the reader threads
            // reach EOF — otherwise the join() below would block forever.
            Err(_) => {
                kill_and_reap(&mut child);
                break (-1, true);
            }
        }
    };

    // The child can exit while a process it started still reads its stdin.
    // The probe is complete only once all of the input is written, within the
    // same deadline; past it the whole group is killed, which ends the write.
    let exit_code = match writer {
        Some(writer) if !killed => {
            while !writer.is_finished() && start.elapsed() < timeout {
                std::thread::sleep(Duration::from_millis(15));
            }
            if writer.is_finished() {
                exit_code
            } else {
                timed_out = true;
                kill_and_reap(&mut child);
                -1
            }
        }
        _ => exit_code,
    };

    let stdout = String::from_utf8_lossy(&stdout_handle.join().unwrap_or_default()).to_string();
    let stderr = String::from_utf8_lossy(&stderr_handle.join().unwrap_or_default()).to_string();

    RunResult {
        stdout,
        stderr,
        exit_code,
        timed_out_with_input: had_input && timed_out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_that_never_reads_stdin_is_killed_at_the_timeout() {
        // Far more than a pipe buffer holds, so a write made before the
        // timeout starts would block forever on a child that never reads.
        let input = "x".repeat(4 * 1024 * 1024);
        let start = Instant::now();
        let r = run_full(
            "sleep",
            &["30"],
            Duration::from_millis(500),
            &[],
            Some(&input),
        );
        assert_eq!(r.exit_code, -1);
        assert!(r.timed_out_with_input);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "took {:?}",
            start.elapsed()
        );
    }

    /// A child that ends at once through `exit`, leaving a background process
    /// holding its stdin, which starts reading after `delay` (or never, for
    /// `None`). Stdin is passed on through fd 3 because dash, the `sh` of
    /// Debian and Ubuntu, gives a background job /dev/null as its stdin.
    fn handoff(delay: Option<&str>, exit: &str) -> String {
        let reader = match delay {
            Some(d) => format!("(sleep {d}; cat >/dev/null)"),
            None => "sleep 30".to_string(),
        };
        format!("exec 3<&0; {reader} <&3 3<&- >/dev/null 2>&1 & exec 3<&-; {exit}")
    }

    /// The POSIX shells on this machine that the handoff tests run under.
    fn shells() -> Vec<&'static str> {
        ["sh", "/bin/dash"]
            .into_iter()
            .filter(|s| !s.starts_with('/') || std::path::Path::new(s).exists())
            .collect()
    }

    #[test]
    fn a_probe_ends_only_once_its_stdin_is_written() {
        // Far more than a pipe buffer holds, so the write outlasts the parent.
        let input = "z".repeat(1024 * 1024);
        // A child that exits normally, and one that a signal of its own ends.
        for (exit, code) in [("exit 0", 0), ("kill -TERM $$", -1)] {
            for shell in shells() {
                let start = Instant::now();
                let script = handoff(Some("0.4"), exit);
                let r = run_full(
                    shell,
                    &["-c", &script],
                    Duration::from_secs(10),
                    &[],
                    Some(&input),
                );
                assert_eq!(r.exit_code, code, "{shell}: {exit}");
                assert!(!r.timed_out_with_input, "{shell}: {exit}");
                assert!(
                    start.elapsed() >= Duration::from_millis(300),
                    "{shell}: {exit}: returned before the input was read: {:?}",
                    start.elapsed()
                );
            }
        }
    }

    #[test]
    fn unread_stdin_after_the_child_exits_times_the_probe_out() {
        let input = "z".repeat(1024 * 1024);
        for shell in shells() {
            let start = Instant::now();
            let script = handoff(None, "exit 0");
            let r = run_full(
                shell,
                &["-c", &script],
                Duration::from_millis(500),
                &[],
                Some(&input),
            );
            assert_eq!(r.exit_code, -1, "{shell}");
            assert!(r.timed_out_with_input, "{shell}");
            let elapsed = start.elapsed();
            assert!(
                elapsed >= Duration::from_millis(450),
                "{shell}: ended early: {elapsed:?}"
            );
            assert!(
                elapsed < Duration::from_secs(10),
                "{shell}: took {elapsed:?}"
            );
        }
    }

    #[test]
    fn a_child_that_times_out_after_reading_its_input_timed_out_with_input() {
        // The whole input is written at once, and the child still runs out
        // of time: part of that time went to the write, so the timeout says
        // nothing certain about the tool.
        let r = run_full(
            "sh",
            &["-c", "cat >/dev/null; sleep 5; echo done"],
            Duration::from_millis(300),
            &[],
            Some("small input"),
        );
        assert_eq!(r.exit_code, -1);
        assert!(r.timed_out_with_input);
    }

    #[test]
    fn stdin_reaches_a_child_that_reads_it() {
        let input = "y".repeat(1024 * 1024);
        let r = run_full("wc", &["-c"], Duration::from_secs(10), &[], Some(&input));
        assert_eq!(r.exit_code, 0);
        assert!(!r.timed_out_with_input);
        assert_eq!(r.stdout.trim(), "1048576");
    }

    #[test]
    fn run_echo() {
        let result = run("echo", &["hello"], Duration::from_secs(5));
        assert_eq!(result.exit_code, 0);
        assert_eq!(result.stdout.trim(), "hello");
    }

    #[test]
    fn run_nonexistent_binary() {
        let result = run("nonexistent_binary_xyz", &[], Duration::from_secs(5));
        assert_eq!(result.exit_code, -1);
        assert!(!result.stderr.is_empty());
    }

    #[test]
    fn run_captures_stderr_of_fast_failing_command() {
        let r = run(
            "sh",
            &["-c", "printf '{\"error\":{\"kind\":\"x\"}}' >&2; exit 2"],
            Duration::from_secs(5),
        );
        assert_eq!(r.exit_code, 2, "stderr was {:?}", r.stderr);
        assert!(
            r.stderr.contains("\"kind\""),
            "lost fast stderr: {:?}",
            r.stderr
        );
    }

    #[test]
    fn run_kills_on_timeout() {
        // A probed tool that hangs must not hang the scorer: the run returns
        // near the timeout, not after sleep 5. The trailing `echo` keeps the
        // shell from exec-optimizing away, so `sleep` runs as a forked
        // grandchild that inherits the pipes — this only returns promptly if
        // the whole process group is killed (not just the direct child).
        let start = std::time::Instant::now();
        let result = run(
            "sh",
            &["-c", "sleep 5; echo done"],
            Duration::from_millis(300),
        );
        assert!(!result.timed_out_with_input);
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_secs(3),
            "should return near the timeout, took {elapsed:?}"
        );
        assert_ne!(
            result.exit_code, 0,
            "a killed process must not report success"
        );
    }
}
