//! Local triage of saved scans. Only explicit issues commands touch these tables.
use crate::history::{HistoryStore, ScanResult, default_data_dir};
use crate::sast::SastStatus;
use crate::security::complete;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const HELP: &str = "\
snipe-code issues sync RUN_ID [--sla-days N]  Import a saved scan; SLA from first scan (1-3650 days, default 30)
  issues list [--project PROJECT_ID] [--status STATUS] [--overdue]
  issues notify [--project PROJECT_ID]  Print overdue JSON and exit nonzero if any
  issues assign ID OWNER              Lowercase team slug (a-z, 0-9, hyphen; max 32)
  issues start ID                     Mark in-progress or resume a waived issue
  issues exception ID --until YYYY-MM-DD --reason accepted-risk|compensating-control|pending-upgrade
  issues false-positive ID --until YYYY-MM-DD --reason test-fixture|unreachable|incorrect-match
  issues audit ID                     Show decision history
Sync runs in increasing UTC order. Only comparable rescans can verify or reopen.
Statuses: open, in-progress, exception, false-positive, verified. All output is JSON.
Overdue after due date UTC. Waivers expire at 00:00 UTC within 365 days, checked on each command.
Use public team identifiers only. Project history deletion also removes its issues and audit events.";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS issues (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    origin TEXT NOT NULL REFERENCES scan_runs(run_id) ON DELETE CASCADE,
    severity TEXT NOT NULL,
    due TEXT NOT NULL,
    UNIQUE(project_id, key)
);
CREATE TABLE IF NOT EXISTS issue_events (
    seq INTEGER PRIMARY KEY,
    issue_id INTEGER NOT NULL REFERENCES issues(id) ON DELETE CASCADE,
    at_utc TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
    action TEXT NOT NULL,
    run_id TEXT NOT NULL REFERENCES scan_runs(run_id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK(status IN ('open','in-progress','exception','false-positive','verified')),
    owner TEXT,
    reason TEXT,
    expires TEXT,
    CHECK ((status IN ('exception','false-positive')) = (expires IS NOT NULL)),
    CHECK ((expires IS NULL) = (reason IS NULL))
);
CREATE INDEX IF NOT EXISTS issue_events_issue ON issue_events(issue_id, seq);
CREATE TABLE IF NOT EXISTS issue_sync (
    project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
    run_id TEXT NOT NULL REFERENCES scan_runs(run_id) ON DELETE CASCADE
);";

#[derive(Serialize)]
struct Issue {
    id: i64,
    project_id: String,
    key: String,
    origin: String,
    severity: String,
    due: String,
    run_id: String,
    status: String,
    owner: Option<String>,
    reason: Option<String>,
    expires: Option<String>,
    overdue: bool,
}

impl Issue {
    fn transition(&mut self, status: &str) {
        self.status = status.into();
        self.expires = None;
        self.reason = None;
    }

    fn record(&self, db: &Connection, action: &str) -> Result<()> {
        db.execute(
            "INSERT INTO issue_events(issue_id,action,run_id,status,owner,reason,expires)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                self.id,
                action,
                self.run_id,
                self.status,
                self.owner,
                self.reason,
                self.expires
            ],
        )?;
        Ok(())
    }
}

fn change(db: &Connection, action: &str, id: &str, args: &[&str]) -> Result<Value> {
    let mut issue = current(db, None, Some(id.parse()?))?
        .pop()
        .ok_or("unknown issue")?;
    let event = match (action, args) {
        ("assign", [owner]) => {
            if owner.len() > 32
                || !owner.starts_with(|c: char| c.is_ascii_lowercase())
                || !owner
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return Err("expected a lowercase owner slug".into());
            }
            issue.owner = Some(owner.to_string());
            "assigned"
        }
        _ if issue.status == "verified" => {
            return Err("only a comparable rescan can reopen a verified issue".into());
        }
        ("start", []) => {
            issue.transition("in-progress");
            "started"
        }
        ("exception" | "false-positive", ["--until", until, "--reason", reason]) => {
            let valid = matches!(
                (action, *reason),
                (
                    "exception",
                    "accepted-risk" | "compensating-control" | "pending-upgrade"
                ) | (
                    "false-positive",
                    "test-fixture" | "unreachable" | "incorrect-match"
                )
            );
            if !valid || until.len() != 10 || !db.query_row(
                "SELECT date(?1,'+0 days') IS ?1 AND ?1 > date('now') AND ?1 <= date('now','+365 days')",
                [until], |r| r.get::<_,bool>(0),
            )? {
                return Err("invalid reason or expiry; see help issues".into());
            }
            issue.status = action.into();
            issue.reason = Some(reason.to_string());
            issue.expires = Some(until.to_string());
            action
        }
        _ => return Err(HELP.into()),
    };
    issue.record(db, event)?;
    Ok(json!(current(db, None, Some(issue.id))?[0]))
}

