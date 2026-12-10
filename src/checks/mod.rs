pub mod bounded;
pub mod idempotent;
pub mod interactive;
pub mod output;
pub mod schema;
pub mod streams;

use serde::Serialize;

/// The v0.3 conformance checklist (clispec.dev/#conformance), grouped into the
/// checks this scorer can verify generically without domain credentials.
/// checklist item. Every scored check MUST map to exactly one of these ids;
/// a check that cites no checklist item has no basis in the spec and must
/// not award or deduct points. The summaries are abbreviations for review,
/// not normative text - the published spec is authoritative.
pub const CHECKLIST_ITEMS: [(&str, &str); 10] = [
    (
        "structured-output",
        "Structured output when piped; explicit format flag wins over TTY detection",
    ),
    (
        "error-envelope",
        "On failure, exits non-zero with the error envelope as the last line of stderr",
    ),
    (
        "schema-validates",
        "Exposes a flat schema whose output validates against clispec.dev/schema/v0.3.json",
    ),
    (
        "schema-offline",
        "schema succeeds with no authentication, no configuration file, and no network",
    ),
    (
        "help-mentions-schema",
        "Root --help output mentions the schema subcommand",
    ),
    (
        "stream-separation",
        "Data to stdout and diagnostics to stderr in every output mode",
    ),
    (
        "non-interactive",
        "Runs to completion without a TTY; flag alternative for every interactive prompt",
    ),
    (
        "confirmation-refusal",
        "Commands that would prompt refuse without a TTY via confirmation_required",
    ),
    (
        "idempotent-repeats",
        "Commands declare effects; idempotent operations use conflict for incompatible state",
    ),
    (
        "bounded-lists",
        "Only unbounded data commands require declared pagination and field selection",
    ),
];

/// The checklist item a named check verifies. Returns `None` for unknown
/// check names; the unit tests below reject any check without a mapping.
pub fn checklist_item(check_name: &str) -> Option<&'static str> {
    let id = match check_name {
        "JSON output flag"
        | "Valid JSON output"
        | "Structured or declared piped output"
        | "Explicit format wins" => "structured-output",
        "Structured errors" => "error-envelope",
        "schema command exists"
        | "Valid JSON schema"
        | "Validates against clispec v0.3"
        | "Error kinds documented"
        | "Output fields declared"
        | "Global args declared"
        | "Exit codes on error kinds"
        | "Effects on all commands" => "schema-validates",
        "schema works without config" => "schema-offline",
        "schema mentioned in --help" => "help-mentions-schema",
        "Clean stdout when piped" | "Messages on stderr only" => "stream-separation",
        "No TTY hang" => "non-interactive",
        "--yes flag" => "confirmation-refusal",
        "Effects declarations" | "Idempotent conflict contract" => "idempotent-repeats",
        "Cardinality declarations"
        | "Unbounded pagination declarations"
        | "Unbounded field selection" => "bounded-lists",
        _ => return None,
    };
    Some(id)
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckResult {
    pub name: String,
    pub passed: bool,
    pub detail: Option<String>,
    /// Conformance checklist item this check verifies (see CHECKLIST_ITEMS).
    /// A skipped check verified nothing, so it names none: a reader that
    /// counts each unpassed check's item as unsatisfied stays right.
    pub checklist: Option<&'static str>,
    /// The scorer did not run the check (see [`CheckResult::skip`]). A
    /// skipped check neither earns nor costs points.
    pub skipped: bool,
}

impl CheckResult {
    pub fn pass(name: &str) -> Self {
        Self {
            name: name.to_string(),
            passed: true,
            detail: None,
            checklist: checklist_item(name),
            skipped: false,
        }
    }

    pub fn pass_with(name: &str, detail: &str) -> Self {
        Self {
            name: name.to_string(),
            passed: true,
            detail: Some(detail.to_string()),
            checklist: checklist_item(name),
            skipped: false,
        }
    }

    pub fn fail(name: &str) -> Self {
        Self {
            name: name.to_string(),
            passed: false,
            detail: None,
            checklist: checklist_item(name),
            skipped: false,
        }
    }

    pub fn fail_with(name: &str, detail: &str) -> Self {
        Self {
            name: name.to_string(),
            passed: false,
            detail: Some(detail.to_string()),
            checklist: checklist_item(name),
            skipped: false,
        }
    }

