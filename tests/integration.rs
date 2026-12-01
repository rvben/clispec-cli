use std::process::Command;

fn clispec() -> Command {
    Command::new(env!("CARGO_BIN_EXE_clispec"))
}

#[test]
fn score_echo_runs() {
    let output = clispec().args(["score", "echo"]).output().unwrap();
    assert!(output.status.success());
}

#[test]
fn score_json_output() {
    let output = clispec()
        .args(["score", "echo", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(json.get("tool").is_some());
    assert!(json.get("score").is_some());
    assert!(json.get("grade").is_some());
    assert!(json.get("principles").is_some());
}

#[test]
fn schema_is_valid_json() {
    let output = clispec().args(["schema"]).output().unwrap();
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(json.get("name").is_some());
    assert!(json.get("commands").is_some());
}

#[test]
fn own_schema_validates_against_clispec_v0_3() {
    let output = clispec().args(["schema"]).output().unwrap();
    assert!(output.status.success());
    let instance: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();

    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schemas/v0.3.json")).unwrap();
    let validator = jsonschema::draft202012::new(&schema).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(&instance)
        .map(|e| format!("{}: {e}", e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "self-schema invalid: {errors:?}");
}

/// An example's `args` are the whole command line after the binary, so each
/// of clispec's own examples names its command and runs as declared.
#[test]
fn own_examples_run_as_whole_command_lines() {
    let output = clispec().args(["schema"]).output().unwrap();
    let schema: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut seen = 0;
    for command in schema["commands"].as_array().unwrap() {
        let Some(args) = command["example"]["args"].as_array() else {
            continue;
        };
        let args: Vec<&str> = args.iter().map(|a| a.as_str().unwrap()).collect();
        let name = command["name"].as_str().unwrap();
        assert_eq!(args.first(), Some(&name), "example of `{name}`: {args:?}");
        let run = clispec().args(&args).output().unwrap();
        assert!(run.status.success(), "`clispec {}` failed", args.join(" "));
        seen += 1;
    }
    assert!(seen > 0, "no example in the self-schema");
}

#[test]
fn completions_zsh() {
    let output = clispec().args(["completions", "zsh"]).output().unwrap();
    assert!(output.status.success());
    assert!(!output.stdout.is_empty());
}

#[test]
fn nonexistent_binary() {
    let output = clispec()
        .args(["score", "nonexistent_binary_xyz"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));

    // The error envelope is the last line of stderr, per the spec
    let stderr = String::from_utf8_lossy(&output.stderr);
    let last_line = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap();
    let json: serde_json::Value = serde_json::from_str(last_line).unwrap();
    assert_eq!(
        json.pointer("/error/kind").and_then(|k| k.as_str()),
        Some("not_found")
    );
}

/// A tool that emits human text by default when piped but DECLARES that default
/// in the schema `output` field (and offers JSON via `-o json`) is compliant per
/// the amended Principle 1. It must pass the structured-output and stream-
/// separation checks that a bare JSON-when-piped probe would have failed.
#[cfg(unix)]
#[test]
fn declared_text_default_tool_is_scored_as_structured() {
    use std::os::unix::fs::PermissionsExt;

    let script = r#"#!/bin/sh
if [ "$1" = "schema" ]; then
  cat <<'JSON'
{"clispec":"0.3","name":"faketxt","version":"0.1.0","output":{"tty":"text","piped":"text"},"global_args":[{"name":"--output","type":"string","enum":["auto","text","json"],"default":"auto"}],"commands":[{"name":"run","description":"Run the fake tool","effects":"read_only","cardinality":"single","stdout_schema":{},"example":{"args":[],"stdin":""}}],"errors":[{"kind":"usage","exit_code":2,"retryable":false}]}
JSON
  exit 0
fi
if [ "$1" = "--help" ]; then
  echo "Usage: faketxt [--output text|json]. Run 'faketxt schema' for the contract."
  exit 0
fi
for a in "$@"; do
  if [ "$a" = "json" ]; then echo '{"ok":true}'; exit 0; fi
done
echo "plain text line"
"#;
    let path = std::env::temp_dir().join(format!("clispec-faketxt-{}.sh", std::process::id()));
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();

    let output = clispec()
        .args(["score", path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);

    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let principles = json["principles"].as_array().unwrap();
    let principle = |name: &str| principles.iter().find(|p| p["name"] == name).unwrap();

    let structured = principle("Structured Output");
    let check3 = structured["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Structured or declared piped output")
        .expect("check present");
    assert_eq!(
        check3["passed"], true,
        "declared-text tool should pass: {check3}"
    );

    let streams = principle("Stderr/Stdout Separation");
    for check in streams["checks"].as_array().unwrap() {
        assert_eq!(check["passed"], true, "stream check should pass: {check}");
    }
}

/// Check 3 of a tool that prints text unless an argument is `json`, declaring
/// `output` (with the CI marker `CLISPEC_TEST_CI`), for a `run` command whose
/// example runs `example_args`, scored with the marker set or not.
#[cfg(unix)]
fn ci_check_3(tag: &str, output: &str, example_args: &str, in_ci: bool) -> serde_json::Value {
    use std::os::unix::fs::PermissionsExt;

    let script = format!(
        r#"#!/bin/sh
if [ "$1" = "schema" ]; then
  cat <<'JSON'
{{"clispec":"0.3","name":"fakeci","version":"0.1.0","output":{output},"global_args":[{{"name":"--output","type":"string","enum":["text","json"]}}],"commands":[{{"name":"run","description":"Run the fake tool","effects":"read_only","cardinality":"single","stdout_schema":{{}},"example":{{"args":{example_args}}}}}],"errors":[{{"kind":"usage","exit_code":2,"retryable":false}}]}}
JSON
  exit 0
fi
for a in "$@"; do
  if [ "$a" = "json" ]; then echo '{{"ok":true}}'; exit 0; fi
done
echo "plain text line"
"#
    );
    let path = std::env::temp_dir().join(format!("clispec-fakeci-{tag}-{}.sh", std::process::id()));
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = clispec();
    command
        .args(["score", path.to_str().unwrap(), "run", "--json"])
        .env_remove("CLISPEC_TEST_CI");
    if in_ci {
        command.env("CLISPEC_TEST_CI", "true");
    }
    let output = command.output().unwrap();
    let _ = std::fs::remove_file(&path);

    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    json["principles"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["checks"].as_array().unwrap())
        .find(|c| c["name"] == "Structured or declared piped output")
        .expect("check present")
        .clone()
}

/// The declared CI default never fails output the piped default accepts:
/// an example may select a format itself, in any spelling, and the scorer
/// judges it as clispec 0.3.0 did.
#[cfg(unix)]
#[test]
fn the_ci_default_never_fails_output_the_piped_default_accepts() {
    let output = r#"{"tty":"text","piped":"text","ci":"json","ci_env_vars":["CLISPEC_TEST_CI"]}"#;
    for (tag, example) in [("grouped", r#"["run","-qotext"]"#), ("bare", r#"["run"]"#)] {
        let check3 = ci_check_3(tag, output, example, true);
        assert_eq!(check3["passed"], true, "{tag}: {check3}");
    }
}

/// In CI, output the declared CI default accepts passes where the piped
/// default alone would fail it.
#[cfg(unix)]
#[test]
fn a_declared_ci_default_accepts_its_output_in_ci() {
    let output = r#"{"tty":"text","piped":"json","ci":"text","ci_env_vars":["CLISPEC_TEST_CI"]}"#;
    let check3 = ci_check_3("ci-on", output, r#"["run"]"#, true);
    assert_eq!(check3["passed"], true, "{check3}");
    // Control: without the marker the same text fails the piped default.
    let check3 = ci_check_3("ci-off", output, r#"["run"]"#, false);
    assert_eq!(check3["passed"], false, "{check3}");
}
