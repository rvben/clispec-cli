use serde::Serialize;

use crate::checks::{self, CheckContext, PrincipleScore};
use crate::help;
use crate::runner;

#[derive(Debug, Serialize)]
pub struct Score {
    pub tool: String,
    pub path: String,
    pub score: u32,
    pub max: u32,
    pub percentage: u32,
    pub grade: String,
    pub principles: Vec<PrincipleScore>,
}

impl Score {
    fn grade_for(percentage: u32) -> String {
        match percentage {
            90..=100 => "Excellent".to_string(),
            70..=89 => "Good".to_string(),
            50..=69 => "Fair".to_string(),
            _ => "Needs Work".to_string(),
        }
    }
}

/// Command nouns that are not representative of a tool's real behavior:
/// introspection, help, and auth/setup verbs. Discovery skips these when
/// choosing a command to score, in both the schema- and help-based paths.
const NOT_NOUNS: &[&str] = &[
    "help",
    "version",
    "schema",
    "completion",
    "completions",
    "init",
    "login",
    "logout",
];

fn discover_subcommand(
    binary: &str,
    help_text: &str,
    schema_json: &Option<serde_json::Value>,
) -> Vec<String> {
    // Whether the schema declares any command mutating, which closes the
    // help-based fallback below.
    let mut declares_mutating = false;
    // Try schema first — prefer a non-mutating "list" command, fall back to any non-mutating
    if let Some(schema) = schema_json
        && let Some(commands) = schema.get("commands")
    {
        let entries = flatten_commands(commands);

        // Explicitly read-only commands are safe to probe. The deprecated
        // v0.2 mutating=false marker remains a fallback for older tools, but
        // a v0.3 effects declaration takes precedence. Each candidate carries
        // whether probing it is safe; the order of preference never depends
        // on that, so a choice is either the one it always was or none.
        let mut fallback_explicit: Option<Vec<String>> = None;
        let mut fallback_list: Option<(Vec<String>, bool)> = None;
        let mut fallback_example: Option<Vec<String>> = None;
        let mut fallback_safe_mutating_example: Option<(Vec<String>, bool)> = None;
        let mut fallback_unknown: Option<Vec<String>> = None;

        for (name, cmd) in &entries {
            let effects = cmd.get("effects").and_then(|e| e.as_str());
            let legacy_mutating = cmd.get("mutating").and_then(|m| m.as_bool());
            let parts: Vec<String> = name.split_whitespace().map(str::to_string).collect();
            if checks::declares_mutating(cmd) {
                declares_mutating = true;
                let Some(args) = cmd
                    .get("example")
                    .and_then(|e| e.get("args"))
                    .and_then(|a| a.as_array())
                else {
                    continue;
                };
                let names_dry_run = args
                    .iter()
                    .filter_map(|v| v.as_str())
                    .any(|arg| matches!(arg, "--dry-run" | "--check" | "--no-write"));
                if names_dry_run && fallback_safe_mutating_example.is_none() {
                    // Safe only when the dry run is an option, and the probes
                    // will find this very entry and run its example: else the
                    // command runs without the arguments that make it safe.
                    let probed = checks::find_schema_command(schema, &parts)
                        .is_some_and(|found| std::ptr::eq(found, *cmd));
                    let safe = probed && establishes_dry_run(args);
                    fallback_safe_mutating_example = Some((parts, safe));
                }
                continue;
            }
            // Prefer simple "noun list" commands (2 parts)
            let is_list = parts.len() == 2
                && parts
                    .last()
                    .is_some_and(|last| last == "list" || last == "ls");
            let declares_safe = matches!(
                (effects, legacy_mutating),
                (Some("read_only"), _) | (None, Some(false))
            );
            if is_list && fallback_list.is_none() {
                fallback_list = Some((parts.clone(), declares_safe));
            }
            // Don't let an introspection/help command stand in as the
            // representative — scoring `schema`/`completions` misjudges the
            // tool. Same exclusion the help-based path below applies.
            let is_meta = parts
                .first()
                .is_some_and(|noun| NOT_NOUNS.contains(&noun.as_str()));
            if is_meta {
                continue;
            }
            if declares_safe {
                if cmd.get("example").is_some() && fallback_example.is_none() {
                    fallback_example = Some(parts.clone());
                }
                if fallback_explicit.is_none() {
                    fallback_explicit = Some(parts);
                }
            } else if fallback_unknown.is_none() {
                fallback_unknown = Some(parts);
            }
        }

        // A command without an effects declaration may be an alias of a
        // declared mutating one, so it is safe only when there is none.
        let undeclared_is_safe = !declares_mutating;
        let choice = fallback_example
            .map(|fb| (fb, true))
            .or(fallback_list.map(|(fb, declared)| (fb, declared || undeclared_is_safe)))
            .or(fallback_explicit.map(|fb| (fb, true)))
            .or(fallback_safe_mutating_example)
            .or(fallback_unknown.map(|fb| (fb, undeclared_is_safe)));
        if let Some((fb, safe)) = choice {
            return if safe { fb } else { vec![] };
        }
    }

    // A schema that declares mutating commands and offers nothing safe to run
    // ends discovery: help text cannot show which of its other names are
    // aliases of a mutating command, so guessing from it could run one.
    if declares_mutating {
        return vec![];
    }

    // Try top-level help for a direct list/status command
    let help_info = help::parse_help(help_text);
    let listed = &help_info.listed_subcommands;
    for verb in ["list", "ls", "status", "info", "get", "show"] {
        if listed.iter().any(|s| s == verb) {
            return vec![verb.to_string()];
        }
    }
    if listed.is_empty()
        && let Some(sub) = help_info.first_list_subcommand()
    {
        return vec![sub.to_string()];
    }

    // Try nested subcommands — probe each noun from the Commands section
    // for a "noun list" style command
    for noun in listed.iter().filter(|n| !NOT_NOUNS.contains(&n.as_str())) {
        for verb in &["list", "ls", "status"] {
            let result = runner::run(binary, &[noun, verb, "--help"], runner::PROBE_TIMEOUT);
            if result.exit_code == 0 {
                return vec![noun.to_string(), verb.to_string()];
            }
        }
    }

    vec![]
}

