mod common;

use common::Workspace;
use serde_json::{Value, json};
use snipe_code::history;
use std::fs;

fn scan() -> Value {
    json!({"schema_version": history::SCHEMA_VERSION, "result": {
        "run_id":"current", "scanned_at_utc":"2026-05-01T00:00:00Z", "project_id":"demo",
        "tool_version":"0.6.1", "rule_version":history::RULE_VERSION,
        "detected_scopes":[], "evaluated_rule_groups":[], "exclusions":[],
        "findings":[], "high":0, "medium":0, "low":0, "policy_failed":false
    }})
}

fn dashboard(args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_snipe-code"))
        .arg("dashboard")
        .args(args)
        .output()
        .unwrap();
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn render(scan: &Value, extra: &[&str]) -> String {
    fs::write("scan.json", scan.to_string()).unwrap();
    let mut args = vec!["scan.json", "--output", "report.html"];
    args.extend(extra);
    let result = dashboard(&args);
    result.unwrap();
    assert!(!std::path::Path::new("unused").exists());
    fs::read_to_string("report.html").unwrap()
}

#[test]
fn offline_snapshot_marks_missing_analysis_unknown_and_preserves_existing_output() {
    let _workspace = Workspace::new("dashboard-empty");
    let html = render(&scan(), &[]);
    for text in [
        "<!doctype html>",
        "Content-Security-Policy",
        "default-src 'none'",
        "Quality gate: unknown",
        "Coverage: unknown",
        "Delta: unknown",
        "SAST: unknown",
        "SCA: unknown",
        "No findings recorded",
    ] {
        assert!(html.contains(text), "{text}");
    }
    assert!(!html.contains("clean"));
    fs::write("report.html", "existing").unwrap();
    assert!(dashboard(&["scan.json", "--output", "report.html"]).is_err());
    assert_eq!(fs::read_to_string("report.html").unwrap(), "existing");
}

#[test]
fn comparison_only_accepts_the_same_project() {
    let _workspace = Workspace::new("dashboard-comparison");
    let mut old = with_finding();
    old["result"]["run_id"] = json!("previous");
    old["result"]["scanned_at_utc"] = json!("2026-04-30T00:00:00Z");
    fs::write("old.json", old.to_string()).unwrap();
    assert!(
        render(&scan(), &["--previous", "old.json"]).contains("Previous: 1 findings; change: -1")
    );
    old["result"]["project_id"] = json!("other");
    fs::write("old.json", old.to_string()).unwrap();
    assert!(dashboard(&["scan.json", "--previous", "old.json", "--output", "unused"]).is_err());
    assert!(!std::path::Path::new("unused").exists());
}

#[test]
fn quality_shows_measured_coverage_source_evidence_and_saved_delta() {
    let _workspace = Workspace::new("dashboard-quality");
    let mut current = scan();
    let coverage = json!({"id":"lcov-line-coverage","version":1,"unit":"basis-points",
        "required":true,"comparison":"minimum","threshold":8500,"unknown":"unknown","exclusions":[]});
    let lines = json!({"id":"rust-function-lines","version":1,"unit":"lines",
        "required":true,"comparison":"maximum","threshold":16,"unknown":"fail","exclusions":[]});
    current["result"]["quality"] = json!({
        "version":1,"config":{"version":1,"enabled":true,"metrics":[coverage,lines]},
        "state":"fail","metrics":[
            {"policy":coverage,"value":6666,"state":"fail","files":["lib.rs"],
             "coverage":{"format":"lcov-v1-line-records","payload_sha256":"a".repeat(64),
                         "covered_lines":2,"total_lines":3}},
            {"policy":lines,"value":15,"state":"pass","files":["lib.rs"],
             "evidence":{"file":"lib.rs","line":42}}
        ],
        "delta":{"state":"pass","baseline":{"run_id":"prior","project_id":"demo","schema_version":2,
          "rule_version":history::RULE_VERSION,"identities":[],"base_commit":"b".repeat(40)},
          "new":[],"resolved":["a".repeat(64)],"unchanged":[]}
    });
    let html = render(&current, &[]);
    for text in [
        "Quality gate: fail",
        "66.66%",
        "2 of 3 lines",
        "85.00%",
        "rust-function-lines",
        "lib.rs:42",
        "0 new",
        "1 resolved",
        "0 unchanged",
    ] {
        assert!(html.contains(text), "{text}");
    }
}

fn with_finding() -> Value {
    let mut current = scan();
    let file = "src/a&b<\"'>.rs";
    let rule = "hardcoded-secret-token";
    current["result"]["high"] = json!(1);
    current["result"]["highest_severity"] = json!("HIGH");
    current["result"]["policy_failed"] = json!(true);
    current["result"]["findings"] = json!([{
        "file":file, "line":7, "severity":"HIGH", "category":"Hardcoded Secret",
        "rule_id":rule, "description":"private-canary", "snippet":"private-canary",
        "fingerprint_version":1,
        "fingerprint":history::finding_fingerprint(history::RULE_VERSION,rule,file,7,"HIGH")
    }]);
    current
}

#[test]
fn review_is_filterable_and_renders_only_escaped_metadata() {
    let _workspace = Workspace::new("dashboard-escape");
    let mut current = with_finding();
    current["result"]["evaluated_rule_groups"] = json!([{
        "rule_group":"</script><script>alert(1)</script>", "status":"unknown"
    }]);
    current["result"]["sast"] = json!([{
        "file":"view.vue", "status":"unknown", "language":"unsupported",
        "rule_pack_version":"1.0.0", "findings":[], "error":"private-canary"
    }]);
    let html = render(&current, &[]);
    for text in [
        "Hotspots",
        "src/a&amp;b&lt;&quot;&#39;&gt;.rs:7",
        "hardcoded-secret-token",
        "HIGH",
        "Rotate",
        "Severity",
        "Search",
        "Reset",
        "SAST: unknown",
        "view.vue",
        "unsupported",
        "&lt;/script&gt;",
        "script-src 'nonce-",
    ] {
        assert!(html.contains(text), "{text}");
    }
    assert_eq!(html.matches("<script").count(), 1);
    for text in [
        "private-canary",
        "innerHTML",
        "unsafe-inline",
        "http://",
        "https://",
        "<script>",
    ] {
        assert!(!html.contains(text), "{text}");
    }
}

#[test]
fn stale_advisory_retains_package_location_and_warns_about_scope() {
    let _workspace = Workspace::new("dashboard-advisory");
    let mut current = scan();
    let snapshot = json!({"source":"GitHub Advisory Database","license":"CC-BY-4.0",
        "endpoint":snipe_code::sca::ENDPOINT,"fetched_at":1,"expires_at":1+snipe_code::sca::MAX_AGE,
        "payload_sha256":"a".repeat(64)});
    current["result"]["sca"] = json!({"status":"stale","issues":["private-canary"],
    "snapshot":snapshot, "coverage":"private-canary", "packages":[{
        "package":"demo","version":"1.2.3","direct":false,"status":"stale",
        "path":"node_modules/demo","severity":"high","snapshot":snapshot,
        "advisory_id":"GHSA-2345-6789-cfgh","source":"GitHub Advisory Database"
    }]});
    let html = render(&current, &[]);
    for text in [
        "SCA: stale",
        "demo@1.2.3",
        "transitive",
        "node_modules/demo",
        "GHSA-2345-6789-cfgh",
        "package-lock.json v3",
        "GitHub Advisory Database",
    ] {
        assert!(html.contains(text), "{text}");
    }
    assert!(!html.contains("private-canary"));
    assert!(!html.contains("https://"));
}