    /// A check the scorer did not run, with the reason. It counts toward
    /// neither the score nor the maximum.
    pub fn skip(name: &str, reason: &str) -> Self {
        Self {
            name: name.to_string(),
            passed: false,
            detail: Some(reason.to_string()),
            checklist: None,
            skipped: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PrincipleScore {
    pub name: String,
    pub score: u32,
    /// The points the checks that ran could earn: one per check, less the
    /// skipped ones.
    pub max: u32,
    /// How many of the checks the scorer skipped.
    pub skipped: u32,
    pub checks: Vec<CheckResult>,
}

impl PrincipleScore {
    /// Score a principle's checks. `checks` must hold one result for each of
    /// its `max` checks; a skipped one is taken out of the maximum.
    pub fn new(name: &str, checks: Vec<CheckResult>, max: u32) -> Self {
        let score = checks.iter().filter(|c| c.passed).count() as u32;
        let skipped = checks.iter().filter(|c| c.skipped).count() as u32;
        Self {
            name: name.to_string(),
            score,
            max: max - skipped,
            skipped,
            checks,
        }
    }
}

pub struct CheckContext {
    pub binary: String,
    pub subcommand: Vec<String>,
    pub help_text: String,
    pub schema_json: Option<serde_json::Value>,
}

/// A self-contained invocation for exercising the representative command: base
/// args plus optional stdin. Lets a tool whose command reads a path or stdin be
/// probed for its structured output, instead of the scorer guessing that the
/// command name works as a positional.
pub struct Probe {
    pub args: Vec<String>,
    pub stdin: Option<String>,
}

impl CheckContext {
    /// How to invoke the representative command for output/stream probes. Prefers
    /// the command's declared `example` (args + stdin); otherwise falls back to
    /// running the discovered subcommand name directly.
    pub fn probe(&self) -> Probe {
        self.schema_json
            .as_ref()
            .and_then(|schema| example_probe(schema, &self.subcommand))
            .unwrap_or_else(|| Probe {
                args: self.subcommand.clone(),
                stdin: None,
            })
    }

    /// Why the probes must not run the representative command, if they must
    /// not. The command, or the command line its example runs, would reach a
    /// command the schema declares changes state (see
    /// [`state_change_reached`]); or
    /// discovery found nothing to run because every candidate was such a
    /// command or not declared safe beside one. The scorer cannot know what a
    /// state-changing command does with its arguments, so it runs none.
    pub fn refusal(&self) -> Option<String> {
        let schema = self.schema_json.as_ref()?;
        if self.subcommand.is_empty() {
            return (!state_changing_paths(schema).is_empty()).then(|| {
                "skipped: no representative command is declared safe to run, and the scorer \
                 does not guess beside commands the schema declares state-changing"
                    .to_string()
            });
        }
        // The command itself, and what its example actually runs, which need
        // not name it.
        let path: Vec<&str> = self.subcommand.iter().map(String::as_str).collect();
        let probe = self.probe();
        let args: Vec<&str> = probe.args.iter().map(String::as_str).collect();
        state_change_reached(schema, &path)
            .or_else(|| state_change_reached(schema, &args))
            .map(|path| {
            format!(
                "skipped: the schema declares that `{path}` changes state, so the scorer does not run it"
            )
        })
    }

    /// Walks the format-flag invocations of `probe` in order: each flag after
    /// the probe's arguments, then before them, until `accept` takes one. A
    /// check probes exactly the sequence clispec v0.3.0 did, so it never runs
    /// an invocation v0.3.0 would not have run before. The walk stops at the
    /// first invocation that may reach a command the schema declares changes
    /// state (see [`state_change_reached`]), at the first one whose format
    /// flag the schema declares a file path (see [`declares_a_file_path`]),
    /// and at the first one `accept` returns no verdict for (an `Err` with
    /// the reason): going on would reach invocations v0.3.0 never made.
    pub fn walk_format_probes(
        &self,
        probe: &Probe,
        flags: &[&[&str]],
        mut accept: impl FnMut(&[&str]) -> Result<bool, String>,
    ) -> FormatWalk {
        if let Some(reason) = self.refusal() {
            return FormatWalk::Stopped(reason);
        }
        let base: Vec<&str> = probe.args.iter().map(String::as_str).collect();
        for flag in flags {
            let appended: Vec<&str> = base.iter().chain(flag.iter()).copied().collect();
            let prepended: Vec<&str> = flag.iter().chain(base.iter()).copied().collect();
            for args in [appended, prepended] {
                let reached = self
                    .schema_json
                    .as_ref()
                    .and_then(|schema| state_change_reached(schema, &args));
                if let Some(path) = reached {
                    return FormatWalk::Stopped(format!(
                        "skipped: `{}` may run `{path}`, which the schema declares changes state",
                        args.join(" ")
                    ));
                }
                if let Some(schema) = self.schema_json.as_ref()
                    && let Some(name) = flag.first()
                    && declares_a_file_path(schema, &args, name)
                {
                    return FormatWalk::Stopped(format!(
                        "skipped: `{}` may write a file, since the schema declares `{name}` a path",
                        args.join(" ")
                    ));
                }
                match accept(&args) {
                    Ok(true) => return FormatWalk::Accepted,
                    Ok(false) => {}
                    Err(reason) => return FormatWalk::Stopped(reason),
                }
            }
        }
        FormatWalk::Exhausted
    }
}

/// How a walk over format-flag invocations ended.
#[derive(Debug, PartialEq)]
pub enum FormatWalk {
    /// An invocation showed what the check looks for.
    Accepted,
    /// Every invocation ran and none showed it.
    Exhausted,
    /// The walk stopped, for this reason, before an invocation the scorer
    /// must not run or at one that showed nothing; what the rest would have
    /// shown is unknown.
    Stopped(String),
}

/// Why a probe shows nothing about the tool, if it does not: it was given
/// input and the timeout ended it, so it may have lost to the write time it
/// needed to answer.
pub fn no_verdict(result: &crate::runner::RunResult, args: &[&str]) -> Option<String> {
    result.timed_out_with_input.then(|| {
        format!(
            "skipped: `{}` was given input and ran past the probe timeout",
            args.join(" ")
        )
    })
}

/// The probe a command's declared `example` describes: its arguments as the
/// whole command line after the binary, the command path included (so global
/// options may precede the path), plus its stdin. `None` when the command
/// declares no example.
pub fn example_probe(schema: &serde_json::Value, subcommand: &[String]) -> Option<Probe> {
    let example = find_schema_command(schema, subcommand)?.get("example")?;
    let args = example
        .get("args")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let stdin = example
        .get("stdin")
        .and_then(|s| s.as_str())
        .map(String::from);
    Some(Probe { args, stdin })
}

/// The path of a command the schema declares changes state that an
/// invocation may run, if any: one whose words all appear in the invocation,
/// in order. A parser cannot dispatch to a command without reading each word
/// of its path, but any token may be one of them: the scorer cannot tell
/// which tokens options consume, so `cache --scope prod flush` may run
/// `cache flush` and `cache -o json` may run `cache json`. A token that only
/// names a command elsewhere is refused too; that costs a skipped check,
/// never a run of a state-changing command.
pub fn state_change_reached(schema: &serde_json::Value, invocation: &[&str]) -> Option<String> {
    state_changing_paths(schema)
        .into_iter()
        .find(|path| may_reach(invocation, path))
        .map(|path| path.join(" "))
}

/// Whether an invocation may run the command at `path`: its words all appear
/// among the invocation's tokens, in order.
fn may_reach(invocation: &[&str], path: &[String]) -> bool {
    let mut tokens = invocation.iter();
    path.iter().all(|word| tokens.any(|token| token == word))
}

/// The path of every schema entry that declares it changes state: array-form
/// entries, nested ones included and containers too, and map-form keys.
pub fn state_changing_paths(schema: &serde_json::Value) -> Vec<Vec<String>> {
    command_entries(schema)
        .into_iter()
        .filter(|(path, cmd)| declares_mutating(cmd) && !path.is_empty())
        .map(|(path, _)| path)
        .collect()
}

/// Every schema entry with its command path: array-form entries, nested ones
/// before the entry that holds them, and map-form keys.
fn command_entries(schema: &serde_json::Value) -> Vec<(Vec<String>, &serde_json::Value)> {
    fn walk<'a>(
        commands: &'a [serde_json::Value],
        prefix: &[String],
        out: &mut Vec<(Vec<String>, &'a serde_json::Value)>,
    ) {
        for cmd in commands {
            let Some(name) = cmd.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            let mut path = prefix.to_vec();
            path.extend(name.split_whitespace().map(String::from));
            if let Some(subs) = cmd.get("subcommands").and_then(|s| s.as_array()) {
                walk(subs, &path, out);
            }
            out.push((path, cmd));
        }
    }
    let mut out = Vec::new();
    match schema.get("commands") {
        Some(serde_json::Value::Array(commands)) => walk(commands, &[], &mut out),
        Some(serde_json::Value::Object(commands)) => out.extend(
            commands
                .iter()
                .map(|(path, cmd)| (path.split_whitespace().map(String::from).collect(), cmd)),
        ),
        _ => {}
    }
    out
}

/// Whether the schema declares `flag`, by name or short alias, a file path
/// (`type: "path"`) where an invocation may read it: in `global_args`, or in
/// the arguments of a command the invocation may run (see
/// [`state_change_reached`] for which those are). Such a flag takes a file
/// to write, not a format, so `-o json` would create a file named `json`.
pub fn declares_a_file_path(schema: &serde_json::Value, invocation: &[&str], flag: &str) -> bool {
    let is_path_flag = |arg: &serde_json::Value| {
        arg.get("type").and_then(|t| t.as_str()) == Some("path")
            && ["name", "short"]
                .iter()
                .any(|key| arg.get(key).and_then(|n| n.as_str()) == Some(flag))
    };
    let declares = |args: Option<&serde_json::Value>| {
        args.and_then(|a| a.as_array())
            .is_some_and(|args| args.iter().any(is_path_flag))
    };
    declares(schema.get("global_args"))
        || command_entries(schema)
            .into_iter()
            .any(|(path, cmd)| may_reach(invocation, &path) && declares(cmd.get("args")))
}

/// The schema entry the probes take the representative command's example
/// from: the command at that space-joined path in an array-form `commands`.
pub fn find_schema_command<'a>(
    schema: &'a serde_json::Value,
    subcommand: &[String],
) -> Option<&'a serde_json::Value> {
    let commands = schema.get("commands")?.as_array()?;
    find_command(commands, &subcommand.join(" "))
}

/// Whether a schema command declares that it changes state: a v0.3 `effects`
/// of `idempotent` or `non_idempotent`, or, without one, the v0.2
/// `mutating: true`.
pub fn declares_mutating(command: &serde_json::Value) -> bool {
    let effects = command.get("effects").and_then(|e| e.as_str());
    let legacy_mutating = command.get("mutating").and_then(|m| m.as_bool());
    matches!(effects, Some("idempotent" | "non_idempotent"))
        || (effects.is_none() && legacy_mutating == Some(true))
}

/// The rest of a space-joined command path below a parent named `name`:
/// `"cache list"` under `cache` is `"list"`, while `"cachelist"` is not under
/// `cache` at all.
fn path_below<'p>(path: &'p str, name: &str) -> Option<&'p str> {
    let rest = path.strip_prefix(name)?.strip_prefix(' ')?.trim_start();
    (!rest.is_empty()).then_some(rest)
}