/// Whether a mutating command's example arguments select a dry run. Only options
/// count: after `--` every token is a positional (`remove -- --check` removes a
/// file named `--check`), so the scan stops there.
pub(crate) fn establishes_dry_run(args: &[serde_json::Value]) -> bool {
    // The same string filtering the example probe applies to these args.
    args.iter()
        .filter_map(|v| v.as_str())
        .take_while(|arg| *arg != "--")
        .any(|arg| matches!(arg, "--dry-run" | "--check" | "--no-write"))
}

/// Flatten a schema `commands` value into (path, command) pairs for every
/// LEAF command, recursing through nested `subcommands` arrays and building
/// space-joined paths ("apps list"). Container commands are excluded:
/// probing one only prints its help text. Object-form schemas (path-keyed
/// maps) are already flat and pass through as-is.
fn flatten_commands(commands: &serde_json::Value) -> Vec<(String, &serde_json::Value)> {
    fn walk<'a>(
        prefix: &str,
        cmd: &'a serde_json::Value,
        out: &mut Vec<(String, &'a serde_json::Value)>,
    ) {
        let Some(name) = cmd.get("name").and_then(|n| n.as_str()) else {
            return;
        };
        let path = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix} {name}")
        };
        if let Some(subs) = cmd.get("subcommands").and_then(|s| s.as_array())
            && !subs.is_empty()
        {
            for sub in subs {
                walk(&path, sub, out);
            }
            return;
        }
        out.push((path, cmd));
    }

    let mut out = Vec::new();
    match commands {
        serde_json::Value::Array(arr) => {
            for cmd in arr {
                walk("", cmd, &mut out);
            }
        }
        serde_json::Value::Object(obj) => {
            out.extend(obj.iter().map(|(k, v)| (k.clone(), v)));
        }
        _ => {}
    }
    out
}

