use crate::runner;

use super::{CheckContext, CheckResult, PrincipleScore};

/// The canonical clispec v0.3 candidate schema, vendored from
/// clispec.dev/schema/v0.3.json.
const CLISPEC_SCHEMA_V0_3: &str = include_str!("../../schemas/v0.3.json");

pub fn check(ctx: &CheckContext) -> PrincipleScore {
    let mut checks = Vec::new();

    // Run schema command
    let result = runner::run(&ctx.binary, &["schema"], runner::PROBE_TIMEOUT);
    let schema: Option<serde_json::Value> = serde_json::from_str(&result.stdout).ok();

    // Check 1: schema command exists and exits 0
    checks.push(if result.exit_code == 0 && schema.is_some() {
        CheckResult::pass("schema command exists")
    } else {
        CheckResult::fail("schema command exists")
    });

    // Check 2: Valid JSON output
    checks.push(if schema.is_some() {
        CheckResult::pass("Valid JSON schema")
    } else {
        CheckResult::fail("Valid JSON schema")
    });

    if let Some(ref s) = schema {
        // Check 3: Validates against the clispec v0.3 JSON Schema
        checks.push(match validate_against_clispec_v0_3(s) {
            Ok(()) => CheckResult::pass("Validates against clispec v0.3"),
            Err(detail) => CheckResult::fail_with("Validates against clispec v0.3", &detail),
        });

        // Check 4: Has errors with kind
        let has_errors = s
            .get("errors")
            .and_then(|e| e.as_array())
            .map(|arr| arr.iter().any(|e| e.get("kind").is_some()))
            .unwrap_or(false);
        checks.push(if has_errors {
            CheckResult::pass("Error kinds documented")
        } else {
            CheckResult::fail("Error kinds documented")
        });

        // Check 5: Every structured data command describes stdout. v0.3
        // permits either the compact output_fields form or stdout_schema.
        let has_output_fields =
            s.get("commands")
                .and_then(|c| c.as_array())
                .is_some_and(|commands| {
                    commands.iter().all(|command| {
                        command.get("output_kind").and_then(|v| v.as_str()) != Some("data")
                            && command.get("output_kind").is_some()
                            || command.get("output_fields").is_some()
                            || command.get("stdout_schema").is_some()
                    })
                });
        checks.push(if has_output_fields {
            CheckResult::pass("Output fields declared")
        } else {
            CheckResult::fail("Output fields declared")
        });

        // Check 6: Global args declared at the top level. An empty array
        // is a valid declaration: it states the tool has no global flags.
        let has_global_args = s.get("global_args").is_some_and(|g| g.is_array());
        checks.push(if has_global_args {
            CheckResult::pass("Global args declared")
        } else {
            CheckResult::fail("Global args declared")
        });

        // Check 7: every error kind carries exactly one exit-code contract:
        // a fixed exit_code from 1 to 255, or exit_code_passthrough: true for
        // a kind that relays another process's code.
        checks.push(match exit_code_coverage(s) {
            ExitCodeCoverage::Full => CheckResult::pass("Exit codes on error kinds"),
            ExitCodeCoverage::NoErrors => {
                CheckResult::fail_with("Exit codes on error kinds", "no error kinds declared")
            }
            ExitCodeCoverage::Invalid { kinds, total } => CheckResult::fail_with(
                "Exit codes on error kinds",
                &format!(
                    "{} of {total} error kinds lack exactly one of exit_code (1 to 255) or exit_code_passthrough: true: {}",
                    kinds.len(),
                    kinds.join(", ")
                ),
            ),
        });

        // Check 8: Every command carries the required v0.3 effects declaration.
        checks.push(match effects_coverage(s) {
            EffectsCoverage::Full => CheckResult::pass("Effects on all commands"),
            EffectsCoverage::NoCommands => {
                CheckResult::fail_with("Effects on all commands", "no commands declared")
            }
            EffectsCoverage::Partial { missing, total } => CheckResult::fail_with(
                "Effects on all commands",
                &format!("{missing} of {total} commands missing effects"),
            ),
        });
    } else {
        checks.push(CheckResult::fail("Validates against clispec v0.3"));
        checks.push(CheckResult::fail("Error kinds documented"));
        checks.push(CheckResult::fail("Output fields declared"));
        checks.push(CheckResult::fail("Global args declared"));
        checks.push(CheckResult::fail("Exit codes on error kinds"));
        checks.push(CheckResult::fail("Effects on all commands"));
    }

    // Check 9: schema is discoverable from root --help
    checks.push(if ctx.help_text.to_lowercase().contains("schema") {
        CheckResult::pass("schema mentioned in --help")
    } else {
        CheckResult::fail("schema mentioned in --help")
    });

    // Check 10: schema works without configuration (HOME pointed at an
    // empty directory; auth tokens inherited from the real env are an
    // accepted blind spot of this probe)
    checks.push(if schema_works_without_config(&ctx.binary) {
        CheckResult::pass("schema works without config")
    } else {
        CheckResult::fail("schema works without config")
    });

    PrincipleScore::new("Schema Introspection", checks, 10)
}

