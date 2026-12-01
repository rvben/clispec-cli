use crate::help;
use crate::runner;

use super::{CheckContext, CheckResult, FormatWalk, PrincipleScore, no_verdict};

pub fn check(ctx: &CheckContext) -> PrincipleScore {
    let help_info = help::parse_help(&ctx.help_text);
    let mut checks = Vec::new();
    // Exit codes the schema declares as outcomes (data states, not failures)
    // count as success: a diff-like tool exits 1 with a valid report on
    // stdout, and that must not fail the output checks.
    let outcome_codes = declared_outcome_codes(ctx);
    let ok_exit = |code: i32| code == 0 || outcome_codes.contains(&code);

    // How to invoke the representative command (its declared `example`, or the
    // discovered subcommand name as a fallback), plus any stdin it wants.
    let probe = ctx.probe();
    // A command the schema declares state-changing is never run; the checks
    // that would run it are skipped with the reason.
    let refused = ctx.refusal();

    let sub_help_info = super::subcommand_help_info(ctx);

    // Check 1: JSON output flag in help (--json, --output, -o, --format)
    // Check both top-level and subcommand help
    let has_json_flag = help_info.has_flag("--json")
        || help_info.has_flag("--output")
        || help_info.has_flag("--format")
        || help_info.has_flag("-o")
        || sub_help_info.as_ref().is_some_and(|h| {
            h.has_flag("--json")
                || h.has_flag("--output")
                || h.has_flag("--format")
                || h.has_flag("-o")
        });
    checks.push(if has_json_flag {
        CheckResult::pass("JSON output flag")
    } else {
        CheckResult::fail("JSON output flag")
    });

    // Check 2: Valid JSON output
    // Try multiple flag conventions to find one that works
    if let Some(reason) = &refused {
        checks.push(CheckResult::skip("Valid JSON output", reason));
    } else if !ctx.subcommand.is_empty() {
        let json_flags: &[&[&str]] = &[
            &["--json"],
            &["-o", "json"],
            &["--output", "json"],
            &["--format", "json"],
        ];
        let walk = ctx.walk_format_probes(&probe, json_flags, |args| {
            let result = runner::run_with_stdin(
                &ctx.binary,
                args,
                probe.stdin.as_deref(),
                runner::PROBE_TIMEOUT,
            );
            if let Some(reason) = no_verdict(&result, args) {
                return Err(reason);
            }
            Ok(ok_exit(result.exit_code)
                && serde_json::from_str::<serde_json::Value>(&result.stdout).is_ok())
        });
        checks.push(match walk {
            FormatWalk::Accepted => CheckResult::pass("Valid JSON output"),
            FormatWalk::Stopped(reason) => CheckResult::skip("Valid JSON output", &reason),
            FormatWalk::Exhausted => CheckResult::fail("Valid JSON output"),
        });
    } else {
        checks.push(CheckResult::fail_with(
            "Valid JSON output",
            "no subcommand to test",
        ));
    }

    // Check 3: structured output when piped. Emitting structured output by
    // default when piped is the SHOULD ideal; a tool MAY keep a human-readable
    // default if it DECLARES it in the schema `output` field, so the behavior is
    // discoverable rather than a surprise. Undeclared human output, or a declared
    // structured default the tool does not actually emit, fails.
    const CHECK_3: &str = "Structured or declared piped output";
    if let Some(reason) = &refused {
        checks.push(CheckResult::skip(CHECK_3, reason));
    } else if !ctx.subcommand.is_empty() {
        let args: Vec<&str> = probe.args.iter().map(|s| s.as_str()).collect();
        let result = runner::run_with_stdin(
            &ctx.binary,
            &args,
            probe.stdin.as_deref(),
            runner::PROBE_TIMEOUT,
        );
        let structured = serde_json::from_str::<serde_json::Value>(&result.stdout).is_ok();
        checks.push(if let Some(reason) = no_verdict(&result, &args) {
            CheckResult::skip(CHECK_3, &reason)
        } else {
            check_3_verdict(structured, declared_defaults(ctx))
        });
    } else {
        checks.push(CheckResult::fail_with(CHECK_3, "no subcommand to test"));
    }

    // Check 4: Structured errors on stderr (the envelope is the last
    // line of stderr per the spec; whole-stderr JSON is also accepted)
    let bad_result = runner::run(
        &ctx.binary,
        &["__nonexistent_command__"],
        runner::PROBE_TIMEOUT,
    );
    checks.push(if stderr_has_error_envelope(&bad_result.stderr) {
        CheckResult::pass("Structured errors")
    } else {
        CheckResult::fail("Structured errors")
    });

    // Check 5: Explicit format selection wins over TTY detection
    // (stdout is piped here, so an explicit human format must still produce
    // non-JSON output). Tools name their human format "text" or "table";
    // probe both vocabularies.
    if let Some(reason) = &refused {
        checks.push(CheckResult::skip("Explicit format wins", reason));
    } else if !ctx.subcommand.is_empty() {
        let text_flags: &[&[&str]] = &[
            &["-o", "text"],
            &["--output", "text"],
            &["--format", "text"],
            &["-o", "table"],
            &["--output", "table"],
            &["--format", "table"],
            &["-o", "yaml"],
            &["--output", "yaml"],
            &["--format", "yaml"],
            &["-o", "raw"],
            &["--output", "raw"],
            &["--format", "raw"],
        ];
        let mut attempts = Vec::new();
        let walk = ctx.walk_format_probes(&probe, text_flags, |args| {
            let result = runner::run_with_stdin(
                &ctx.binary,
                args,
                probe.stdin.as_deref(),
                runner::PROBE_TIMEOUT,
            );
            attempts.push(format!(
                "{}: exit {}, stdout={:?}, stderr={:?}",
                args.join(" "),
                result.exit_code,
                result.stdout.trim(),
                result.stderr.trim()
            ));
            if let Some(reason) = no_verdict(&result, args) {
                return Err(reason);
            }
            // Non-empty stdout required: a tool that treats -o as an output
            // filename exits 0 with empty stdout and must not pass.
            Ok(ok_exit(result.exit_code)
                && !result.stdout.trim().is_empty()
                && serde_json::from_str::<serde_json::Value>(&result.stdout).is_err())
        });
        checks.push(match walk {
            FormatWalk::Accepted => CheckResult::pass("Explicit format wins"),
            FormatWalk::Stopped(reason) => CheckResult::skip("Explicit format wins", &reason),
            FormatWalk::Exhausted => {
                CheckResult::fail_with("Explicit format wins", &attempts.join("; "))
            }
        });
    } else {
        checks.push(CheckResult::fail_with(
            "Explicit format wins",
            "no subcommand to test",
        ));
    }

    PrincipleScore::new("Structured Output", checks, 5)
}