/// Find a command by its space-joined path ("scan" or "apps list"), recursing
/// into nested `subcommands`.
fn find_command<'a>(
    commands: &'a [serde_json::Value],
    path: &str,
) -> Option<&'a serde_json::Value> {
    for cmd in commands {
        let Some(name) = cmd.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        if name == path {
            return Some(cmd);
        }
        if let Some(rest) = path_below(path, name)
            && let Some(subs) = cmd.get("subcommands").and_then(|s| s.as_array())
            && let Some(found) = find_command(subs, rest)
        {
            return Some(found);
        }
    }
    None
}

/// Run `binary subcommand... --help` and parse the help output.
/// Returns `None` if the subcommand is empty or the command fails.
pub fn subcommand_help_info(ctx: &CheckContext) -> Option<crate::help::HelpInfo> {
    if ctx.subcommand.is_empty() {
        return None;
    }
    let mut args: Vec<&str> = ctx.subcommand.iter().map(|s| s.as_str()).collect();
    args.push("--help");
    let result = crate::runner::run(&ctx.binary, &args, crate::runner::PROBE_TIMEOUT);
    if result.exit_code < 0 {
        return None;
    }
    Some(crate::help::parse_help(&result.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_context() -> CheckContext {
        CheckContext {
            binary: "echo".to_string(),
            subcommand: vec![],
            help_text: String::new(),
            schema_json: None,
        }
    }

    #[test]
    fn probe_uses_declared_example() {
        let ctx = CheckContext {
            binary: "x".to_string(),
            subcommand: vec!["scan".to_string()],
            help_text: String::new(),
            schema_json: Some(serde_json::json!({
                "commands": [{"name": "scan", "example": {"args": ["scan", "-"], "stdin": "hi"}}]
            })),
        };
        let probe = ctx.probe();
        assert_eq!(probe.args, vec!["scan".to_string(), "-".to_string()]);
        assert_eq!(probe.stdin.as_deref(), Some("hi"));
    }

    #[test]
    fn probe_falls_back_to_subcommand_without_example() {
        let ctx = CheckContext {
            binary: "x".to_string(),
            subcommand: vec!["report".to_string()],
            help_text: String::new(),
            schema_json: Some(serde_json::json!({"commands": [{"name": "report"}]})),
        };
        let probe = ctx.probe();
        assert_eq!(probe.args, vec!["report".to_string()]);
        assert!(probe.stdin.is_none());
    }

    fn ctx_for(subcommand: &str, schema: serde_json::Value) -> CheckContext {
        CheckContext {
            binary: "x".to_string(),
            subcommand: subcommand.split_whitespace().map(String::from).collect(),
            help_text: String::new(),
            schema_json: Some(schema),
        }
    }

    #[test]
    fn a_command_declared_state_changing_is_never_run() {
        let refused = |subcommand: &str, commands: serde_json::Value| {
            ctx_for(subcommand, serde_json::json!({"commands": commands}))
                .refusal()
                .is_some()
        };
        // Controls: commands that declare no state change run.
        assert!(!refused(
            "list",
            serde_json::json!([{"name": "list", "effects": "read_only"}])
        ));
        assert!(!refused(
            "list",
            serde_json::json!([{"name": "list", "mutating": false}])
        ));
        assert!(!refused("list", serde_json::json!([{"name": "list"}])));
        // A v0.3 effects declaration takes precedence over the v0.2 marker.
        assert!(!refused(
            "list",
            serde_json::json!([{"name": "list", "effects": "read_only", "mutating": true}])
        ));
        let no_schema = CheckContext {
            schema_json: None,
            ..ctx_for("deploy", serde_json::json!({}))
        };
        assert!(no_schema.refusal().is_none());
        // A dry run in the example does not make the command safe to run.
        assert!(refused(
            "deploy",
            serde_json::json!([{
                "name": "deploy", "effects": "non_idempotent",
                "args": [{"name": "--dry-run", "type": "boolean"}],
                "example": {"args": ["--dry-run", "staging"]}
            }])
        ));
        assert!(refused(
            "deploy",
            serde_json::json!([{"name": "deploy", "effects": "idempotent"}])
        ));
        assert!(refused(
            "apps delete",
            serde_json::json!([{"name": "apps", "subcommands": [
                {"name": "delete", "mutating": true}
            ]}])
        ));
        assert!(refused(
            "deploy",
            serde_json::json!({"deploy": {"effects": "non_idempotent"}})
        ));
        // A later entry at the same path that declares effects counts.
        assert!(refused(
            "deploy",
            serde_json::json!([
                {"name": "deploy", "effects": "read_only"},
                {"name": "deploy", "effects": "non_idempotent"}
            ])
        ));
        // Its format probes are refused too, even when its example's command
        // line does not name it.
        let ctx = ctx_for(
            "deploy",
            serde_json::json!({"commands": [{"name": "deploy", "effects": "idempotent",
                "example": {"args": ["--dry-run", "staging"]}}]}),
        );
        let (ran, walk) = walk_of(&ctx, JSON_FLAGS, None);
        assert!(ran.is_empty(), "{ran:?}");
        assert!(matches!(walk, FormatWalk::Stopped(_)), "{walk:?}");
    }

    const JSON_FLAGS: &[&[&str]] = &[
        &["--json"],
        &["-o", "json"],
        &["--output", "json"],
        &["--format", "json"],
    ];

    /// Walks the format probes of `ctx`'s command, accepting the invocation
    /// `accept_at` if given, and returns every invocation the walk tried.
    fn walk_of(
        ctx: &CheckContext,
        flags: &[&[&str]],
        accept_at: Option<&str>,
    ) -> (Vec<String>, FormatWalk) {
        let probe = ctx.probe();
        let mut ran = Vec::new();
        let walk = ctx.walk_format_probes(&probe, flags, |args| {
            ran.push(args.join(" "));
            Ok(accept_at == Some(args.join(" ").as_str()))
        });
        (ran, walk)
    }

    #[test]
    fn the_format_walk_follows_v030s_order() {
        let ctx = ctx_for(
            "list",
            serde_json::json!({"commands": [{"name": "list", "effects": "read_only"}]}),
        );
        // Each flag after the arguments, then before them, in order.
        let all = [
            "list --json",
            "--json list",
            "list -o json",
            "-o json list",
            "list --output json",
            "--output json list",
            "list --format json",
            "--format json list",
        ];
        assert_eq!(
            walk_of(&ctx, JSON_FLAGS, None),
            (all.map(String::from).to_vec(), FormatWalk::Exhausted)
        );
        // It stops at the first invocation that shows what the check wants.
        assert_eq!(
            walk_of(&ctx, JSON_FLAGS, Some("-o json list")),
            (
                all[..4].iter().map(|s| s.to_string()).collect(),
                FormatWalk::Accepted
            )
        );
        // Declared option types do not reorder or drop an invocation: a
        // boolean `--format` on `status`, whose example runs `report`, still
        // gets every invocation v0.3.0 made.
        let ctx = ctx_for(
            "status",
            serde_json::json!({"commands": [
                {"name": "status", "effects": "read_only",
                 "args": [{"name": "--format", "type": "boolean"}],
                 "example": {"args": ["--format", "text", "report"]}},
                {"name": "report", "effects": "read_only"}
            ]}),
        );
        let (ran, walk) = walk_of(&ctx, JSON_FLAGS, None);
        assert_eq!(walk, FormatWalk::Exhausted);
        assert_eq!(ran.len(), 8, "{ran:?}");
        assert_eq!(ran[6], "--format text report --format json");
    }

    #[test]
    fn the_format_walk_stops_at_the_first_probe_without_a_verdict() {
        let ctx = ctx_for(
            "list",
            serde_json::json!({"commands": [{"name": "list", "effects": "read_only"}]}),
        );
        let mut ran = Vec::new();
        let walk = ctx.walk_format_probes(&ctx.probe(), JSON_FLAGS, |args| {
            ran.push(args.join(" "));
            if args == ["--json", "list"] {
                Err("no verdict".into())
            } else {
                Ok(false)
            }
        });
        assert_eq!(ran, ["list --json", "--json list"]);
        assert_eq!(walk, FormatWalk::Stopped("no verdict".into()));
    }

    #[test]
    fn a_probe_given_input_that_timed_out_has_no_verdict() {
        let result = |timed_out_with_input| crate::runner::RunResult {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: -1,
            timed_out_with_input,
        };
        assert_eq!(
            no_verdict(&result(true), &["list", "--json"]).as_deref(),
            Some("skipped: `list --json` was given input and ran past the probe timeout")
        );
        assert_eq!(no_verdict(&result(false), &["list", "--json"]), None);
    }

    #[test]
    fn the_format_walk_stops_at_the_first_invocation_it_must_not_run() {
        // `report -o json` may run a state-changing `report json`. v0.3.0
        // would only have gone on to `--output json report` (a file
        // destination here) had `report -o json` failed, so the walk stops
        // and the check is unknown.
        let schema = |effects: &str| {
            serde_json::json!({"commands": [
                {"name": "report", "effects": "read_only",
                 "args": [{"name": "--output", "type": "path"},
                          {"name": "--format", "type": "string"}]},
                {"name": "report json", "effects": effects}
            ]})
        };
        let ctx = ctx_for("report", schema("idempotent"));
        let (ran, walk) = walk_of(&ctx, JSON_FLAGS, None);
        assert_eq!(ran, ["report --json", "--json report"]);
        let FormatWalk::Stopped(reason) = walk else {
            panic!("{walk:?}")
        };
        assert!(
            reason.contains("`report -o json`") && reason.contains("`report json`"),
            "{reason}"
        );
        // Control: beside a read-only `report json` the walk goes on, up to
        // the `--output` that `report` declares a file path.
        let ctx = ctx_for("report", schema("read_only"));
        let (ran, walk) = walk_of(&ctx, JSON_FLAGS, None);
        assert_eq!(ran.len(), 4, "{ran:?}");
        assert_eq!(
            walk,
            FormatWalk::Stopped(
                "skipped: `report --output json` may write a file, since the schema declares \
                 `--output` a path"
                    .into()
            )
        );
        // Before the path the flag reaches the same commands.
        let ctx = ctx_for(
            "list",
            serde_json::json!({"commands": [
                {"name": "list", "effects": "read_only"},
                {"name": "json", "effects": "non_idempotent"}
            ]}),
        );
        let (ran, walk) = walk_of(&ctx, JSON_FLAGS, None);
        assert_eq!(ran, ["list --json", "--json list"]);
        assert!(matches!(walk, FormatWalk::Stopped(_)), "{walk:?}");
    }

    #[test]
    fn the_format_walk_stops_at_a_flag_declared_a_file_path() {
        let ctx_with_arg = |scope: &str, arg: serde_json::Value| {
            let mut schema = serde_json::json!({"commands": [
                {"name": "show", "effects": "read_only",
                 "example": {"args": ["show", "item"]}},
                {"name": "export", "effects": "read_only"}
            ]});
            match scope {
                "global" => schema["global_args"] = serde_json::json!([arg]),
                "show" => schema["commands"][0]["args"] = serde_json::json!([arg]),
                _ => schema["commands"][1]["args"] = serde_json::json!([arg]),
            }
            ctx_for("show", schema)
        };
        let path = serde_json::json!({"name": "--output", "short": "-o", "type": "path"});
        // Declared globally or on the command, by name or short alias, the
        // walk stops at the flag's first invocation.
        for scope in ["global", "show"] {
            let (ran, walk) = walk_of(&ctx_with_arg(scope, path.clone()), JSON_FLAGS, None);
            assert_eq!(ran, ["show item --json", "--json show item"], "{scope}");
            let FormatWalk::Stopped(reason) = walk else {
                panic!("{scope}: {walk:?}")
            };
            assert!(reason.contains("`show item -o json`"), "{scope}: {reason}");
        }
        // Controls: a path on a command the invocation cannot reach, or a
        // `--output` declared a string, leaves every invocation.
        for ctx in [
            ctx_with_arg("export", path.clone()),
            ctx_with_arg(
                "global",
                serde_json::json!({"name": "--output", "short": "-o", "type": "string"}),
            ),
        ] {
            assert_eq!(walk_of(&ctx, JSON_FLAGS, None).0.len(), 8);
        }
    }

    /// Runs the output and stream checks against a tool that records every
    /// invocation, and returns them with the two principle scores.
    fn invocations_of(
        subcommand: &str,
        schema: serde_json::Value,
    ) -> (Vec<String>, PrincipleScore, PrincipleScore) {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::atomic::{AtomicUsize, Ordering};
        // Tests run in parallel: each run gets its own tool and call log.
        static RUNS: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "clispec-probe-{}-{}",
            std::process::id(),
            RUNS.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("calls");
        let _ = std::fs::remove_file(&log);
        let tool = dir.join("tool");
        std::fs::write(
            &tool,
            format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display()),
        )
        .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ctx = CheckContext {
            binary: tool.display().to_string(),
            ..ctx_for(subcommand, schema)
        };
        let output = output::check(&ctx);
        let streams = streams::check(&ctx);
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        (calls.lines().map(String::from).collect(), output, streams)
    }

    #[test]
    fn the_probes_never_run_a_command_declared_state_changing() {
        let (calls, output, streams) = invocations_of(
            "deploy",
            serde_json::json!({"commands": [{
                "name": "deploy", "effects": "non_idempotent",
                "args": [{"name": "--dry-run", "type": "boolean"}],
                // The example need not name the command it belongs to.
                "example": {"args": ["--dry-run", "staging"]}
            }]}),
        );
        // Only its help is read.
        let ran: Vec<&String> = calls
            .iter()
            .filter(|c| (c.contains("deploy") || c.contains("staging")) && *c != "deploy --help")
            .collect();
        assert!(ran.is_empty(), "ran the deploy: {ran:?}");
        // The checks that would run it are skipped, out of the maximum.
        let skipped = |p: &PrincipleScore| -> Vec<String> {
            p.checks
                .iter()
                .filter(|c| c.skipped)
                .map(|c| c.name.clone())
                .collect()
        };
        assert_eq!(
            skipped(&output),
            [
                "Valid JSON output",
                "Structured or declared piped output",
                "Explicit format wins"
            ]
        );
        assert_eq!((output.max, output.skipped), (2, 3));
        assert_eq!(
            skipped(&streams),
            ["Clean stdout when piped", "Messages on stderr only"]
        );
        assert_eq!((streams.score, streams.max, streams.skipped), (0, 0, 2));
        for check in output.checks.iter().chain(&streams.checks) {
            assert!(!(check.skipped && check.passed), "{}", check.name);
            if check.skipped {
                assert!(
                    check
                        .detail
                        .as_deref()
                        .is_some_and(|d| d.contains("`deploy`")),
                    "{}: {:?}",
                    check.name,
                    check.detail
                );
            }
        }
        // Control: the same harness sees the runs of a read-only command, and
        // skips nothing.
        let (calls, output, streams) = invocations_of(
            "list",
            serde_json::json!({"commands": [{
                "name": "list", "effects": "read_only", "example": {"args": ["list", "--all"]}
            }]}),
        );
        assert!(
            calls.iter().any(|c| c == "list --all"),
            "the harness saw no probe: {calls:?}"
        );
        assert_eq!((output.max, output.skipped), (5, 0));
        assert_eq!((streams.max, streams.skipped), (2, 0));
    }

    #[test]
    fn an_example_that_reaches_a_state_changing_command_is_never_run() {
        let schema = |example: serde_json::Value| {
            serde_json::json!({"commands": [
                {"name": "cache", "effects": "read_only", "example": {"args": example}},
                {"name": "cache purge", "effects": "idempotent"}
            ]})
        };
        for example in [
            serde_json::json!(["cache", "purge"]),
            serde_json::json!(["cache", "--verbose", "purge", "--all"]),
            // An option may consume the token before the command name.
            serde_json::json!(["cache", "--scope", "prod", "purge"]),
            // Global options may precede the path.
            serde_json::json!(["--scope", "prod", "cache", "purge"]),
        ] {
            let (calls, output, streams) = invocations_of("cache", schema(example.clone()));
            let ran: Vec<&String> = calls.iter().filter(|c| c.contains("purge")).collect();
            assert!(ran.is_empty(), "{example}: ran the purge: {ran:?}");
            assert_eq!((output.skipped, streams.skipped), (3, 2), "{example}");
            assert!(
                output.checks.iter().filter(|c| c.skipped).all(|c| c
                    .detail
                    .as_deref()
                    .is_some_and(|d| d.contains("`cache purge`"))),
                "{example}: {:?}",
                output.checks
            );
        }
        // Control: an example that names no state-changing command runs.
        let (calls, output, _) =
            invocations_of("cache", schema(serde_json::json!(["cache", "--all"])));
        assert!(calls.iter().any(|c| c == "cache --all"), "{calls:?}");
        assert_eq!(output.skipped, 0);

        // An example need not name its own command: a read-only `status`
        // whose example runs `cache --scope prod purge` is refused too.
        let (calls, output, streams) = invocations_of(
            "status",
            serde_json::json!({"commands": [
                {"name": "status", "effects": "read_only",
                 "example": {"args": ["cache", "--scope", "prod", "purge"]}},
                {"name": "cache purge", "effects": "idempotent"}
            ]}),
        );
        assert!(!calls.iter().any(|c| c.contains("purge")), "{calls:?}");
        assert_eq!((output.skipped, streams.skipped), (3, 2));
    }

    #[test]
    fn a_refused_format_probe_skips_the_checks_whatever_the_flag_types() {
        // A local boolean `--format` beside a state-changing `cache json`:
        // the refusal is recorded, so the checks are skipped, not failed.
        let (calls, output, streams) = invocations_of(
            "cache",
            serde_json::json!({"commands": [
                {"name": "cache", "effects": "read_only",
                 "args": [{"name": "--format", "type": "boolean"}],
                 "example": {"args": ["cache", "--format", "text"]}},
                {"name": "cache json", "effects": "idempotent"}
            ]}),
        );
        assert!(
            !calls.iter().any(|c| c.split(' ').any(|t| t == "json")),
            "{calls:?}"
        );
        let skipped = |p: &PrincipleScore, name: &str| {
            p.checks.iter().find(|c| c.name == name).unwrap().skipped
        };
        assert!(skipped(&output, "Valid JSON output"));
        assert!(skipped(&streams, "Clean stdout when piped"));
        assert!(skipped(&streams, "Messages on stderr only"));
    }

    #[test]
    fn a_check_whose_format_probes_were_left_out_is_skipped_not_failed() {
        let schema = |effects: &str| {
            serde_json::json!({"commands": [
                {"name": "list", "effects": "read_only"},
                {"name": "json", "effects": effects},
                {"name": "text", "effects": effects}
            ]})
        };
        let status = |p: &PrincipleScore, name: &str| {
            let check = p.checks.iter().find(|c| c.name == name).unwrap();
            (check.passed, check.skipped)
        };
        let (calls, output, streams) = invocations_of("list", schema("idempotent"));
        let reached: Vec<&String> = calls
            .iter()
            .filter(|c| c.split(' ').any(|t| t == "json" || t == "text"))
            .collect();
        assert!(reached.is_empty(), "passed a command name: {reached:?}");
        // The probes that did run (`list --json`) showed nothing, but a left
        // out one might have, so the checks are unknown, not failed.
        assert!(calls.iter().any(|c| c == "list --json"), "{calls:?}");
        assert_eq!(status(&output, "Valid JSON output"), (false, true));
        assert_eq!(status(&output, "Explicit format wins"), (false, true));
        assert_eq!(status(&streams, "Clean stdout when piped"), (false, true));
        assert_eq!(status(&streams, "Messages on stderr only"), (false, true));
        // Control: with nothing left out, the same silent tool fails them.
        let (calls, output, streams) = invocations_of("list", schema("read_only"));
        assert!(calls.iter().any(|c| c == "list -o json"), "{calls:?}");
        assert_eq!(status(&output, "Valid JSON output"), (false, false));
        assert_eq!(status(&output, "Explicit format wins"), (false, false));
        assert_eq!(status(&streams, "Clean stdout when piped"), (false, false));
        assert_eq!(status(&streams, "Messages on stderr only"), (false, false));
    }

    #[test]
    fn with_no_safe_command_discovered_the_probes_are_skipped() {
        let (calls, output, streams) = invocations_of(
            "",
            serde_json::json!({"commands": [
                {"name": "publish", "effects": "non_idempotent"},
                {"name": "schema", "effects": "read_only"}
            ]}),
        );
        assert!(!calls.iter().any(|c| c.contains("publish")), "{calls:?}");
        assert_eq!((output.max, output.skipped), (2, 3));
        assert_eq!((streams.max, streams.skipped), (0, 2));
        // Control: with no state-changing command declared, finding nothing
        // to run stays a failure of the tool's schema.
        let (_, output, streams) = invocations_of(
            "",
            serde_json::json!({"commands": [{"name": "schema", "effects": "read_only"}]}),
        );
        assert_eq!((output.max, output.skipped), (5, 0));
        assert_eq!((streams.max, streams.skipped), (2, 0));
    }

    #[test]
    fn find_command_recurses_into_subcommands() {
        let commands = serde_json::json!([
            {"name": "apps", "subcommands": [{"name": "list", "example": {"args": ["x"]}}]}
        ]);
        let found = find_command(commands.as_array().unwrap(), "apps list");
        assert!(found.is_some_and(|c| c.get("example").is_some()));
    }

    #[test]
    fn a_nested_command_belongs_only_to_its_own_parent() {
        let schema = serde_json::json!({"commands": [
            {"name": "cache", "subcommands": [
                {"name": "list", "mutating": true, "example": {"args": ["cache", "list", "--nested"]}}
            ]},
            {"name": "cachelist", "mutating": false, "example": {"args": ["cachelist", "--flat"]}}
        ]});
        assert!(ctx_for("cachelist", schema.clone()).refusal().is_none());
        assert_eq!(
            ctx_for("cachelist", schema.clone()).probe().args,
            ["cachelist", "--flat"]
        );
        // Control: the nested command itself is found, and refused.
        assert!(ctx_for("cache list", schema.clone()).refusal().is_some());
        assert_eq!(
            find_schema_command(&schema, &["cache".into(), "list".into()])
                .and_then(|c| c.get("example")),
            Some(&serde_json::json!({"args": ["cache", "list", "--nested"]}))
        );

        // A format value reaches only the commands below the probe's own
        // path, not below a parent whose name it merely starts with.
        let schema = serde_json::json!({"commands": [
            {"name": "cache", "subcommands": [
                {"name": "x", "subcommands": [{"name": "json", "mutating": true}]}
            ]},
            {"name": "cachex", "mutating": false}
        ]});
        let (ran, walk) = walk_of(&ctx_for("cachex", schema.clone()), JSON_FLAGS, None);
        assert_eq!((ran.len(), walk), (8, FormatWalk::Exhausted));
        // Control: below `cache x`, `-o json` may run `cache x json`.
        let (ran, walk) = walk_of(&ctx_for("cache x", schema), JSON_FLAGS, None);
        assert_eq!(ran, ["cache x --json", "--json cache x"]);
        assert!(matches!(walk, FormatWalk::Stopped(_)), "{walk:?}");
    }

    #[test]
    fn check_result_constructors() {
        let pass = CheckResult::pass("test");
        assert!(pass.passed);
        assert!(pass.detail.is_none());

        let fail = CheckResult::fail("test");
        assert!(!fail.passed);

        let fail_detail = CheckResult::fail_with("test", "reason");
        assert!(!fail_detail.passed);
        assert_eq!(fail_detail.detail.as_deref(), Some("reason"));
    }

    #[test]
    fn principle_score_counts_passes() {
        let checks = vec![
            CheckResult::pass("a"),
            CheckResult::fail("b"),
            CheckResult::pass("c"),
        ];
        let score = PrincipleScore::new("test", checks, 3);
        assert_eq!(score.score, 2);
        assert_eq!(score.max, 3);
        assert_eq!(score.skipped, 0);
    }

    #[test]
    fn a_skipped_check_neither_earns_nor_costs_points() {
        let skip = CheckResult::skip("Valid JSON output", "not run");
        assert!(skip.skipped && !skip.passed);
        assert_eq!(skip.detail.as_deref(), Some("not run"));
        // It cites no checklist item, which a failure of the check would.
        assert_eq!(skip.checklist, None);
        assert!(CheckResult::fail("Valid JSON output").checklist.is_some());
        let score = PrincipleScore::new(
            "test",
            vec![CheckResult::pass("a"), skip, CheckResult::fail("c")],
            3,
        );
        assert_eq!((score.score, score.max, score.skipped), (1, 2, 1));
    }

    #[test]
    fn checks_return_correct_max_scores() {
        let ctx = test_context();
        assert_eq!(output::check(&ctx).max, 5);
        assert_eq!(schema::check(&ctx).max, 10);
        assert_eq!(streams::check(&ctx).max, 2);
        assert_eq!(interactive::check(&ctx).max, 2);
        assert_eq!(idempotent::check(&ctx).max, 2);
        assert_eq!(bounded::check(&ctx).max, 3);
    }

    #[test]
    fn checks_produce_expected_number_of_results() {
        let ctx = test_context();
        assert_eq!(output::check(&ctx).checks.len(), 5);
        assert_eq!(schema::check(&ctx).checks.len(), 10);
        assert_eq!(streams::check(&ctx).checks.len(), 2);
        assert_eq!(interactive::check(&ctx).checks.len(), 2);
        assert_eq!(idempotent::check(&ctx).checks.len(), 2);
        assert_eq!(bounded::check(&ctx).checks.len(), 3);
    }

    fn all_check_results() -> Vec<CheckResult> {
        let ctx = test_context();
        [
            output::check(&ctx),
            schema::check(&ctx),
            streams::check(&ctx),
            interactive::check(&ctx),
            idempotent::check(&ctx),
            bounded::check(&ctx),
        ]
        .into_iter()
        .flat_map(|p| p.checks)
        .collect()
    }

    #[test]
    fn every_check_cites_a_checklist_item() {
        for check in all_check_results() {
            assert!(
                check.checklist.is_some(),
                "check '{}' cites no conformance checklist item; checks without \
                 a basis in the published spec must not be scored",
                check.name
            );
        }
    }

    #[test]
    fn every_checklist_item_is_verified_by_a_check() {
        let cited: std::collections::HashSet<&str> = all_check_results()
            .iter()
            .filter_map(|c| c.checklist)
            .collect();
        for (id, summary) in CHECKLIST_ITEMS {
            assert!(
                cited.contains(id),
                "checklist item '{id}' ({summary}) has no check verifying it"
            );
        }
    }

    #[test]
    fn checklist_mapping_targets_are_canonical() {
        let ids: std::collections::HashSet<&str> =
            CHECKLIST_ITEMS.iter().map(|(id, _)| *id).collect();
        for check in all_check_results() {
            if let Some(item) = check.checklist {
                assert!(
                    ids.contains(item),
                    "check '{}' cites unknown checklist item '{item}'",
                    check.name
                );
            }
        }
    }
}