/// Validate an instance against the bundled clispec v0.3 JSON Schema.
/// Returns Ok on success, or Err with the first validation error message.
fn validate_against_clispec_v0_3(instance: &serde_json::Value) -> Result<(), String> {
    let schema: serde_json::Value = serde_json::from_str(CLISPEC_SCHEMA_V0_3)
        .expect("bundled clispec schema must be valid JSON");
    let validator = jsonschema::draft202012::new(&schema)
        .map_err(|e| format!("bundled schema is not a valid Draft 2020-12 schema: {e}"))?;
    match validator.iter_errors(instance).next() {
        None => Ok(()),
        Some(err) => Err(format!("{}: {}", err.instance_path(), err)),
    }
}

#[derive(Debug, PartialEq)]
enum ExitCodeCoverage {
    Full,
    NoErrors,
    /// The kinds without exactly one valid contract, out of `total`.
    Invalid {
        kinds: Vec<String>,
        total: usize,
    },
}

fn exit_code_coverage(schema: &serde_json::Value) -> ExitCodeCoverage {
    let Some(errors) = schema.get("errors").and_then(|e| e.as_array()) else {
        return ExitCodeCoverage::NoErrors;
    };
    if errors.is_empty() {
        return ExitCodeCoverage::NoErrors;
    }
    let kinds: Vec<String> = errors
        .iter()
        .enumerate()
        .filter(|(_, e)| !has_one_exit_contract(e))
        .map(|(i, e)| {
            e.get("kind")
                .and_then(|k| k.as_str())
                .map_or_else(|| format!("errors[{i}]"), str::to_string)
        })
        .collect();
    if kinds.is_empty() {
        ExitCodeCoverage::Full
    } else {
        ExitCodeCoverage::Invalid {
            kinds,
            total: errors.len(),
        }
    }
}

/// Whether an error kind declares exactly one of a fixed exit code in 1..=255
/// and `exit_code_passthrough: true`. An `exit_code` key of any value counts
/// as a declaration, so an out-of-range code next to passthrough is two. A
/// code is read as JSON Schema reads an integer, so `3.0` is the code 3.
fn has_one_exit_contract(error: &serde_json::Value) -> bool {
    let code = error.get("exit_code");
    let fixed = code
        .and_then(|c| c.as_f64())
        .is_some_and(|c| c.fract() == 0.0 && (1.0..=255.0).contains(&c));
    let passthrough = error.get("exit_code_passthrough").and_then(|v| v.as_bool()) == Some(true);
    match (code.is_some(), passthrough) {
        (true, false) => fixed,
        (false, true) => true,
        _ => false,
    }
}

enum EffectsCoverage {
    Full,
    NoCommands,
    Partial { missing: u32, total: u32 },
}