pub fn score(binary: &str, subcommand: &[String]) -> Score {
    let path = which::which(binary)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| binary.to_string());

    let help_result = runner::run(binary, &["--help"], runner::PROBE_TIMEOUT);
    let help_text = if help_result.exit_code == 0 {
        help_result.stdout.clone()
    } else {
        help_result.stderr.clone()
    };

    let schema_result = runner::run(binary, &["schema"], runner::PROBE_TIMEOUT);
    let schema_json: Option<serde_json::Value> = serde_json::from_str(&schema_result.stdout).ok();

    let subcommand = if subcommand.is_empty() {
        discover_subcommand(binary, &help_text, &schema_json)
    } else {
        subcommand.to_vec()
    };

    let ctx = CheckContext {
        binary: binary.to_string(),
        subcommand,
        help_text,
        schema_json,
    };

    let principles = vec![
        checks::output::check(&ctx),
        checks::schema::check(&ctx),
        checks::streams::check(&ctx),
        checks::interactive::check(&ctx),
        checks::idempotent::check(&ctx),
        checks::bounded::check(&ctx),
    ];

    let total_score: u32 = principles.iter().map(|p| p.score).sum();
    let max: u32 = principles.iter().map(|p| p.max).sum();
    let percentage = (total_score * 100).checked_div(max).unwrap_or(0);

    Score {
        tool: binary.to_string(),
        path,
        score: total_score,
        max,
        percentage,
        grade: Score::grade_for(percentage),
        principles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_commands_recurses_into_nested_subcommands() {
        let commands = serde_json::json!([
            {"name": "apps", "mutating": false, "subcommands": [
                {"name": "list", "mutating": false},
                {"name": "delete", "mutating": true}
            ]},
            {"name": "deploy", "mutating": true}
        ]);
        let paths: Vec<String> = flatten_commands(&commands)
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        assert_eq!(paths, vec!["apps list", "apps delete", "deploy"]);
    }

    #[test]
    fn flatten_commands_excludes_containers() {
        let commands = serde_json::json!([
            {"name": "apps", "subcommands": [{"name": "list"}]}
        ]);
        let entries = flatten_commands(&commands);
        assert!(
            entries.iter().all(|(p, _)| p != "apps"),
            "container command must not be a probe candidate: {entries:?}"
        );
    }

    #[test]
    fn flatten_commands_passes_object_form_through() {
        let commands = serde_json::json!({
            "apps list": {"mutating": false},
            "deploy": {"mutating": true}
        });
        let mut paths: Vec<String> = flatten_commands(&commands)
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        paths.sort();
        assert_eq!(paths, vec!["apps list", "deploy"]);
    }

    #[test]
    fn discover_prefers_flat_read_only_list_command() {
        let schema = serde_json::json!({
            "name": "mytool",
            "version": "1.0.0",
            "commands": [
                {"name": "deploy", "effects": "idempotent"},
                {"name": "apps delete", "effects": "idempotent"},
                {"name": "apps list", "effects": "read_only"}
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["apps".to_string(), "list".to_string()]);
    }

    #[test]
    fn discover_prefers_safe_example_over_unqualified_list_command() {
        let schema = serde_json::json!({
            "commands": [
                {"name": "files ls", "effects": "read_only"},
                {
                    "name": "config",
                    "effects": "read_only",
                    "example": {"args": []}
                }
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["config".to_string()]);
    }

    #[test]
    fn discover_skips_meta_commands_as_representative() {
        // A tool whose only non-mutating leaves are introspection commands must
        // not be represented by one of them — scoring `schema`/`completions`
        // misjudges the tool. The schema-based discovery must exclude meta
        // commands just like the help-based path does (NOT_NOUNS).
        let schema = serde_json::json!({
            "name": "mytool",
            "version": "1.0.0",
            "commands": [
                {"name": "schema", "effects": "read_only"},
                {"name": "completions", "effects": "read_only"},
                {"name": "run", "effects": "idempotent"}
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert!(
            found != vec!["schema".to_string()] && found != vec!["completions".to_string()],
            "must not pick a meta command as representative, got {found:?}"
        );
    }

    #[test]
    fn discover_prefers_explicitly_read_only_over_unknown_effects() {
        let schema = serde_json::json!({
            "name": "mytool",
            "version": "1.0.0",
            "commands": [
                {"name": "mystery"},
                {"name": "status", "effects": "read_only"}
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["status".to_string()]);
    }

    #[test]
    fn discover_accepts_declared_dry_run_example_for_mutating_tool() {
        let schema = serde_json::json!({
            "commands": [
                {"name": "schema", "effects": "read_only"},
                {
                    "name": "align",
                    "effects": "non_idempotent",
                    "example": {"args": ["--dry-run", "Cargo.toml"]}
                }
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["align".to_string()]);
    }

    #[test]
    fn discover_never_takes_a_positional_after_double_dash_for_a_dry_run() {
        // `remove -- --check` deletes a file named `--check`; it is no dry run.
        let schema = serde_json::json!({
            "commands": [
                {"name": "schema", "effects": "read_only"},
                {"name": "remove", "effects": "idempotent", "example": {"args": ["--", "--check"]}}
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert!(found.is_empty(), "selected a mutating example: {found:?}");
        let flags = |args: serde_json::Value| establishes_dry_run(args.as_array().unwrap());
        assert!(flags(serde_json::json!(["--dry-run", "--", "x"])));
        assert!(!flags(serde_json::json!(["x", "--", "--dry-run"])));
        // A non-string item is skipped, as the probe skips it.
        assert!(flags(serde_json::json!(["x", null, "--dry-run"])));
    }

    #[test]
    fn help_discovery_never_revives_a_command_the_schema_declares_mutating() {
        // `get` is the only help candidate, and the schema says it writes.
        let help = "Usage: tool <COMMAND>\n\nCommands:\n  get     Fetch and store a record\n  remove  Delete a record\n";
        let schema = serde_json::json!({
            "commands": [
                {"name": "remove", "effects": "idempotent", "example": {"args": ["--", "--check"]}},
                {"name": "get", "effects": "non_idempotent"}
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", help, &Some(schema));
        assert!(found.is_empty(), "selected a mutating command: {found:?}");
        // `show` is an undeclared alias of `publish`; help cannot tell.
        let help = "Usage: tool <COMMAND>\n\nCommands:\n  list  Rebuild the list\n  show  Publish the page\n";
        let schema = serde_json::json!({
            "commands": [
                {"name": "list", "effects": "idempotent"},
                {"name": "publish", "effects": "non_idempotent"}
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", help, &Some(schema));
        assert!(found.is_empty(), "selected an unlisted alias: {found:?}");
        // The same alias declared without effects is no safer.
        let schema = serde_json::json!({
            "commands": [
                {"name": "publish", "effects": "non_idempotent"},
                {"name": "show"}
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", help, &Some(schema));
        assert!(found.is_empty(), "selected an undeclared alias: {found:?}");
        let schema = serde_json::json!({"commands": [{"name": "show"}]});
        let found = discover_subcommand("/nonexistent-binary", help, &Some(schema));
        assert_eq!(found, vec!["show".to_string()]);
        // Control: the help path does offer `list` when nothing rules it out.
        let found = discover_subcommand("/nonexistent-binary", help, &None);
        assert_eq!(found, vec!["list".to_string()]);
    }

    #[test]
    fn an_undeclared_list_command_is_skipped_beside_a_mutating_one() {
        // `drafts list` may be an alias of `drafts publish`.
        let mut commands = serde_json::json!({
            "drafts publish": {"effects": "non_idempotent"},
            "drafts list": {"example": {"args": ["draft"]}}
        });
        let schema = serde_json::json!({"commands": commands});
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert!(found.is_empty(), "selected an undeclared alias: {found:?}");
        // Nothing takes its place: the scorer runs no command it did not before.
        commands["drafts show"] = serde_json::json!({"effects": "read_only"});
        let schema = serde_json::json!({"commands": commands});
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert!(found.is_empty(), "selected a new command: {found:?}");
        // Control: with no mutating command declared, the first list command
        // stands, declared or not.
        let schema = serde_json::json!({"commands": [
            {"name": "alpha list"},
            {"name": "beta list", "mutating": false}
        ]});
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["alpha".to_string(), "list".to_string()]);
    }

    #[test]
    fn a_declared_list_command_still_comes_first() {
        let schema = serde_json::json!({"commands": [
            {"name": "drafts publish", "effects": "non_idempotent"},
            {"name": "drafts show", "effects": "read_only"},
            {"name": "drafts list", "effects": "read_only"}
        ]});
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["drafts".to_string(), "list".to_string()]);
    }

    #[test]
    fn a_dry_run_example_is_chosen_only_when_the_probes_run_it() {
        let discover = |commands: serde_json::Value| {
            let schema = serde_json::json!({"commands": commands});
            discover_subcommand("/nonexistent-binary", "", &Some(schema))
        };
        let dry_run = serde_json::json!({"args": ["--dry-run"]});
        // Control: an array entry the probes find runs with its dry run.
        let found = discover(serde_json::json!([
            {"name": "publish", "mutating": true, "example": dry_run}
        ]));
        assert_eq!(found, vec!["publish".to_string()]);
        // The probes read no example from a map-form schema, nor from an entry
        // whose name they cannot rebuild, nor from a later duplicate.
        let found =
            discover(serde_json::json!({"publish": {"mutating": true, "example": dry_run}}));
        assert!(found.is_empty(), "map form: {found:?}");
        let found = discover(serde_json::json!([
            {"name": "drafts  publish", "mutating": true, "example": dry_run}
        ]));
        assert!(found.is_empty(), "spaced name: {found:?}");
        let found = discover(serde_json::json!([
            {"name": "publish", "effects": "non_idempotent"},
            {"name": "publish", "effects": "non_idempotent", "example": dry_run}
        ]));
        assert!(found.is_empty(), "duplicate: {found:?}");
        // A rejected first choice is not replaced by a later mutating one.
        let found = discover(serde_json::json!([
            {"name": "archive", "effects": "idempotent", "example": {"args": ["--", "--dry-run"]}},
            {"name": "publish", "effects": "non_idempotent", "example": dry_run}
        ]));
        assert!(found.is_empty(), "later example: {found:?}");
    }
}
