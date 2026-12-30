use crate::history::ScanResult;
use serde_json::json;
use std::fmt::Write;

fn uri(file: &str) -> String {
    let mut out = String::new();
    for b in file.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}

pub(super) fn render(scan: &ScanResult) -> String {
    let results: Vec<_> = scan
        .findings
        .iter()
        .map(|f| {
            let level = match f.severity.as_str() {
                "HIGH" => "error",
                "MEDIUM" => "warning",
                _ => "note",
            };
            let mut item = json!({
                "ruleId":f.rule_id, "level":level,
                "message":{"text":format!("Review finding: {}", f.rule_id)},
                "partialFingerprints":{format!("snipe/v{}",f.fingerprint_version):f.fingerprint}
            });
            if !f.file.is_empty() {
                let mut location = json!({"artifactLocation":{"uri":uri(&f.file)}});
                if f.line > 0 {
                    location["region"] = json!({"startLine":f.line});
                }
                item["locations"] = json!([{"physicalLocation":location}]);
            }
            item
        })
        .collect();
    json!({"version":"2.1.0","runs":[{
        "tool":{"driver":{"name":"SNIPE-CODE","version":scan.tool_version}},
        "properties":{"scope":"source","securityGate":scan.security_gate,
            "sourceGate":crate::security::Gate::evaluate(crate::security::Scope::Source, scan).state},
        "results":results
    }]}).to_string()
}
