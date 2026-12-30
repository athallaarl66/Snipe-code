use serde_json::Value;
use snipe_code::{
    audit,
    history::{HistoryStore, ScanEnvelope},
};
use std::{fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("snipe-issues-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("project")).unwrap();
        fs::write(dir.join("project/.gitignore"), ".env\n").unwrap();
        fs::write(dir.join("project/.env.example"), "").unwrap();
        Self(dir)
    }

    fn scan(&self, source: &str, second: u8) -> ScanEnvelope {
        let root = self.0.join("project");
        fs::write(root.join("main.rs"), source).unwrap();
        let audit = audit::run_audit_scan(root.to_str().unwrap()).unwrap();
        let mut scan = ScanEnvelope::from_audit(&root, audit).unwrap();
        scan.result.scanned_at_utc = format!("2024-01-01T00:00:{second:02}Z");
        scan
    }

    fn save(&self, scan: &ScanEnvelope) {
        HistoryStore::open_in(&self.0).unwrap().save(scan).unwrap();
        assert!(self.0.join("history.sqlite3").is_file());
    }

    fn run(&self, args: &[&str], success: bool) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_snipe-code"))
            .current_dir(&self.0)
            .env("SNIPE_CODE_DATA_DIR", &self.0)
            .arg("issues")
            .args(args)
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stdout.contains("canary") && !stderr.contains("canary"));
        assert_eq!(output.status.success(), success, "{stdout} {stderr}");
        if stdout.is_empty() && !success {
            Value::Null
        } else {
            serde_json::from_str(&stdout).unwrap()
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const HIT: &str = include_str!("fixtures/sast/rust/shell-tainted.rs");

impl Fixture {
    fn sync(&self, scan: &ScanEnvelope) -> Value {
        self.save(scan);
        self.run(&["sync", &scan.result.run_id], true)
    }
}

#[test]
fn overdue_queue_prioritizes_high_risk_before_older_low_risk() {
    let f = Fixture::new();
    fs::remove_file(f.0.join("project/.env.example")).unwrap();
    f.sync(&f.scan("fn main() {}", 1));
    f.sync(&f.scan(HIT, 2));
    for rows in [f.run(&["list"], true), f.run(&["notify"], false)] {
        assert_eq!(rows[0]["severity"], "HIGH");
        assert_eq!(rows[1]["severity"], "LOW");
    }
}

#[test]
fn only_newer_comparable_evidence_verifies_or_reopens_the_same_issue() {
    let f = Fixture::new();
    let first = f.scan(HIT, 1);
    f.sync(&first);
    let id = f.run(&["list"], true)[0]["id"].to_string();
    f.run(&["assign", &id, "ops"], true);
    let mut partial = f.scan("fn main() {}", 2);
    partial.result.sast.clear();
    f.sync(&partial);
    let mut changed = f.scan("fn main() {}", 3);
    changed.result.exclusions.push("main.rs".into());
    f.sync(&changed);
    let mut unknown = f.scan("fn main() {}", 4);
    unknown.result.evaluated_rule_groups[0].status = "unknown".into();
    f.sync(&unknown);
    assert_eq!(f.run(&["list"], true)[0]["status"], "open");
    let clean = f.scan("fn main() {}", 5);
    f.sync(&clean);
    assert_eq!(f.run(&["list"], true)[0]["status"], "verified");
    f.run(&["sync", &first.result.run_id], false);
    f.run(&["start", &id], false);
    let mut bad = f.scan(HIT, 6);
    bad.result.sast[0].status = snipe_code::sast::SastStatus::Error;
    f.sync(&bad);
    assert_eq!(f.run(&["list"], true)[0]["status"], "verified");
    f.sync(&f.scan(HIT, 7));
    let rows = f.run(&["list"], true);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["status"], "open");
    assert_eq!(rows[0]["owner"], "ops");
    let events = f.run(&["audit", &id], true);
    assert_eq!(
        events.as_array().unwrap().last().unwrap()["action"],
        "reopened"
    );
    let (_, token) = HistoryStore::preview_delete(&f.0, &first.result.project_id).unwrap();
    HistoryStore::open_in(&f.0)
        .unwrap()
        .delete_project(&first.result.project_id, &token)
        .unwrap();
    assert_eq!(f.run(&["list"], true), serde_json::json!([]));
    f.run(&["audit", &id], false);
}

#[test]
fn expiring_decisions_keep_the_original_sla_and_notify_ci() {
    let f = Fixture::new();
    let scan = f.scan(HIT, 1);
    f.save(&scan);
    f.run(&["sync", &scan.result.run_id, "--sla-days", "7"], true);
    let rows = f.run(&["notify"], false);
    assert_eq!(rows[0]["due"], "2024-01-08");
    let id = rows[0]["id"].to_string();
    f.run(&["start", &id], true);
    assert_eq!(
        f.run(&["list", "--overdue"], true)[0]["status"],
        "in-progress"
    );
    let db = rusqlite::Connection::open(f.0.join("history.sqlite3")).unwrap();
    let until: String = db
        .query_row("SELECT date('now','+7 days')", [], |r| r.get(0))
        .unwrap();
    for (op, reason) in [
        ("exception", "accepted-risk"),
        ("false-positive", "test-fixture"),
    ] {
        for (date, why) in [
            ("2020-01-01", reason),
            ("9999-02-30", reason),
            (until.as_str(), "token=canary"),
        ] {
            f.run(&[op, &id, "--until", date, "--reason", why], false);
        }
        f.run(&[op, &id, "--until", &until, "--reason", reason], true);
        assert_eq!(f.run(&["notify"], true), serde_json::json!([]));
        assert_eq!(f.run(&["list", "--status", op], true)[0]["reason"], reason);
        // Advance only the synthetic decision to its UTC expiry boundary.
        db.execute("UPDATE issue_events SET expires=date('now') WHERE seq=(SELECT max(seq) FROM issue_events)", []).unwrap();
        let rows = f.run(&["notify", "--project", &scan.result.project_id], false);
        assert_eq!(rows[0]["status"], "open");
        assert_eq!(rows[0]["due"], "2024-01-08");
        let events = f.run(&["audit", &id], true);
        assert_eq!(
            events.as_array().unwrap().last().unwrap()["action"],
            "expired"
        );
    }
    f.run(&["list", "--status", "typo"], false);
    assert!(
        !String::from_utf8_lossy(&fs::read(f.0.join("history.sqlite3")).unwrap())
            .contains("canary")
    );
}

#[test]
fn sync_tracks_a_saved_finding_once_and_assignment_is_audited() {
    let f = Fixture::new();
    let scan = f.scan(HIT, 1);
    f.save(&scan);
    let sync = ["sync", &scan.result.run_id];
    f.run(&sync, true);
    f.run(&sync, true);
    let rows = f.run(&["list", "--status", "open"], true);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["key"], scan.result.findings[0].fingerprint);
    let id = rows[0]["id"].to_string();
    f.run(&["assign", &id, "team-api"], true);
    f.run(&["assign", &id, "token=canary"], false);
    assert_eq!(f.run(&["list"], true)[0]["owner"], "team-api");
    let events = f.run(&["audit", &id], true);
    assert_eq!(events.as_array().unwrap().len(), 2);
    assert_eq!(events[0]["run_id"], scan.result.run_id);
    assert_eq!(events[1]["action"], "assigned");
    assert_eq!(events[1]["owner"], "team-api");
}