/// Exit codes the schema's `outcomes` array declares as data states.
fn declared_outcome_codes(ctx: &CheckContext) -> Vec<i32> {
    ctx.schema_json
        .as_ref()
        .and_then(|s| s.get("outcomes"))
        .and_then(|o| o.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|o| o.get("code").and_then(serde_json::Value::as_i64))
                .map(|c| c as i32)
                .collect()
        })
        .unwrap_or_default()
}

/// Check 3's verdict on a probe's output, judged by each declared default in
/// turn: the probe passes if any of them accepts it, and otherwise fails as
/// the first one judged it.
fn check_3_verdict(structured: bool, defaults: Vec<(&'static str, Option<String>)>) -> CheckResult {
    const CHECK_3: &str = "Structured or declared piped output";
    let judge = |source: &str, default: Option<String>| {
        if structured {
            CheckResult::pass_with(CHECK_3, "structured by default when piped")
        } else if let Some(format) = default.as_deref().filter(|f| is_human_format(f)) {
            CheckResult::pass_with(
                CHECK_3,
                &format!("declared human default (output.{source} = {format})"),
            )
        } else if let Some(format) = default
            .as_deref()
            .filter(|f| source == "ci" && *f != "json")
        {
            // A declared CI format the scorer cannot parse (yaml, toml) is
            // taken as declared, like a human one. The piped default is
            // judged as clispec 0.3.0 judged it, which fails such a format.
            CheckResult::pass_with(
                CHECK_3,
                &format!("declared default (output.{source} = {format}), not parsed"),
            )
        } else if let Some(format) = default {
            CheckResult::fail_with(
                CHECK_3,
                &format!("declares output.{source} = {format} but does not emit it"),
            )
        } else {
            CheckResult::fail_with(
                CHECK_3,
                "not structured when piped and no `output` default declared",
            )
        }
    };
    let mut verdicts = defaults
        .into_iter()
        .map(|(source, default)| judge(source, default));
    let first = verdicts.next().expect("the piped default is always judged");
    if first.passed {
        first
    } else {
        verdicts.find(|v| v.passed).unwrap_or(first)
    }
}

/// The declared defaults a probe's output is judged by in the scorer's
/// environment: the piped default, since the scorer captures stdout, and the
/// declared CI default as well while a declared CI marker is active. The CI
/// default only adds a way to pass: a probe may select a format of its own,
/// which the scorer cannot tell, so it is never held to the CI default alone.
fn declared_defaults(ctx: &CheckContext) -> Vec<(&'static str, Option<String>)> {
    declared_defaults_with(ctx, |name| std::env::var(name).ok())
}

fn declared_defaults_with(
    ctx: &CheckContext,
    getenv: impl Fn(&str) -> Option<String>,
) -> Vec<(&'static str, Option<String>)> {
    let output = ctx.schema_json.as_ref().and_then(|s| s.get("output"));
    let piped = output
        .and_then(|o| o.get("piped"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let mut defaults = vec![("piped", piped)];
    let in_declared_ci = output
        .and_then(|o| o.get("ci_env_vars"))
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .any(|name| getenv(name).is_some_and(|value| crate::ci_marker_active(&value)));
    if in_declared_ci && let Some(ci) = output.and_then(|o| o.get("ci")).and_then(|v| v.as_str()) {
        defaults.push(("ci", Some(ci.to_string())));
    }
    defaults
}

/// Whether a format name is human-readable (non-structured).
fn is_human_format(format: &str) -> bool {
    matches!(format, "text" | "table" | "plain")
}

/// True when stderr carries a structured error envelope with a `kind`,
/// either as its last non-empty line (the spec rule) or as the whole stream.
fn stderr_has_error_envelope(stderr: &str) -> bool {
    let has_kind = |v: &serde_json::Value| {
        v.get("error")
            .and_then(|e| e.get("kind"))
            .is_some_and(|k| k.is_string())
    };
    if let Some(last_line) = stderr.lines().rev().find(|l| !l.trim().is_empty())
        && serde_json::from_str::<serde_json::Value>(last_line).is_ok_and(|v| has_kind(&v))
    {
        return true;
    }
    serde_json::from_str::<serde_json::Value>(stderr).is_ok_and(|v| has_kind(&v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_on_last_line_after_progress() {
        let stderr = "Fetching services...\ndone.\n{\"error\": {\"kind\": \"auth\", \"message\": \"expired\"}}\n";
        assert!(stderr_has_error_envelope(stderr));
    }

    #[test]
    fn whole_stderr_envelope_accepted() {
        let stderr = "{\n  \"error\": {\n    \"kind\": \"auth\"\n  }\n}\n";
        assert!(stderr_has_error_envelope(stderr));
    }

    #[test]
    fn prose_only_stderr_rejected() {
        assert!(!stderr_has_error_envelope("Error: something went wrong\n"));
        assert!(!stderr_has_error_envelope(""));
    }

    #[test]
    fn envelope_without_kind_rejected() {
        let stderr = "{\"error\": {\"message\": \"expired\"}}\n";
        assert!(!stderr_has_error_envelope(stderr));
    }

    fn ctx_with(schema: serde_json::Value) -> CheckContext {
        CheckContext {
            binary: "x".to_string(),
            subcommand: vec![],
            help_text: String::new(),
            schema_json: Some(schema),
        }
    }

    #[test]
    fn declared_default_reads_output_field() {
        let ctx = ctx_with(serde_json::json!({"output": {"tty": "text", "piped": "text"}}));
        assert_eq!(
            declared_defaults_with(&ctx, |_| None),
            vec![("piped", Some("text".into()))]
        );
        assert_eq!(
            declared_defaults_with(&ctx_with(serde_json::json!({})), |_| None),
            vec![("piped", None)]
        );
    }

    #[test]
    fn a_declared_ci_default_is_judged_besides_the_piped_one_in_ci() {
        let ctx = ctx_with(serde_json::json!({
            "output": {
                "tty": "text", "piped": "json", "ci": "table",
                "ci_env_vars": ["CI", "GITLAB_CI"]
            }
        }));
        assert_eq!(
            declared_defaults_with(&ctx, |name| (name == "GITLAB_CI").then(|| "true".into())),
            vec![("piped", Some("json".into())), ("ci", Some("table".into()))]
        );
        assert_eq!(
            declared_defaults_with(&ctx, |_| None),
            vec![("piped", Some("json".into()))]
        );
    }

    #[test]
    fn a_declared_ci_marker_is_read_by_the_schema_rule() {
        let ctx = ctx_with(serde_json::json!({
            "output": {"piped": "json", "ci": "table", "ci_env_vars": ["TEST_CI"]}
        }));
        let judged_in_ci = |value: &'static str| {
            declared_defaults_with(&ctx, move |name| (name == "TEST_CI").then(|| value.into()))
                .len()
                == 2
        };
        // Any non-empty value other than `0` or `false` marks CI.
        for active in ["true", "1", "local", "no", "off", " "] {
            assert!(judged_in_ci(active), "TEST_CI={active:?}");
        }
        for inactive in ["", "0", "false", "FALSE"] {
            assert!(!judged_in_ci(inactive), "TEST_CI={inactive:?}");
        }
    }

    #[test]
    fn the_ci_default_only_adds_a_way_to_pass_check_3() {
        let defaults = |piped: Option<&str>, ci: Option<&str>| {
            let mut d = vec![("piped", piped.map(str::to_string))];
            if let Some(ci) = ci {
                d.push(("ci", Some(ci.to_string())));
            }
            d
        };
        // Text the piped default accepts passes whatever CI declares: the
        // probe may have selected text itself, or be a stream of records.
        let v = check_3_verdict(false, defaults(Some("text"), Some("json")));
        assert!(v.passed, "{:?}", v.detail);
        assert!(
            v.detail
                .as_deref()
                .unwrap_or_default()
                .contains("output.piped"),
            "{:?}",
            v.detail
        );
        // Where both accept it, it passes as the piped default judged it.
        let v = check_3_verdict(false, defaults(Some("text"), Some("table")));
        assert_eq!(
            v.detail.as_deref(),
            Some("declared human default (output.piped = text)")
        );
        // Text the CI default accepts passes in CI where the piped one fails.
        let v = check_3_verdict(false, defaults(Some("json"), Some("text")));
        assert!(v.passed, "{:?}", v.detail);
        assert!(
            v.detail
                .as_deref()
                .unwrap_or_default()
                .contains("output.ci"),
            "{:?}",
            v.detail
        );
        // Controls: outside CI that text fails, as it does when neither
        // default accepts it, reported as the piped default judged it.
        let v = check_3_verdict(false, defaults(Some("json"), None));
        assert!(!v.passed);
        let v = check_3_verdict(false, defaults(None, Some("json")));
        assert!(!v.passed);
        assert!(
            v.detail
                .as_deref()
                .unwrap_or_default()
                .contains("no `output` default"),
            "{:?}",
            v.detail
        );
        assert!(check_3_verdict(true, defaults(Some("text"), None)).passed);
    }

    /// Check 3's verdict for a tool that prints `stdout` under `schema`.
    fn check_3_on(stdout: &str, schema: serde_json::Value) -> CheckResult {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("clispec-check3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join(format!("tool-{}", stdout.len()));
        std::fs::write(&tool, format!("#!/bin/sh\nprintf '%s\\n' '{stdout}'\n")).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ctx = CheckContext {
            binary: tool.display().to_string(),
            subcommand: vec!["status".to_string()],
            ..ctx_with(schema)
        };
        let result = check(&ctx)
            .checks
            .into_iter()
            .find(|c| c.name == "Structured or declared piped output")
            .unwrap();
        let _ = std::fs::remove_file(&tool);
        result
    }

    #[test]
    fn a_declared_ci_format_the_scorer_cannot_parse_is_taken_as_declared() {
        let json_or = |ci: &str| {
            vec![
                ("piped", Some("json".to_string())),
                ("ci", Some(ci.to_string())),
            ]
        };
        let v = check_3_verdict(false, json_or("toml"));
        assert!(v.passed, "{:?}", v.detail);
        assert_eq!(
            v.detail.as_deref(),
            Some("declared default (output.ci = toml), not parsed")
        );
        // Controls: a declared JSON CI default must parse.
        assert!(!check_3_verdict(false, json_or("json")).passed);
        // The piped default is judged as clispec 0.3.0 judged it: a format
        // the scorer cannot parse fails, and JSON must parse.
        let schema = |piped: &str| serde_json::json!({"output": {"piped": piped}, "commands": [{"name": "status", "effects": "read_only"}]});
        assert!(!check_3_on("healthy = true", schema("toml")).passed);
        assert!(!check_3_on("healthy = true", schema("json")).passed);
        assert!(check_3_on("{}", schema("json")).passed);
    }

    #[test]
    fn human_formats_classified() {
        assert!(is_human_format("text"));
        assert!(is_human_format("table"));
        assert!(!is_human_format("json"));
        assert!(!is_human_format("yaml"));
    }
}
