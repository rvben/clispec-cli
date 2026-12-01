use serde::Serialize;

use crate::checks::{self, CheckContext, PrincipleScore};
use crate::help;
use crate::runner;

#[derive(Debug, Serialize)]
pub struct Score {
    pub tool: String,
    pub path: String,
    pub score: u32,
    /// The points the checks that ran could earn; skipped checks are left out.
    pub max: u32,
    pub percentage: u32,
    /// How many checks the scorer skipped rather than ran.
    pub skipped: u32,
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
    // Try the schema first. The scorer never runs a command the schema
    // declares state-changing, so those are dropped before ranking, and the
    // best of the rest is chosen: a command with an example, a "noun list"
    // command, then any other.
    if let Some(schema) = schema_json
        && let Some(commands) = schema.get("commands")
    {
        let entries = flatten_commands(commands);
        declares_mutating = !checks::state_changing_paths(schema).is_empty();

        let mut fallback_explicit: Option<Vec<String>> = None;
        let mut fallback_list: Option<Vec<String>> = None;
        let mut fallback_example: Option<Vec<String>> = None;
        let mut fallback_unknown: Option<Vec<String>> = None;

        for (name, cmd) in &entries {
            // A candidate that would reach a state-changing command (through
            // its own path, any duplicate entry at that path, or the command
            // line its example runs) is one the probes would refuse to run.
            let path: Vec<String> = name.split_whitespace().map(str::to_string).collect();
            let example = checks::example_probe(schema, &path).map(|p| p.args);
            let reaches = |args: &[String]| {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                checks::state_change_reached(schema, &args).is_some()
            };
            if reaches(&path) || example.as_deref().is_some_and(reaches) {
                continue;
            }
            // Explicitly read-only commands are safe to probe. The deprecated
            // v0.2 mutating=false marker remains a fallback for older tools,
            // but a v0.3 effects declaration takes precedence. A command with
            // neither may be an alias of a declared mutating one, so it is a
            // candidate only when the schema declares none.
            let effects = cmd.get("effects").and_then(|e| e.as_str());
            let legacy_mutating = cmd.get("mutating").and_then(|m| m.as_bool());
            let declares_safe = matches!(
                (effects, legacy_mutating),
                (Some("read_only"), _) | (None, Some(false))
            );
            if !declares_safe && declares_mutating {
                continue;
            }
            let parts: Vec<String> = name.split_whitespace().map(str::to_string).collect();
            // Prefer simple "noun list" commands (2 parts)
            let is_list = parts.len() == 2
                && parts
                    .last()
                    .is_some_and(|last| last == "list" || last == "ls");
            if is_list && fallback_list.is_none() {
                fallback_list = Some(parts.clone());
            }
            // Don't let an introspection/help command stand in as the
            // representative: scoring `schema`/`completions` misjudges the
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

        if let Some(choice) = fallback_example
            .or(fallback_list)
            .or(fallback_explicit)
            .or(fallback_unknown)
        {
            return choice;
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
    let skipped: u32 = principles.iter().map(|p| p.skipped).sum();
    let percentage = (total_score * 100).checked_div(max).unwrap_or(0);

    Score {
        tool: binary.to_string(),
        path,
        score: total_score,
        max,
        percentage,
        skipped,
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
    fn discover_never_chooses_a_command_declared_state_changing() {
        // A dry run in the example does not make the command safe to run.
        let mut schema = serde_json::json!({
            "commands": [
                {"name": "schema", "effects": "read_only"},
                {
                    "name": "align",
                    "effects": "non_idempotent",
                    "args": [{"name": "--dry-run", "type": "boolean"}],
                    "example": {"args": ["--dry-run", "Cargo.toml"]}
                }
            ]
        });
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema.clone()));
        assert!(found.is_empty(), "selected a mutating command: {found:?}");
        // Control: a read-only command after it is chosen.
        schema["commands"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name": "check", "effects": "read_only"}));
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["check".to_string()]);
    }

    #[test]
    fn discover_skips_a_command_whose_example_reaches_a_state_changing_one() {
        let schema = |example: &str| {
            serde_json::json!({"commands": [
                {"name": "cache", "effects": "read_only", "example": {"args": ["cache", example]}},
                {"name": "cache purge", "effects": "idempotent"},
                {"name": "status", "effects": "read_only"}
            ]})
        };
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema("purge")));
        assert_eq!(found, vec!["status".to_string()]);
        // Control: with a harmless example the command with an example wins.
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema("--all")));
        assert_eq!(found, vec!["cache".to_string()]);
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
        // A declared read-only command takes its place.
        commands["drafts show"] = serde_json::json!({"effects": "read_only"});
        let schema = serde_json::json!({"commands": commands});
        let found = discover_subcommand("/nonexistent-binary", "", &Some(schema));
        assert_eq!(found, vec!["drafts".to_string(), "show".to_string()]);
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
    fn a_path_any_entry_declares_state_changing_is_never_chosen() {
        let discover = |commands: serde_json::Value| {
            let schema = serde_json::json!({"commands": commands});
            discover_subcommand("/nonexistent-binary", "", &Some(schema))
        };
        // A duplicate entry that declares a state change counts, in either
        // order.
        let found = discover(serde_json::json!([
            {"name": "publish", "effects": "read_only", "example": {"args": []}},
            {"name": "publish", "effects": "non_idempotent"}
        ]));
        assert!(found.is_empty(), "duplicate: {found:?}");
        let found = discover(serde_json::json!([
            {"name": "publish", "effects": "non_idempotent"},
            {"name": "publish", "effects": "read_only", "example": {"args": []}}
        ]));
        assert!(found.is_empty(), "duplicate: {found:?}");
        let found = discover(serde_json::json!({"publish": {"mutating": true}}));
        assert!(found.is_empty(), "map form: {found:?}");
        // The best safe command is chosen past them: an example first, then a
        // list command, then any read-only one; an undeclared one never is.
        let found = discover(serde_json::json!([
            {"name": "publish", "effects": "non_idempotent", "example": {"args": []}},
            {"name": "mystery", "example": {"args": []}},
            {"name": "status", "effects": "read_only"},
            {"name": "drafts list", "effects": "read_only"},
            {"name": "show", "effects": "read_only", "example": {"args": ["1"]}}
        ]));
        assert_eq!(found, vec!["show".to_string()]);
        let found = discover(serde_json::json!([
            {"name": "publish", "effects": "non_idempotent"},
            {"name": "status", "effects": "read_only"},
            {"name": "drafts list", "effects": "read_only"}
        ]));
        assert_eq!(found, vec!["drafts".to_string(), "list".to_string()]);
    }
}
