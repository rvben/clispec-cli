use crate::runner;

use super::{CheckContext, CheckResult, FormatWalk, PrincipleScore, Probe, no_verdict};

pub fn check(ctx: &CheckContext) -> PrincipleScore {
    let mut checks = Vec::new();

    if let Some(reason) = ctx.refusal() {
        checks.push(CheckResult::skip("Clean stdout when piped", &reason));
        checks.push(CheckResult::skip("Messages on stderr only", &reason));
    } else if !ctx.subcommand.is_empty() {
        // One probe settles both: a clean structured stream confirms data
        // and diagnostics are separated.
        let clean = structured_stdout_is_clean(ctx, &ctx.probe());
        for name in ["Clean stdout when piped", "Messages on stderr only"] {
            checks.push(match &clean {
                Clean::Yes => CheckResult::pass(name),
                Clean::Unknown(reason) => CheckResult::skip(name, reason),
                Clean::No => CheckResult::fail(name),
            });
        }
    } else {
        checks.push(CheckResult::fail_with(
            "Clean stdout when piped",
            "no subcommand to test",
        ));
        checks.push(CheckResult::fail_with(
            "Messages on stderr only",
            "no subcommand to test",
        ));
    }

    PrincipleScore::new("Stderr/Stdout Separation", checks, 2)
}

/// Whether the probe showed clean structured stdout.
enum Clean {
    Yes,
    No,
    /// Nothing the scorer ran showed it, and it stopped before a format probe
    /// that might have, for this reason.
    Unknown(String),
}

/// Whether the tool yields clean JSON on stdout - as its piped default, or via an
/// explicit JSON format flag (for a tool with a declared human default). A clean
/// structured stream confirms data and diagnostics are separated.
fn structured_stdout_is_clean(ctx: &CheckContext, probe: &Probe) -> Clean {
    let base: Vec<&str> = probe.args.iter().map(|s| s.as_str()).collect();
    let bare = runner::run_with_stdin(
        &ctx.binary,
        &base,
        probe.stdin.as_deref(),
        runner::PROBE_TIMEOUT,
    );
    if let Some(reason) = no_verdict(&bare, &base) {
        return Clean::Unknown(reason);
    }
    if serde_json::from_str::<serde_json::Value>(&bare.stdout).is_ok() {
        return Clean::Yes;
    }
    let json_flags: &[&[&str]] = &[
        &["--json"],
        &["-o", "json"],
        &["--output", "json"],
        &["--format", "json"],
    ];
    let walk = ctx.walk_format_probes(probe, json_flags, |args| {
        let result = runner::run_with_stdin(
            &ctx.binary,
            args,
            probe.stdin.as_deref(),
            runner::PROBE_TIMEOUT,
        );
        if let Some(reason) = no_verdict(&result, args) {
            return Err(reason);
        }
        Ok(serde_json::from_str::<serde_json::Value>(&result.stdout).is_ok())
    });
    match walk {
        FormatWalk::Accepted => Clean::Yes,
        FormatWalk::Exhausted => Clean::No,
        FormatWalk::Stopped(reason) => Clean::Unknown(reason),
    }
}