fn effects_coverage(schema: &serde_json::Value) -> EffectsCoverage {
    fn walk(cmd: &serde_json::Value, total: &mut u32, missing: &mut u32) {
        *total += 1;
        if !cmd
            .get("effects")
            .and_then(|e| e.as_str())
            .is_some_and(|e| matches!(e, "read_only" | "idempotent" | "non_idempotent"))
        {
            *missing += 1;
        }
    }

    let mut total = 0;
    let mut missing = 0;
    match schema.get("commands") {
        Some(serde_json::Value::Array(arr)) => {
            for cmd in arr {
                walk(cmd, &mut total, &mut missing);
            }
        }
        Some(serde_json::Value::Object(obj)) => {
            for cmd in obj.values() {
                walk(cmd, &mut total, &mut missing);
            }
        }
        _ => {}
    }

    if total == 0 {
        EffectsCoverage::NoCommands
    } else if missing == 0 {
        EffectsCoverage::Full
    } else {
        EffectsCoverage::Partial { missing, total }
    }
}

/// Run `binary schema` with HOME and XDG_CONFIG_HOME pointed at an empty
/// directory. The spec requires schema to work before any setup has happened.
fn schema_works_without_config(binary: &str) -> bool {
    let tmp = std::env::temp_dir().join(format!("clispec-noconfig-{}", std::process::id()));
    if std::fs::create_dir_all(&tmp).is_err() {
        return false;
    }
    let tmp = tmp.to_string_lossy();
    let result = runner::run_with_env(
        binary,
        &["schema"],
        runner::PROBE_TIMEOUT,
        &[("HOME", &tmp), ("XDG_CONFIG_HOME", &tmp)],
    );
    result.exit_code == 0 && serde_json::from_str::<serde_json::Value>(&result.stdout).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_valid() -> serde_json::Value {
        serde_json::json!({
            "clispec": "0.3",
            "name": "mytool",
            "version": "1.0.0",
            "commands": [{
                "name": "list",
                "description": "List services",
                "effects": "read_only",
                "cardinality": "single",
                "stdout_schema": {}
            }],
            "errors": [{
                "kind": "usage",
                "exit_code": 2,
                "retryable": false,
                "description": "Invalid invocation"
            }]
        })
    }

    #[test]
    fn bundled_schema_is_valid_draft_2020_12() {
        let schema: serde_json::Value = serde_json::from_str(CLISPEC_SCHEMA_V0_3).unwrap();
        jsonschema::draft202012::new(&schema).expect("bundled schema must be valid");
    }

    #[test]
    fn minimal_document_validates() {
        validate_against_clispec_v0_3(&minimal_valid()).expect("minimal doc should validate");
    }

    #[test]
    fn v0_2_document_is_rejected() {
        let mut doc = minimal_valid();
        doc["clispec"] = serde_json::json!("0.2");
        validate_against_clispec_v0_3(&doc).expect_err("v0.2 must not validate as v0.3");
    }

    #[test]
    fn missing_required_field_fails() {
        let doc = serde_json::json!({ "name": "mytool", "version": "1.0.0" });
        validate_against_clispec_v0_3(&doc).expect_err("missing commands should fail");
    }

    #[test]
    fn error_kind_must_be_snake_case() {
        let mut doc = minimal_valid();
        doc["errors"] = serde_json::json!([{
            "kind": "Not-Found", "exit_code": 2, "retryable": false
        }]);
        validate_against_clispec_v0_3(&doc).expect_err("non-snake_case kind should fail");
    }

    #[test]
    fn a_ci_default_without_its_markers_validates() {
        // v0.3.0 accepted `output.ci` as an extension property, so a document
        // that declares it without `ci_env_vars` stays valid.
        let mut doc = minimal_valid();
        doc["output"] = serde_json::json!({"piped": "text", "ci": "text"});
        validate_against_clispec_v0_3(&doc).expect("ci without markers should validate");
        doc["output"]["ci_env_vars"] = serde_json::json!(["CI"]);
        validate_against_clispec_v0_3(&doc).expect("ci with markers should validate");
        doc["output"]["ci_env_vars"] = serde_json::json!([]);
        validate_against_clispec_v0_3(&doc).expect_err("an empty marker list should fail");
    }

    #[test]
    fn additional_properties_are_permitted() {
        let mut doc = minimal_valid();
        doc["commands"][0]["x_custom"] = serde_json::json!("anything");
        doc["x_tool_metadata"] = serde_json::json!({"vendor": "acme"});
        validate_against_clispec_v0_3(&doc).expect("extensions should validate");
    }

    #[test]
    fn exit_code_coverage_requires_one_valid_contract_per_kind() {
        let full = serde_json::json!({"errors": [
            {"kind": "auth", "exit_code": 3},
            {"kind": "not_found", "exit_code": 4}
        ]});
        assert!(matches!(exit_code_coverage(&full), ExitCodeCoverage::Full));

        let with_passthrough = serde_json::json!({"errors": [
            {"kind": "auth", "exit_code": 3},
            {"kind": "job_failed", "exit_code_passthrough": true}
        ]});
        assert!(matches!(
            exit_code_coverage(&with_passthrough),
            ExitCodeCoverage::Full
        ));

        let invalid = |kinds: &[&str], total| ExitCodeCoverage::Invalid {
            kinds: kinds.iter().map(|k| k.to_string()).collect(),
            total,
        };

        // A passthrough kind does not stand in for a kind with no contract.
        let missing = serde_json::json!({"errors": [
            {"kind": "job_failed", "exit_code_passthrough": true},
            {"kind": "usage"}
        ]});
        assert_eq!(exit_code_coverage(&missing), invalid(&["usage"], 2));

        // Both contracts on one kind is not one contract.
        let both = serde_json::json!({"errors": [
            {"kind": "job_failed", "exit_code": 17, "exit_code_passthrough": true}
        ]});
        assert_eq!(exit_code_coverage(&both), invalid(&["job_failed"], 1));

        // A fixed code must be a failure code a process can exit with.
        let out_of_range = serde_json::json!({"errors": [
            {"kind": "zero", "exit_code": 0},
            {"kind": "big", "exit_code": 256},
            {"kind": "negative", "exit_code": -1},
            {"kind": "text", "exit_code": "2"},
            {"kind": "edge", "exit_code": 255},
            {"kind": "off", "exit_code": 1, "exit_code_passthrough": false},
            {"kind": "fraction", "exit_code": 2.5},
            {"kind": "big_integral", "exit_code": 256.0}
        ]});
        assert_eq!(
            exit_code_coverage(&out_of_range),
            invalid(
                &[
                    "zero",
                    "big",
                    "negative",
                    "text",
                    "fraction",
                    "big_integral"
                ],
                8
            )
        );

        // An integral number is an integer to JSON Schema, so it is a code.
        let integral = serde_json::from_str::<serde_json::Value>(
            r#"{"errors": [{"kind": "usage", "exit_code": 2}, {"kind": "auth", "exit_code": 3.0}]}"#,
        )
        .unwrap();
        assert_eq!(exit_code_coverage(&integral), ExitCodeCoverage::Full);

        let none_declared = serde_json::json!({"errors": [
            {"kind": "auth"},
            {"kind": "not_found"}
        ]});
        assert_eq!(
            exit_code_coverage(&none_declared),
            invalid(&["auth", "not_found"], 2)
        );

        let none = serde_json::json!({"name": "mytool"});
        assert!(matches!(
            exit_code_coverage(&none),
            ExitCodeCoverage::NoErrors
        ));
    }

    #[test]
    fn effects_coverage_counts_flat_commands() {
        let doc = serde_json::json!({"commands": [
            {"name": "list", "effects": "read_only"},
            {"name": "apps deploy", "effects": "idempotent"},
            {"name": "apps status"}
        ]});
        assert!(matches!(
            effects_coverage(&doc),
            EffectsCoverage::Partial {
                missing: 1,
                total: 3
            }
        ));

        let full = serde_json::json!({"commands": [
            {"name": "list", "effects": "read_only"}
        ]});
        assert!(matches!(effects_coverage(&full), EffectsCoverage::Full));

        let none = serde_json::json!({"name": "mytool"});
        assert!(matches!(
            effects_coverage(&none),
            EffectsCoverage::NoCommands
        ));
    }
}