fn list(db: &Connection, mut args: &[&str], notify: bool) -> Result<Value> {
    let (mut project, mut status, mut overdue) = (None, None, notify);
    while !args.is_empty() {
        args = match args {
            ["--project", id, rest @ ..] if project.is_none() => {
                project = Some(*id);
                rest
            }
            [
                "--status",
                s @ ("open" | "in-progress" | "exception" | "false-positive" | "verified"),
                rest @ ..,
            ] if !notify && status.is_none() => {
                status = Some(*s);
                rest
            }
            ["--overdue", rest @ ..] if !overdue => {
                overdue = true;
                rest
            }
            _ => return Err(HELP.into()),
        };
    }
    if let Some(id) = project {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM issue_sync WHERE project_id=?1)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err("project has no synced scans".into());
        }
    }
    let mut rows = current(db, project, None)?;
    rows.retain(|i| (!overdue || i.overdue) && status.is_none_or(|s| i.status == s));
    rows.sort_by(|a, b| {
        let rank = |severity: &str| match severity {
            "HIGH" => 0,
            "MEDIUM" => 1,
            _ => 2,
        };
        (rank(&a.severity), &a.due, a.id).cmp(&(rank(&b.severity), &b.due, b.id))
    });
    Ok(json!(rows))
}

fn current(db: &Connection, project: Option<&str>, id: Option<i64>) -> Result<Vec<Issue>> {
    let mut stmt = db.prepare(
        "SELECT i.id,i.project_id,i.key,i.origin,i.severity,i.due,
                e.run_id,e.status,e.owner,e.reason,e.expires,
                e.status IN ('open','in-progress') AND i.due < date('now')
         FROM issues i JOIN issue_events e ON e.seq = (
             SELECT max(seq) FROM issue_events WHERE issue_id = i.id)
         WHERE (?1 IS NULL OR i.project_id = ?1) AND (?2 IS NULL OR i.id = ?2)
         ORDER BY i.id",
    )?;
    let rows = stmt.query_map((project, id), |r| {
        Ok(Issue {
            id: r.get(0)?,
            project_id: r.get(1)?,
            key: r.get(2)?,
            origin: r.get(3)?,
            severity: r.get(4)?,
            due: r.get(5)?,
            run_id: r.get(6)?,
            status: r.get(7)?,
            owner: r.get(8)?,
            reason: r.get(9)?,
            expires: r.get(10)?,
            overdue: r.get(11)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn audit(db: &Connection, id: i64) -> Result<Value> {
    let mut stmt = db.prepare(
        "SELECT at_utc,action,run_id,status,owner,reason,expires
         FROM issue_events WHERE issue_id = ?1 ORDER BY seq",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(json!({
            "at_utc": r.get::<_,String>(0)?, "action": r.get::<_,String>(1)?,
            "run_id": r.get::<_,String>(2)?, "status": r.get::<_,String>(3)?,
            "owner": r.get::<_,Option<String>>(4)?, "reason": r.get::<_,Option<String>>(5)?,
            "expires": r.get::<_,Option<String>>(6)?
        }))
    })?;
    let events = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if events.is_empty() {
        return Err("unknown issue".into());
    }
    Ok(Value::Array(events))
}

// None means absence (or recurrence) cannot be established for this identity.
fn evidence(old: &ScanResult, new: &ScanResult, key: &str, present: bool) -> Option<bool> {
    if old.project_id != new.project_id
        || old.tool_version != new.tool_version
        || old.rule_version != new.rule_version
        || old.detected_scopes != new.detected_scopes
        || old.exclusions != new.exclusions
        || !complete(old)
        || !complete(new)
    {
        return None;
    }
    let target = old.findings.iter().find(|f| f.fingerprint == key)?;
    if let Some(version) = &target.rule_version {
        for (scan, expected) in [(old, true), (new, present)] {
            let mut reports = scan.sast.iter().filter(|r| r.file == target.file);
            let report = reports.next()?;
            if reports.next().is_some()
                || report.status != SastStatus::Evaluated
                || report.language != "rust"
                || report.rule_pack_version != crate::sast::PACK_VERSION
                || report.findings.iter().any(|f| {
                    f.rule_id == target.rule_id
                        && (f.file != target.file
                            || &f.rule_version != version
                            || f.severity != target.severity)
                })
                || report
                    .findings
                    .iter()
                    .any(|f| f.rule_id == target.rule_id && f.line == target.line)
                    != expected
            {
                return None;
            }
        }
    }
    // A shifted line changes the fingerprint; do not count a possible move as a fix.
    if !present
        && new
            .findings
            .iter()
            .any(|f| f.rule_id == target.rule_id && f.file == target.file)
    {
        return None;
    }
    Some(present)
}

impl HistoryStore {
    fn saved(&self, run: &str) -> Result<ScanResult> {
        let scan = self
            .get(run)
            .map_err(|_| "invalid saved scan")?
            .ok_or("unknown run")?
            .result;
        if scan.run_id != run
            || scan.project_id == "legacy"
            || scan.rule_version == "legacy"
            || scan.tool_version.is_empty()
            || scan.rule_version.is_empty()
            || ![run, &scan.project_id].iter().all(|s| {
                s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            || scan.findings.iter().any(|f| f.fingerprint_version != 1)
            || !self.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM scan_runs WHERE run_id=?1 AND project_id=?2
                 AND scanned_at_utc=?3 AND julianday(?3) <= julianday('now'))",
                (run, &scan.project_id, &scan.scanned_at_utc),
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err("unsupported scan identity".into());
        }
        Ok(scan)
    }

    fn sync(&self, run: &str, days: u16) -> Result<Value> {
        if !(1..=3650).contains(&days) {
            return Err("SLA must be 1-3650 days".into());
        }
        let db = &self.connection;
        let scan = self.saved(run)?;
        let project = &scan.project_id;
        let previous: Option<String> = db
            .query_row(
                "SELECT run_id FROM issue_sync WHERE project_id=?1",
                [project],
                |r| r.get(0),
            )
            .optional()?;
        if previous.as_deref() == Some(run) {
            return Ok(json!({"created": 0, "replayed": true}));
        }
        if let Some(prev) = previous {
            if !db.query_row(
                "SELECT julianday(?1) > julianday(scanned_at_utc) FROM scan_runs WHERE run_id=?2",
                (&scan.scanned_at_utc, prev),
                |r| r.get::<_, bool>(0),
            )? {
                return Err("sync requires a newer scan timestamp".into());
            }
        }
        let mut hits: BTreeMap<_, _> = scan
            .findings
            .iter()
            .map(|f| (f.fingerprint.clone(), f.severity.as_str()))
            .collect();
        let mut existing = current(db, Some(project), None)?;
        existing.sort_by(|a, b| a.origin.cmp(&b.origin));
        let mut original: Option<ScanResult> = None;
        let (mut verified, mut reopened, mut inconclusive) = (0, 0, 0);
        for mut issue in existing {
            if original.as_ref().is_none_or(|s| s.run_id != issue.origin) {
                original = Some(self.saved(&issue.origin)?);
            }
            let present = hits.remove(&issue.key).is_some();
            let event = match evidence(original.as_ref().unwrap(), &scan, &issue.key, present) {
                None => {
                    inconclusive += 1;
                    "inconclusive"
                }
                Some(true) if issue.status == "verified" => {
                    reopened += 1;
                    issue.transition("open");
                    "reopened"
                }
                Some(false) if issue.status != "verified" => {
                    verified += 1;
                    issue.transition("verified");
                    "verified"
                }
                Some(true) => "observed",
                Some(false) => "still-absent",
            };
            issue.run_id = run.into();
            issue.record(db, event)?;
        }
        let mut created = 0;
        for (key, severity) in hits {
            db.execute(
                "INSERT INTO issues(project_id,key,origin,severity,due)
                 VALUES (?1,?2,?3,?4,date(?5,?6))",
                params![
                    project,
                    key,
                    run,
                    severity,
                    scan.scanned_at_utc,
                    format!("+{days} days")
                ],
            )?;
            db.execute(
                "INSERT INTO issue_events(issue_id,action,run_id,status) VALUES (?1,'opened',?2,'open')",
                (db.last_insert_rowid(),run),
            )?;
            created += 1;
        }
        db.execute(
            "INSERT INTO issue_sync(project_id,run_id) VALUES (?1,?2)
             ON CONFLICT(project_id) DO UPDATE SET run_id=excluded.run_id",
            (project, run),
        )?;
        Ok(
            json!({"created":created,"verified":verified,"reopened":reopened,"inconclusive":inconclusive}),
        )
    }

    fn issues(&self, args: &[&str]) -> Result<Value> {
        let db = &self.connection;
        let tx =
            rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA)?;
        tx.execute(
            "INSERT INTO issue_events(issue_id,action,run_id,status,owner)
             SELECT issue_id,'expired',run_id,'open',owner FROM issue_events e
             WHERE expires <= date('now') AND seq = (
                SELECT max(seq) FROM issue_events WHERE issue_id=e.issue_id)",
            [],
        )?;
        let output = match args {
            ["sync", run] => self.sync(run, 30)?,
            ["sync", run, "--sla-days", days] => self.sync(run, days.parse()?)?,
            ["list" | "notify", rest @ ..] => list(db, rest, args[0] == "notify")?,
            ["audit", id] => audit(db, id.parse()?)?,
            [
                op @ ("assign" | "start" | "exception" | "false-positive"),
                id,
                rest @ ..,
            ] => change(db, op, id, rest)?,
            _ => return Err(HELP.into()),
        };
        tx.commit()?;
        Ok(output)
    }
}

pub fn run(args: &[String]) -> std::result::Result<(), String> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(args.as_slice(), ["help" | "-h" | "--help"]) {
        println!("{HELP}");
        return Ok(());
    }
    let store = HistoryStore::open_in(&default_data_dir()?)?;
    let output = store.issues(&args).map_err(|e| e.to_string())?;
    println!("{output}");
    if args.first() == Some(&"notify") && output.as_array().is_some_and(|v| !v.is_empty()) {
        return Err("overdue issues".into());
    }
    Ok(())
}
