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

/// The JSON report as pretty-printed text, for export.
pub fn json_report(summary: &RunSummary) -> String {
    serde_json::to_string_pretty(&summary_json(summary)).unwrap_or_else(|_| "{}".to_string())
}

/// Builds a self-contained HTML report of a finished run.
pub fn html_report(summary: &RunSummary) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">");
    out.push_str(&format!(
        "<title>{} - APICat run report</title>",
        html_escape(&summary.collection)
    ));
    out.push_str(
        "<style>\
body{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;margin:32px;color:#1f2328;background:#fff}\
h1{font-size:22px;margin:0 0 6px}h2{font-size:16px;margin:28px 0 10px}\
.meta{color:#6e7781;font-size:13px;margin-bottom:18px}\
.stats{display:flex;gap:12px;flex-wrap:wrap;margin:14px 0 22px}\
.stat{border:1px solid #d0d7de;border-radius:8px;padding:10px 14px;min-width:110px}\
.stat b{display:block;font-size:20px}.stat span{font-size:12px;color:#6e7781}\
table{border-collapse:collapse;width:100%;font-size:13px;margin:10px 0 18px}\
th,td{border:1px solid #d0d7de;padding:7px 9px;text-align:left;vertical-align:top}\
th{background:#f6f8fa}code{font-family:ui-monospace,Consolas,monospace;font-size:12px}\
.pass{color:#1a7f37}.fail{color:#cf222e}.skip{color:#6e7781}\
.detail{margin:4px 0 0;padding-left:18px}.detail li{margin:2px 0}\
@media(prefers-color-scheme:dark){body{background:#0d1117;color:#e6edf3}\
.stat,th,td{border-color:#30363d}th{background:#161b22}.meta,.stat span{color:#8b949e}}\
</style></head><body>\n",
    );
    out.push_str(&format!("<h1>{}</h1>\n", html_escape(&summary.collection)));
    let environment = summary.environment.as_deref().unwrap_or("No environment");
    out.push_str(&format!(
        "<div class=\"meta\">Environment: {} &middot; Duration: {:.2}s &middot; {} requests</div>\n",
        html_escape(environment),
        summary.duration_ms as f64 / 1000.0,
        summary.runs.len()
    ));
    out.push_str(&format!(
        "<div class=\"stats\"><div class=\"stat\"><b>{}</b><span>Total</span></div>\
<div class=\"stat\"><b class=\"pass\">{}</b><span>Passed</span></div>\
<div class=\"stat\"><b class=\"fail\">{}</b><span>Failed</span></div>\
<div class=\"stat\"><b class=\"skip\">{}</b><span>Skipped</span></div></div>\n",
        summary.runs.len(),
        summary.passed(),
        summary.failed(),
        summary.skipped()
    ));
    out.push_str(
        "<h2>Requests</h2>\n<table><thead><tr><th>#</th><th>Method</th><th>Request</th><th>Status</th><th>Result</th><th>Duration</th><th>Details</th></tr></thead><tbody>\n",
    );
    for (index, run) in summary.runs.iter().enumerate() {
        let (status_class, result) = if run.skipped {
            ("skip", "Skipped")
        } else if run.success {
            ("pass", "Passed")
        } else {
            ("fail", "Failed")
        };
        let status = match run.status {
            Some(status) => format!("{status} {}", run.status_text),
            None => "No response".to_string(),
        };
        out.push_str(&format!(
            "<tr><td>{}</td><td><code>{}</code></td><td>{}<br><code>{}</code></td><td>{}</td><td class=\"{}\">{}</td><td>{:.2}s</td><td>",
            index + 1,
            html_escape(&run.method),
            html_escape(&run.name),
            html_escape(&run.url),
            html_escape(status.trim()),
            status_class,
            result,
            run.duration_ms as f64 / 1000.0
        ));
        if let Some(error) = &run.error {
            out.push_str(&format!("<div class=\"fail\">{}</div>", html_escape(error)));
        }
        if !run.assertions.is_empty() || !run.tests.is_empty() {
            out.push_str("<ul class=\"detail\">");
            for assertion in &run.assertions {
                let (class, mark) = if assertion.passed {
                    ("pass", "PASS")
                } else {
                    ("fail", "FAIL")
                };
                let mut text = format!(
                    "Assertion {} {}: expected {}, actual {}",
                    mark, assertion.name, assertion.expected, assertion.actual
                );
                if let Some(error) = &assertion.error {
                    text.push_str(&format!(" ({error})"));
                }
                out.push_str(&format!(
                    "<li class=\"{}\">{}</li>",
                    class,
                    html_escape(&text)
                ));
            }
            for test in &run.tests {
                let (class, mark) = if test.passed {
                    ("pass", "PASS")
                } else {
                    ("fail", "FAIL")
                };
                let mut text = format!("Test {mark} {}", test.name);
                if let Some(error) = &test.error {
                    text.push_str(&format!(" ({error})"));
                }
                out.push_str(&format!(
                    "<li class=\"{}\">{}</li>",
                    class,
                    html_escape(&text)
                ));
            }
            out.push_str("</ul>");
        }
        out.push_str("</td></tr>\n");
    }
    out.push_str("</tbody></table>\n</body></html>\n");
    out
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{CheckResult, RequestRun};
    use crate::script::TestResult;

    fn summary() -> RunSummary {
        RunSummary {
            collection: "Demo <API>".to_string(),
            environment: Some("Dev".to_string()),
            runs: vec![RequestRun {
                name: "List <users>".to_string(),
                path: std::path::PathBuf::from("users.bru"),
                method: "GET".to_string(),
                url: "https://example.test/users?a=1&b=2".to_string(),
                status: Some(200),
                status_text: "OK".to_string(),
                success: false,
                skipped: false,
                error: None,
                duration_ms: 42,
                response_size: 10,
                assertions: vec![CheckResult {
                    name: "res.status".to_string(),
                    expected: "eq 201".to_string(),
                    actual: "200".to_string(),
                    passed: false,
                    error: Some("expected 201, got 200".to_string()),
                }],
                tests: vec![TestResult {
                    name: "returns JSON".to_string(),
                    passed: true,
                    error: None,
                }],
                logs: Vec::new(),
                response: None,
                sent_headers: Vec::new(),
                sent_body: String::new(),
                events: Vec::new(),
                runtime_vars: Vec::new(),
                iteration: 1,
                stop_run: false,
                next_request: None,
            }],
            duration_ms: 1234,
            cancelled: false,
        }
    }

    #[test]
    fn json_report_is_pretty_and_complete() {
        let text = json_report(&summary());
        assert!(text.contains("\"collection\": \"Demo <API>\""));
        assert!(text.contains("\"failed\": 1"));
        assert!(text.contains("\"passed\": 0"));
    }

    #[test]
    fn html_report_escapes_content_and_lists_details() {
        let html = html_report(&summary());
        assert!(html.contains("Demo &lt;API&gt;"));
        assert!(html.contains("List &lt;users&gt;"));
        assert!(html.contains("https://example.test/users?a=1&amp;b=2"));
        assert!(html.contains("returns JSON"));
        assert!(html.contains("expected 201, got 200"));
        assert!(html.contains("100.0%") || html.contains("Failed"));
        assert!(html.contains("class=\"fail\""));
    }

    #[test]
    fn junit_report_keeps_failure_details() {
        let xml = junit_xml(&summary());
        assert!(xml.contains("<testsuites name=\"Demo &lt;API&gt;\""));
        assert!(xml.contains("<failure message=\"expected 201, got 200\">"));
    }
}
