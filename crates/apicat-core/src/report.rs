//! JSON and JUnit reports for the command line runner.

use serde_json::json;

use crate::runner::RunSummary;

pub fn summary_json(summary: &RunSummary) -> serde_json::Value {
    let runs: Vec<serde_json::Value> = summary
        .runs
        .iter()
        .map(|run| {
            json!({
                "name": run.name,
                "path": run.path,
                "method": run.method,
                "url": run.url,
                "status": run.status,
                "statusText": run.status_text,
                "success": run.success,
                "skipped": run.skipped,
                "error": run.error,
                "durationMs": run.duration_ms,
                "responseSize": run.response_size,
                "assertions": run.assertions.iter().map(|a| json!({
                    "name": a.name,
                    "expected": a.expected,
                    "actual": a.actual,
                    "passed": a.passed,
                    "error": a.error,
                })).collect::<Vec<_>>(),
                "tests": run.tests.iter().map(|t| json!({
                    "name": t.name,
                    "passed": t.passed,
                    "error": t.error,
                })).collect::<Vec<_>>(),
                "logs": run.logs,
            })
        })
        .collect();
    json!({
        "collection": summary.collection,
        "environment": summary.environment,
        "durationMs": summary.duration_ms,
        "total": summary.runs.len(),
        "passed": summary.passed(),
        "failed": summary.failed(),
        "skipped": summary.skipped(),
        "success": summary.success(),
        "requests": runs,
    })
}

/// Builds a JUnit XML document. The format matches the one used by the Bruno CLI closely.
pub fn junit_xml(summary: &RunSummary) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<testsuites name=\"{}\" tests=\"{}\" failures=\"{}\" skipped=\"{}\" time=\"{:.3}\">\n",
        xml_escape(&summary.collection),
        summary.runs.len(),
        summary.failed(),
        summary.skipped(),
        summary.duration_ms as f64 / 1000.0
    ));
    for run in &summary.runs {
        let failures = run.assertion_failures() + run.test_failures();
        let skipped = if run.skipped { 1 } else { 0 };
        out.push_str(&format!(
            "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\" skipped=\"{}\" time=\"{:.3}\">\n",
            xml_escape(&run.name),
            run.assertions.len() + run.tests.len(),
            failures,
            skipped,
            run.duration_ms as f64 / 1000.0
        ));
        for assertion in &run.assertions {
            out.push_str(&format!(
                "    <testcase name=\"{}\" classname=\"{}\" time=\"{:.3}\">",
                xml_escape(&format!("assert: {}", assertion.name)),
                xml_escape(&run.name),
                run.duration_ms as f64 / 1000.0
            ));
            if !assertion.passed {
                out.push_str(&format!(
                    "<failure message=\"{}\">{}</failure>",
                    xml_escape(
                        &assertion
                            .error
                            .clone()
                            .unwrap_or_else(|| "assertion failed".into())
                    ),
                    xml_escape(&format!(
                        "expected: {}\nactual: {}",
                        assertion.expected, assertion.actual
                    ))
                ));
            }
            out.push_str("</testcase>\n");
        }
        for test in &run.tests {
            out.push_str(&format!(
                "    <testcase name=\"{}\" classname=\"{}\" time=\"{:.3}\">",
                xml_escape(&test.name),
                xml_escape(&run.name),
                run.duration_ms as f64 / 1000.0
            ));
            if !test.passed {
                out.push_str(&format!(
                    "<failure message=\"{}\">{}</failure>",
                    xml_escape(test.error.as_deref().unwrap_or("test failed")),
                    xml_escape(test.error.as_deref().unwrap_or(""))
                ));
            }
            out.push_str("</testcase>\n");
        }
        if run.skipped {
            out.push_str(&format!(
                "    <testcase name=\"{}\" classname=\"{}\"><skipped/></testcase>\n",
                xml_escape(&run.name),
                xml_escape(&run.name)
            ));
        }
        out.push_str("  </testsuite>\n");
    }
    out.push_str("</testsuites>\n");
    out
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
