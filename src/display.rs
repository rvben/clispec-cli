use std::io::IsTerminal;

use owo_colors::OwoColorize;

use crate::scorer::Score;

/// Print the score. `as_json` is the already-resolved output decision (see
/// `OutputFormat::is_json`): JSON to stdout, or the human-readable report to
/// stdout. Either way the primary output goes to stdout so it composes cleanly.
pub fn print_score(score: &Score, as_json: bool) {
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(score).expect("serialize")
        );
        return;
    }

    // Only colorize for a terminal, so `clispec -o text score X | cat` stays
    // plain text instead of leaking ANSI escapes.
    let color = std::io::stdout().is_terminal();
    let paint = |text: String, style: fn(&str) -> String| {
        if color { style(&text) } else { text }
    };

    println!();

    for p in &score.principles {
        let bar = render_bar(p.score, p.max);
        println!(
            "  {:<24}{} {}/{}",
            paint(p.name.to_string(), |s| s.bold().to_string()),
            bar,
            p.score,
            p.max
        );

        for check in &p.checks {
            if check.skipped {
                // A skipped check carries no points either way; show why
                // the scorer did not run it.
                println!(
                    "    {} {} {}",
                    paint("\u{25cb}".to_string(), |s| s.dimmed().to_string()),
                    paint(check.name.to_string(), |s| s.dimmed().to_string()),
                    paint(
                        format!("({})", check.detail.as_deref().unwrap_or("skipped")),
                        |s| s.dimmed().to_string()
                    )
                );
            } else if check.passed {
                println!(
                    "    {} {}",
                    paint("\u{2713}".to_string(), |s| s.green().to_string()),
                    paint(check.name.to_string(), |s| s.green().to_string())
                );
            } else {
                // Cite the conformance checklist item behind the failure so
                // the score points at spec text, not scorer behavior.
                let citation = check
                    .checklist
                    .map(|id| format!(" [{id}]"))
                    .unwrap_or_default();
                println!(
                    "    {} {}{}",
                    paint("\u{2717}".to_string(), |s| s.red().to_string()),
                    paint(check.name.to_string(), |s| s.red().to_string()),
                    paint(citation, |s| s.dimmed().to_string())
                );
            }
        }
        println!();
    }

    let unsatisfied = unsatisfied_items(score);
    if !unsatisfied.is_empty() {
        println!(
            "  {}",
            paint("Unsatisfied checklist items:".to_string(), |s| s
                .bold()
                .to_string())
        );
        for (id, summary) in unsatisfied {
            println!(
                "    {} {}",
                paint(format!("[{id}]"), |s| s.yellow().to_string()),
                summary
            );
        }
        println!();
    }

    println!(
        "  {}",
        paint(
            format!(
                "Overall: {}/{} ({}%) \u{2014} {}",
                score.score, score.max, score.percentage, score.grade
            ),
            |s| s.bold().to_string()
        )
    );
    if score.skipped > 0 {
        println!(
            "  {} skipped, each for the reason shown; the score counts only the checks that ran",
            match score.skipped {
                1 => "1 check".to_string(),
                n => format!("{n} checks"),
            }
        );
    }
    println!("  Spec: https://clispec.dev/#conformance");
    println!();
}

/// The conformance checklist items a check that ran failed, in checklist
/// order, so the score points back at spec text. A skipped check says nothing
/// about the tool, so it lists no item.
fn unsatisfied_items(score: &Score) -> Vec<(&'static str, &'static str)> {
    let failing: Vec<&str> = score
        .principles
        .iter()
        .flat_map(|p| &p.checks)
        .filter(|c| !c.passed && !c.skipped)
        .filter_map(|c| c.checklist)
        .collect();
    crate::checks::CHECKLIST_ITEMS
        .iter()
        .filter(|(id, _)| failing.contains(id))
        .copied()
        .collect()
}

fn render_bar(score: u32, max: u32) -> String {
    let width = 10;
    let filled = if max > 0 {
        ((score as f32 / max as f32) * width as f32) as usize
    } else {
        0
    };
    let empty = width - filled;
    format!("{}{}", "\u{2588}".repeat(filled), "\u{2591}".repeat(empty))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{CheckResult, PrincipleScore};

    fn score_of(checks: Vec<CheckResult>) -> Score {
        let max = checks.len() as u32;
        Score {
            tool: "tool".to_string(),
            path: "tool".to_string(),
            score: 0,
            max: 0,
            percentage: 0,
            skipped: 0,
            grade: String::new(),
            principles: vec![PrincipleScore::new("p", checks, max)],
        }
    }

    #[test]
    fn a_skipped_check_lists_no_unsatisfied_item() {
        let score = score_of(vec![
            CheckResult::skip("Valid JSON output", "not run"),
            CheckResult::skip("Clean stdout when piped", "not run"),
            CheckResult::fail("Structured errors"),
        ]);
        assert_eq!(
            unsatisfied_items(&score)
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>(),
            ["error-envelope"]
        );
        // Control: the same checks failing list their items.
        let score = score_of(vec![
            CheckResult::fail("Valid JSON output"),
            CheckResult::fail("Clean stdout when piped"),
        ]);
        assert_eq!(
            unsatisfied_items(&score)
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>(),
            ["structured-output", "stream-separation"]
        );
    }
}
