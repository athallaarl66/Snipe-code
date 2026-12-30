//! Full-screen offline front end over the CLI. Every action is one row of `ACTIONS`
//! and runs this executable as a child process, so the CLI stays the only
//! implementation of behavior and safety checks. `advisory refresh` is absent on
//! purpose: it sends data to the network.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, Read};
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ratatui::Frame;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Alignment, Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, List, ListItem, ListState, Padding, Paragraph, Wrap};
use serde_json::Value;

#[derive(Clone, Copy)]
enum Kind {
    /// Positional argument that must be filled.
    Arg,
    /// Positional argument that may be left empty.
    OptionalArg,
    /// `--flag value`, omitted when empty.
    Flag(&'static str),
    /// `--flag value` that must be filled.
    Required(&'static str),
    /// `--flag` added when set to "yes".
    Switch(&'static str),
    /// `--flag choice`, omitted on the empty choice.
    Pick(&'static str, &'static [&'static str]),
    /// One of several bare tokens, omitted on the empty choice.
    Token(&'static [&'static str]),
    /// Must be typed exactly before a destructive action runs. Never sent to the CLI.
    Guard(&'static str),
}

struct Field {
    label: &'static str,
    kind: Kind,
    initial: &'static str,
}

struct Action {
    group: &'static str,
    title: &'static str,
    command: &'static [&'static str],
    fields: &'static [Field],
    /// Needs the real terminal for prompts.
    interactive: bool,
}

const fn field(label: &'static str, kind: Kind, initial: &'static str) -> Field {
    Field {
        label,
        kind,
        initial,
    }
}
const fn action(
    group: &'static str,
    title: &'static str,
    command: &'static [&'static str],
    fields: &'static [Field],
) -> Action {
    Action {
        group,
        title,
        command,
        fields,
        interactive: false,
    }
}
const fn interactive(mut action: Action) -> Action {
    action.interactive = true;
    action
}

const PROJECT: Field = field("Project path", Kind::Arg, ".");
const SCAN_JSON: Field = field("Scan JSON file", Kind::Arg, "");
const RUN_ID: Field = field("Run ID", Kind::Arg, "");
const PROJECT_ID: Field = field("Project ID", Kind::Arg, "");
const ISSUE_ID: Field = field("Issue ID", Kind::Arg, "");
const PROJECT_FILTER: Field = field("Project ID", Kind::Flag("--project"), "");
const PROJECT_KEY: Field = field("Project key", Kind::Flag("--project-key"), "");
const UNTIL: Field = field("Until (YYYY-MM-DD)", Kind::Required("--until"), "");
const YES_NO: Kind = Kind::Switch("--save");
const AGENTS: &[&str] = &[
    "claude",
    "opencode",
    "codex",
    "hermes",
    "cursor",
    "github-copilot",
    "windsurf",
    "antigravity",
    "gemini-cli",
];

const ACTIONS: &[Action] = &[
    interactive(action(
        "Project",
        "New project wizard",
        &["new"],
        &[field("Preview only", Kind::Switch("--dry-run"), "")],
    )),
    action(
        "Project",
        "Analyze",
        &["analyze"],
        &[PROJECT, field("JSON", Kind::Switch("--json"), "")],
    ),
    action(
        "Project",
        "Inventory and SBOM",
        &["inventory"],
        &[
            PROJECT,
            field("Format", Kind::Token(&["--json", "--cyclonedx"]), "--json"),
        ],
    ),
    action(
        "Security",
        "Scan",
        &["scan"],
        &[
            PROJECT,
            field(
                "Gate",
                Kind::Pick("--gate", &["", "source", "dependencies", "all"]),
                "",
            ),
            field("Save to history", YES_NO, ""),
            field("Findings table", Kind::Switch("--json"), "yes"),
            field("Advisory snapshot", Kind::Flag("--snapshot"), ""),
            PROJECT_KEY,
        ],
    ),
    action(
        "Security",
        "Dashboard (HTML)",
        &["dashboard"],
        &[
            SCAN_JSON,
            field("New HTML file", Kind::Required("--output"), ""),
            field("Previous scan JSON", Kind::Flag("--previous"), ""),
        ],
    ),
    action(
        "Security",
        "Export report",
        &["export"],
        &[
            SCAN_JSON,
            field(
                "Format (md,pdf,docx,sarif)",
                Kind::Required("--format"),
                "md",
            ),
            field("Output directory", Kind::Required("--output"), ""),
        ],
    ),
    interactive(action(
        "Security",
        "Legacy audit (writes)",
        &["audit"],
        &[
            PROJECT,
            field("Formats", Kind::Flag("--export"), ""),
            field("JSON", Kind::Switch("--json"), ""),
        ],
    )),
    interactive(action(
        "Quality",
        "Verify (runs commands)",
        &["verify"],
        &[
            PROJECT,
            field(
                "Only gate",
                Kind::Pick(
                    "--only",
                    &[
                        "",
                        "install",
                        "lint",
                        "typecheck",
                        "test",
                        "build",
                        "security",
                    ],
                ),
                "",
            ),
            field("Skip install", Kind::Switch("--no-install"), ""),
            field("Dependency checks", Kind::Switch("--security"), ""),
            field(
                "Report format",
                Kind::Pick("--report", &["", "json", "junit", "md"]),
                "",
            ),
            field("Report file", Kind::Flag("--output"), ""),
            field("Overwrite report", Kind::Switch("--overwrite"), ""),
        ],
    )),
    action(
        "Quality",
        "Quality metrics gate",
        &["quality"],
        &[
            PROJECT,
            field("Config JSON", Kind::Required("--config"), ""),
            field("LCOV file", Kind::Flag("--coverage"), ""),
            field("Baseline scan JSON", Kind::Flag("--baseline"), ""),
            field("Base Git ref", Kind::Flag("--base-ref"), ""),
            field("Save to history", YES_NO, ""),
            field("JSON", Kind::Switch("--json"), ""),
            PROJECT_KEY,
        ],
    ),
    action(
        "Quality",
        "QA test plan",
        &["qa", "plan"],
        &[
            PROJECT,
            field("Requirements JSON", Kind::Required("--input"), ""),
            field("Export to new file", Kind::Flag("--export"), ""),
            field("Adapter", Kind::Pick("--adapter", &["", "postman-cli"]), ""),
        ],
    ),
    action("History", "List saved scans", &["history", "list"], &[]),
    action("History", "Show a scan", &["history", "show"], &[RUN_ID]),
    action(
        "History",
        "Export scan JSON",
        &["history", "export"],
        &[
            RUN_ID,
            field("New JSON file", Kind::Required("--output"), ""),
        ],
    ),
    action(
        "History",
        "Delete project: preview",
        &["history", "delete"],
        &[
            PROJECT_ID,
            field("Preview only", Kind::Switch("--dry-run"), "yes"),
        ],
    ),
    action(
        "History",
        "Delete project: confirm",
        &["history", "delete"],
        &[
            PROJECT_ID,
            field("Preview token", Kind::Required("--confirm"), ""),
            field("Type DELETE", Kind::Guard("DELETE"), ""),
        ],
    ),
    action(
        "Issues",
        "Sync a saved scan",
        &["issues", "sync"],
        &[RUN_ID, field("SLA days", Kind::Flag("--sla-days"), "30")],
    ),
    action(
        "Issues",
        "List issues",
        &["issues", "list"],
        &[
            PROJECT_FILTER,
            field(
                "Status",
                Kind::Pick(
                    "--status",
                    &[
                        "",
                        "open",
                        "in-progress",
                        "exception",
                        "false-positive",
                        "verified",
                    ],
                ),
                "",
            ),
            field("Overdue only", Kind::Switch("--overdue"), ""),
        ],
    ),
    action(
        "Issues",
        "Overdue check",
        &["issues", "notify"],
        &[PROJECT_FILTER],
    ),
    action(
        "Issues",
        "Assign owner",
        &["issues", "assign"],
        &[ISSUE_ID, field("Owner team slug", Kind::Arg, "")],
    ),
    action("Issues", "Start work", &["issues", "start"], &[ISSUE_ID]),
    action(
        "Issues",
        "Record exception",
        &["issues", "exception"],
        &[
            ISSUE_ID,
            UNTIL,
            field(
                "Reason",
                Kind::Pick(
                    "--reason",
                    &["accepted-risk", "compensating-control", "pending-upgrade"],
                ),
                "accepted-risk",
            ),
        ],
    ),
    action(
        "Issues",
        "Mark false positive",
        &["issues", "false-positive"],
        &[
            ISSUE_ID,
            UNTIL,
            field(
                "Reason",
                Kind::Pick(
                    "--reason",
                    &["test-fixture", "unreachable", "incorrect-match"],
                ),
                "test-fixture",
            ),
        ],
    ),
    action(
        "Issues",
        "Decision history",
        &["issues", "audit"],
        &[ISSUE_ID],
    ),
    action(
        "Help",
        "Install AI skills",
        &["skill"],
        &[
            field("Agent", Kind::Token(AGENTS), "claude"),
            field("Install", Kind::Switch("--install"), ""),
        ],
    ),
    action(
        "Help",
        "Help",
        &["help"],
        &[field("Command", Kind::OptionalArg, "")],
    ),
    action("Help", "FAQ", &["faq"], &[]),
    action("Help", "Version", &["version"], &[]),
];

/// Purpose and result place for each entry of `ACTIONS`, in the same order.
const ABOUT: [(&str, &str); ACTIONS.len()] = [
    ("Start a new project from a template.", "A new folder here."),
    ("Learn what a project is made of.", "Text below."),
    ("List the libraries a project uses.", "Text below."),
    ("Find security problems in the code.", "Table below."),
    (
        "Make a report to open in a browser.",
        "The HTML file you name.",
    ),
    ("Make a PDF, Word, Markdown or SARIF.", "Folder you name."),
    ("Old scan. Writes into your project.", "Project folder."),
    ("Run your tests and build. Asks first.", "Terminal."),
    ("Check code against your own limits.", "Text below."),
    ("Draft test cases from requirements.", "Text or new file."),
    ("See the scans you saved.", "Table below."),
    ("Open one saved scan.", "Table below."),
    ("Needed before Dashboard or Export.", "JSON file."),
    ("See what deleting would remove.", "Text below."),
    ("Delete saved scans for good.", "Text below."),
    ("Turn findings into a to-do list.", "List issues."),
    ("See what still needs fixing.", "Table below."),
    ("See what is past its deadline.", "Table or text below."),
    ("Say which team fixes an issue.", "List issues."),
    ("Mark that someone is fixing it.", "List issues."),
    ("Accept a risk until a date.", "Decision history."),
    ("Dismiss a wrong finding for a while.", "Decision history."),
    ("See who decided what, and when.", "Text or table below."),
    ("Teach your AI agent this tool.", "Agent skill folder."),
    ("Command reference.", "Text below."),
    ("Common questions.", "Text below."),
    ("Installed version.", "Text below."),
];

fn build_args(action: &Action, values: &[String]) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = action.command.iter().map(|s| s.to_string()).collect();
    for (field, raw) in action.fields.iter().zip(values) {
        // Drag-and-drop paths arrive quoted.
        let value = raw.trim().trim_matches('"');
        let missing = || Err(format!("{} is required.", field.label));
        match field.kind {
            Kind::Arg if value.is_empty() => return missing(),
            Kind::Arg => args.push(value.into()),
            Kind::OptionalArg | Kind::Token(_) if !value.is_empty() => args.push(value.into()),
            Kind::Required(_) if value.is_empty() => return missing(),
            Kind::Flag(flag) | Kind::Required(flag) | Kind::Pick(flag, _) if !value.is_empty() => {
                args.extend([flag.into(), value.into()]);
            }
            Kind::Switch(flag) if value == "yes" => args.push(flag.into()),
            Kind::Guard(word) if value != word => {
                return Err(format!("Type {word} to confirm."));
            }
            _ => {}
        }
    }
    Ok(args)
}

/// Field labels whose values carry over to other forms.
const SHARED: &[&str] = &[
    "Project path",
    "Run ID",
    "Project ID",
    "Issue ID",
    "Scan JSON file",
    "Preview token",
];

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Menu,
    Form,
    Output,
}

struct Row {
    title: String,
    detail: String,
    /// Values remembered when the row is picked with Enter.
    values: Vec<(&'static str, String)>,
}

/// Screen areas of the last frame, so the mouse can find what it points at.
#[derive(Clone, Copy, Default)]
struct Hit {
    menu: Rect,
    menu_offset: usize,
    form: Rect,
    fields: Rect,
    skip: usize,
    run: Rect,
    output: Rect,
    table: Rect,
    table_offset: usize,
}

/// A captured command still working in the background.
struct Running {
    child: Child,
    args: Vec<String>,
    out: JoinHandle<Vec<u8>>,
    err: JoinHandle<Vec<u8>>,
    since: Instant,
}

fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        // A broken pipe leaves what was read so far.
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

struct App {
    selected: usize,
    focus: Focus,
    field: usize,
    values: Vec<String>,
    memory: HashMap<&'static str, String>,
    status: String,
    /// Exit code of the last command, shown as a badge.
    code: Option<i32>,
    text: String,
    rows: Vec<Row>,
    row: usize,
    scroll: usize,
    /// Text typed after `/` to narrow the action list.
    filter: Option<String>,
    running: Option<Running>,
    hit: Cell<Hit>,
    /// Scroll position of the guide while it is open.
    guide: Option<usize>,
}

fn printable(text: &str) -> String {
    console::strip_ansi_codes(text)
        .replace('\t', "    ")
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

/// Heuristic findings, SAST candidates and vulnerable packages of a scan, or the
/// records of any other list.
fn gather(json: &Value) -> Vec<Value> {
    if let Some(items) = json.as_array().or_else(|| json["packages"].as_array()) {
        return items.clone();
    }
    let result = &json["result"];
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let mut items = list(&result["findings"]);
    for report in list(&result["sast"]) {
        items.extend(list(&report["findings"]));
    }
    items.extend(
        list(&result["sca"]["packages"])
            .into_iter()
            .filter(|package| !package["advisory_id"].is_null()),
    );
    items
}

/// Gate and coverage facts a findings table cannot show.
fn coverage(stdout: &str) -> String {
    let Ok(json) = serde_json::from_str::<Value>(stdout) else {
        return String::new();
    };
    let result = &json["result"];
    let mut notes = Vec::new();
    if let Some(state) = result["security_gate"]["state"].as_str() {
        notes.push(format!("gate: {state}"));
    }
    if let Some(state) = result["sca"]["status"].as_str() {
        notes.push(format!("dependencies: {state}"));
    }
    let skipped = result["sast"].as_array().map_or(0, |reports| {
        reports
            .iter()
            .filter(|r| !matches!(r["status"].as_str(), Some("evaluated" | "not_applicable")))
            .count()
    });
    if skipped > 0 {
        notes.push(format!("{skipped} file(s) not analyzed by SAST"));
    }
    notes.join(", ")
}

/// Plain words for output that would otherwise be blank or bare JSON.
fn explain(args: &[String], stdout: &str) -> Option<String> {
    let json = serde_json::from_str::<Value>(stdout).ok();
    let is = |first: &str, second: &str| {
        args.first().is_some_and(|a| a == first) && args.get(1).is_some_and(|a| a == second)
    };
    let nothing = json.as_ref().is_some_and(|json| gather(json).is_empty());
    let text = if is("history", "list") && stdout.trim().is_empty() {
        "No saved scans yet.\n\nRun Scan with Save to history turned on."
    } else if is("issues", "list") && nothing {
        "No issues match.\n\nRun Sync a saved scan first, or clear the filters."
    } else if is("issues", "notify") && nothing {
        "Nothing is overdue."
    } else if is("issues", "audit") && nothing {
        "No decisions recorded for this issue yet."
    } else if args.first().is_some_and(|a| a == "inventory") && nothing {
        "No packages found.\n\nInventory reads composer.lock, Cargo.lock, go.mod and \
         package-lock.json version 3 in the project folder."
    } else if nothing
        && json
            .as_ref()
            .is_some_and(|json| json["result"]["findings"].is_array())
    {
        "No findings from the rules that ran.\n\nThis does not prove the project is safe: \
         many languages and problems are not checked."
    } else {
        return args
            .first()
            .filter(|command| *command == "issues")
            .and(json.as_ref())
            .and_then(saved);
    };
    Some(text.into())
}

/// Confirmation for a command that changed an issue.
fn saved(json: &Value) -> Option<String> {
    if let Some(created) = json["created"].as_u64() {
        return Some(format!(
            "Sync finished.\n\nNew issues: {created}\nReopened: {}\nVerified as fixed: {}\n\
             Could not be compared: {}\n\nRun List issues to see them.",
            scalar(&json["reopened"]),
            scalar(&json["verified"]),
            scalar(&json["inconclusive"]),
        ));
    }
    let id = json["id"].as_u64()?;
    Some(format!(
        "Saved issue #{id}.\n\nStatus: {}\nSeverity: {}\nOwner: {}\nDue: {}\nExpires: {}",
        scalar(&json["status"]),
        scalar(&json["severity"]),
        scalar(&json["owner"]),
        scalar(&json["due"]),
        scalar(&json["expires"]),
    ))
}

/// The next step after a failed command.
fn advice(code: &str, error: &str) -> &'static str {
    let error = error.to_lowercase();
    if error.contains("does not exist")
        || error.contains("not found")
        || error.contains("os error 2")
    {
        "Check the path or name in the form above, then press Enter again."
    } else if error.contains("unknown project") || error.contains("unknown issue") {
        "Copy the ID by pressing Enter on a row in List saved scans or List issues."
    } else if error.contains("already exists") {
        "Choose a new file name in the form above."
    } else if code == "4" {
        "Some checks could not be completed, so this is not a pass."
    } else {
        "Change the values in the form above and press Enter again. Press ? for the guide."
    }
}

/// Breaks at spaces where possible, so words stay whole.
fn wrap(line: &str, width: usize) -> Vec<String> {
    let mut chars: Vec<char> = line.chars().collect();
    let mut parts = Vec::new();
    while chars.len() > width {
        let cut = chars[..=width]
            .iter()
            .rposition(|c| *c == ' ')
            .filter(|at| *at > width / 2)
            .map_or(width, |at| at + 1);
        parts.push(chars.drain(..cut).collect());
    }
    parts.push(chars.into_iter().collect());
    parts
}

/// Findings, issues and saved runs become a browsable table; other output stays text.
fn table(args: &[String], stdout: &str) -> Vec<Row> {
    if args.starts_with(&["history".into(), "list".into()]) {
        return stdout
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let (run, at, project) = (parts.next()?, parts.next()?, parts.next()?);
                Some(Row {
                    title: format!("{at}  {run}"),
                    detail: format!("Run ID: {run}\nProject ID: {project}\nScanned: {at}"),
                    values: vec![("Run ID", run.into()), ("Project ID", project.into())],
                })
            })
            .collect();
    }
    let Ok(json) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let items = gather(&json);
    items
        .iter()
        .filter_map(Value::as_object)
        .map(|item| {
            let get = |key: &str| item.get(key).map(scalar);
            let title = if let Some(name) = get("name") {
                format!(
                    "{name}  {}  {}",
                    get("version").unwrap_or_default(),
                    get("ecosystem").unwrap_or_default()
                )
            } else if let Some(done) = get("action") {
                let detail = [get("owner"), get("reason")]
                    .into_iter()
                    .flatten()
                    .filter(|value| value != "-")
                    .collect::<Vec<_>>()
                    .join("  ");
                format!("{}  {done:16} {detail}", get("at_utc").unwrap_or_default())
            } else if let Some(severity) = get("severity") {
                let place = get("file").map_or_else(String::new, |file| {
                    format!("{file}:{}", get("line").unwrap_or_default())
                });
                let lead = get("id").map_or_else(String::new, |id| format!("#{id} "));
                let label = get("category")
                    .or_else(|| get("rule_id").map(|rule| format!("SAST {rule}")))
                    .or_else(|| get("package").map(|name| format!("Dependency {name}")))
                    .or_else(|| get("status"));
                format!(
                    "{lead}{severity:6}  {:16}  {place}",
                    label.unwrap_or_default()
                )
            } else {
                item.values().map(scalar).collect::<Vec<_>>().join("  ")
            };
            let mut values = Vec::new();
            for (label, key) in [("Issue ID", "id"), ("Project ID", "project_id")] {
                if let Some(value) = get(key) {
                    values.push((label, value));
                }
            }
            Row {
                title: printable(&title),
                detail: printable(
                    &item
                        .iter()
                        .map(|(key, value)| format!("{key}: {}", scalar(value)))
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                values,
            }
        })
        .collect()
}

impl App {
    fn new() -> Self {
        let mut app = Self {
            selected: 0,
            focus: Focus::Menu,
            field: 0,
            values: Vec::new(),
            memory: HashMap::new(),
            status: String::new(),
            code: None,
            text: "Choose an action on the left and press Enter. Press ? for the guide.\n\n\
                   First time here?\n\
                   1. Analyze, to see what the project is made of.\n\
                   2. Scan, with Save to history turned on.\n\
                   3. List saved scans, then Sync a saved scan to track issues.\n\n\
                   A clean result is never proof of safety: unknown and incomplete mean \
                   not evaluated."
                .into(),
            rows: Vec::new(),
            row: 0,
            scroll: 0,
            filter: None,
            running: None,
            hit: Cell::default(),
            guide: None,
        };
        app.load_form();
        app
    }

    fn action(&self) -> &'static Action {
        &ACTIONS[self.selected]
    }

    fn load_form(&mut self) {
        self.field = 0;
        self.values = self
            .action()
            .fields
            .iter()
            .map(|field| {
                self.memory
                    .get(field.label)
                    .cloned()
                    .unwrap_or_else(|| field.initial.into())
            })
            .collect();
    }

    fn cycle(&mut self, step: isize) {
        let options: &[&str] = match self.action().fields[self.field].kind {
            Kind::Switch(_) => &["", "yes"],
            Kind::Pick(_, options) => options,
            Kind::Token(options) => options,
            _ => return,
        };
        let at = options
            .iter()
            .position(|option| *option == self.values[self.field])
            .unwrap_or(0);
        let next = (at as isize + step).rem_euclid(options.len() as isize);
        self.values[self.field] = options[next as usize].into();
    }

    fn typed(&self) -> bool {
        matches!(
            self.action().fields.get(self.field).map(|f| f.kind),
            Some(
                Kind::Arg | Kind::OptionalArg | Kind::Flag(_) | Kind::Required(_) | Kind::Guard(_)
            )
        )
    }

    fn finish(&mut self, args: &[String], code: Option<i32>, stdout: &str, stderr: &str) {
        self.code = code;
        let code = code.map_or_else(|| "unknown".to_string(), |code| code.to_string());
        self.status = format!("Exit code {code}: snipe-code {}", args.join(" "));
        self.rows = table(args, stdout);
        self.row = 0;
        self.scroll = 0;
        self.text = printable(&format!("{stderr}{stdout}"));
        if let Some(plain) = explain(args, stdout) {
            self.text = printable(&format!("{stderr}{plain}"));
        }
        let notes = coverage(stdout);
        if !notes.is_empty() {
            self.status = format!("{} | {notes}", self.status);
        }
        if code == "0" {
            for (field, value) in self.action().fields.iter().zip(&self.values) {
                if SHARED.contains(&field.label) && !value.is_empty() {
                    self.memory.insert(field.label, value.clone());
                }
            }
        }
        // The exported file is what Dashboard and Export report read next.
        let exported = args.starts_with(&["history".into(), "export".into()]);
        if let Some(path) = args.last().filter(|_| exported && code == "0") {
            self.memory.insert("Scan JSON file", path.clone());
        }
        // The delete preview prints the token the confirm action needs.
        if let Some(token) = stdout
            .split_once("--confirm ")
            .and_then(|(_, rest)| rest.split_whitespace().next())
        {
            self.memory.insert("Preview token", token.into());
        }
        self.focus = Focus::Output;
        // Overdue issues make the check exit 3, which is a finding and not a failure.
        if args.get(1).is_some_and(|a| a == "notify") && !self.rows.is_empty() {
            self.code = Some(1);
        }
        // Stay on the form after a failure, so the value can be fixed right away.
        if code != "0" && self.rows.is_empty() && !self.action().interactive {
            self.text = format!("{}\n\n{}", self.text.trim_end(), advice(&code, stderr));
            if !self.action().fields.is_empty() {
                self.focus = Focus::Form;
            }
        }
    }

    /// Returns false when the user quits.
    fn key(&mut self, key: KeyEvent, terminal: &mut ratatui::DefaultTerminal) -> io::Result<bool> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Ok(false);
        }
        if let Some(top) = self.guide {
            self.guide = match key.code {
                KeyCode::Esc | KeyCode::Char('?' | 'q') | KeyCode::F(1) => None,
                KeyCode::Up => Some(top.saturating_sub(1)),
                KeyCode::Down => Some(top + 1),
                KeyCode::PageUp => Some(top.saturating_sub(10)),
                KeyCode::PageDown => Some(top + 10),
                _ => Some(top),
            };
            return Ok(true);
        }
        if matches!(key.code, KeyCode::Char('?') | KeyCode::F(1)) {
            self.guide = Some(0);
            return Ok(true);
        }
        if self.running.is_some() {
            if key.code == KeyCode::Esc {
                self.cancel();
            }
            return Ok(true);
        }
        if self.focus == Focus::Menu && self.filter.is_some() {
            match key.code {
                KeyCode::Char(c) => return Ok(self.search(|text| text.push(c))),
                KeyCode::Backspace => {
                    return Ok(self.search(|text| {
                        text.pop();
                    }));
                }
                KeyCode::Esc => {
                    self.filter = None;
                    return Ok(true);
                }
                _ => {}
            }
        }
        match (self.focus, key.code) {
            // Esc only steps back, so pressing it once too often never closes the app.
            (Focus::Menu, KeyCode::Char('q')) => return Ok(false),
            (Focus::Menu, KeyCode::Char('/')) => self.filter = Some(String::new()),
            (Focus::Menu, KeyCode::Up) => self.step(-1),
            (Focus::Menu, KeyCode::Down) => self.step(1),
            (Focus::Menu, KeyCode::Enter | KeyCode::Right) => {
                self.filter = None;
                self.load_form();
                if self.action().fields.is_empty() {
                    self.run(terminal)?;
                } else {
                    self.focus = Focus::Form;
                }
            }
            (Focus::Menu, KeyCode::Tab) => self.focus = Focus::Output,
            (Focus::Form | Focus::Output, KeyCode::Esc) => self.focus = Focus::Menu,
            (Focus::Form, KeyCode::Up | KeyCode::BackTab) => {
                self.field = self.field.saturating_sub(1);
            }
            (Focus::Form, KeyCode::Down | KeyCode::Tab) => {
                self.field = (self.field + 1).min(self.action().fields.len() - 1);
            }
            (Focus::Form, KeyCode::Left) => self.cycle(-1),
            (Focus::Form, KeyCode::Right) => self.cycle(1),
            (Focus::Form, KeyCode::Char(' ')) if !self.typed() => self.cycle(1),
            (Focus::Form, KeyCode::Char('u'))
                if key.modifiers.contains(KeyModifiers::CONTROL) && self.typed() =>
            {
                self.values[self.field].clear();
            }
            (Focus::Form, KeyCode::Char(c)) if self.typed() => self.values[self.field].push(c),
            (Focus::Form, KeyCode::Backspace) if self.typed() => {
                self.values[self.field].pop();
            }
            (Focus::Form, KeyCode::Enter) => self.run(terminal)?,
            (Focus::Output, KeyCode::Tab) => self.focus = Focus::Menu,
            (Focus::Output, KeyCode::Up) => self.move_output(-1),
            (Focus::Output, KeyCode::Down) => self.move_output(1),
            (Focus::Output, KeyCode::PageUp) => self.scroll = self.scroll.saturating_sub(10),
            (Focus::Output, KeyCode::PageDown) => self.scroll += 10,
            (Focus::Output, KeyCode::Enter) => self.pick_row(),
            _ => {}
        }
        Ok(true)
    }

    fn pick_row(&mut self) {
        if let Some(row) = self.rows.get(self.row) {
            self.memory.extend(row.values.iter().cloned());
            self.code = None;
            self.status = "Row values copied into the matching form fields.".into();
            self.focus = Focus::Menu;
            self.load_form();
        }
    }

    /// Indexes of the actions that match the search text.
    fn matches(&self) -> Vec<usize> {
        let wanted = self.filter.as_deref().unwrap_or_default().to_lowercase();
        ACTIONS
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                format!("{} {} {}", a.group, a.title, a.command.join(" "))
                    .to_lowercase()
                    .contains(&wanted)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.load_form();
    }

    fn step(&mut self, step: isize) {
        let found = self.matches();
        if found.is_empty() {
            return;
        }
        let at = found
            .iter()
            .position(|index| *index == self.selected)
            .unwrap_or(0);
        let next = (at as isize + step).rem_euclid(found.len() as isize);
        self.select(found[next as usize]);
    }

    /// Edits the search text and jumps to the first match. Always keeps running.
    fn search(&mut self, edit: impl FnOnce(&mut String)) -> bool {
        if let Some(text) = &mut self.filter {
            edit(text);
        }
        let found = self.matches();
        match found.first() {
            Some(&first) if !found.contains(&self.selected) => self.select(first),
            _ => {}
        }
        true
    }

    /// Returns true when the click asks for the selected action to run.
    fn mouse(&mut self, event: MouseEvent) -> bool {
        if let Some(top) = self.guide {
            self.guide = match event.kind {
                MouseEventKind::ScrollUp => Some(top.saturating_sub(3)),
                MouseEventKind::ScrollDown => Some(top + 3),
                MouseEventKind::Down(_) => None,
                _ => Some(top),
            };
            return false;
        }
        if self.running.is_some() {
            return false;
        }
        let hit = self.hit.get();
        let at = Position::new(event.column, event.row);
        match event.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let step = if event.kind == MouseEventKind::ScrollUp {
                    -1
                } else {
                    1
                };
                if hit.menu.contains(at) {
                    self.step(step);
                } else if hit.table.contains(at) {
                    self.move_output(step);
                } else if hit.output.contains(at) {
                    self.scroll = self.scroll.saturating_add_signed(step * 3);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if hit.menu.contains(at) {
                    let line = usize::from(event.row - hit.menu.y) + hit.menu_offset;
                    if let Some(Some(index)) = self.menu_lines().get(line) {
                        let again = *index == self.selected;
                        self.select(*index);
                        self.filter = None;
                        if self.action().fields.is_empty() {
                            self.focus = Focus::Menu;
                            return again;
                        }
                        self.focus = Focus::Form;
                    }
                } else if hit.run.contains(at) {
                    self.focus = Focus::Form;
                    return true;
                } else if hit.fields.contains(at) {
                    let index = usize::from(event.row - hit.fields.y) + hit.skip;
                    if index < self.action().fields.len() {
                        self.focus = Focus::Form;
                        self.field = index;
                        if !self.typed() {
                            self.cycle(1);
                        }
                    }
                } else if hit.form.contains(at) {
                    self.focus = Focus::Form;
                } else if hit.table.contains(at) {
                    let index = usize::from(event.row - hit.table.y) + hit.table_offset;
                    if index < self.rows.len() {
                        if self.focus == Focus::Output && index == self.row {
                            self.pick_row();
                        } else {
                            self.focus = Focus::Output;
                            self.row = index;
                            self.scroll = 0;
                        }
                    }
                } else if hit.output.contains(at) {
                    self.focus = Focus::Output;
                }
            }
            _ => {}
        }
        false
    }

    /// The action list as shown: `None` is a group heading.
    fn menu_lines(&self) -> Vec<Option<usize>> {
        let mut lines = Vec::new();
        let mut group = "";
        for index in self.matches() {
            if ACTIONS[index].group != group {
                group = ACTIONS[index].group;
                lines.push(None);
            }
            lines.push(Some(index));
        }
        lines
    }

    /// Collects a finished background command.
    fn poll(&mut self) -> io::Result<()> {
        let Some(running) = &mut self.running else {
            return Ok(());
        };
        let Some(status) = running.child.try_wait()? else {
            return Ok(());
        };
        let Some(done) = self.running.take() else {
            return Ok(());
        };
        let out = done.out.join().unwrap_or_default();
        let err = done.err.join().unwrap_or_default();
        self.finish(
            &done.args,
            status.code(),
            &String::from_utf8_lossy(&out),
            &String::from_utf8_lossy(&err),
        );
        Ok(())
    }

    fn cancel(&mut self) {
        if let Some(mut running) = self.running.take() {
            // It may already have exited, which is fine.
            let _ = running.child.kill();
            let _ = running.child.wait();
            self.status = format!(
                "Cancelled: snipe-code {}. Partial output may exist.",
                running.args.join(" ")
            );
        }
    }

    fn move_output(&mut self, step: isize) {
        if self.rows.is_empty() {
            self.scroll = self.scroll.saturating_add_signed(step);
        } else {
            self.row = self
                .row
                .saturating_add_signed(step)
                .min(self.rows.len() - 1);
            self.scroll = 0;
        }
    }

    fn run(&mut self, terminal: &mut ratatui::DefaultTerminal) -> io::Result<()> {
        let args = match build_args(self.action(), &self.values) {
            Ok(args) => args,
            Err(message) => {
                self.code = None;
                self.status = message;
                return Ok(());
            }
        };
        let exe = std::env::current_exe()?;
        if self.action().interactive {
            // Hand the terminal to the command so its own prompts and approvals work.
            execute!(io::stdout(), DisableMouseCapture)?;
            ratatui::restore();
            println!("Running: snipe-code {}", args.join(" "));
            let status = Command::new(exe).args(&args).status();
            println!("\nPress Enter to return to the menu.");
            io::stdin().read_line(&mut String::new())?;
            *terminal = ratatui::init();
            execute!(io::stdout(), EnableMouseCapture)?;
            terminal.clear()?;
            let code = status?.code();
            self.finish(&args, code, "", "Output was shown in the terminal.");
        } else {
            self.code = None;
            self.status = format!("Running: snipe-code {}", args.join(" "));
            let mut child = Command::new(exe)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
                return Err(io::Error::other("command output was not captured"));
            };
            self.running = Some(Running {
                child,
                args,
                out: drain(out),
                err: drain(err),
                since: Instant::now(),
            });
        }
        Ok(())
    }

    fn draw(&self, frame: &mut Frame) {
        let [header, body, status, hint] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let menu_width = if body.width >= 100 { 34 } else { 30 };
        let [menu, right] =
            Layout::horizontal([Constraint::Length(menu_width), Constraint::Min(20)]).areas(body);
        // Description and command preview are dropped first when the window is short.
        let roomy = right.height >= 18;
        let extra = if roomy { 7 } else { 2 };
        let form_height =
            (self.action().fields.len() as u16 + extra).min((right.height * 2 / 3).max(4));
        let [form, output] =
            Layout::vertical([Constraint::Length(form_height), Constraint::Min(3)]).areas(right);

        self.draw_header(frame, header);
        if let Some(top) = self.guide {
            let area = body.union(status);
            let block = panel().border_style(accent()).title(Span::styled(
                " Guide ",
                accent().add_modifier(Modifier::BOLD),
            ));
            let inner = block.inner(area);
            let width = usize::from(inner.width).max(1);
            let lines: Vec<Line> = GUIDE
                .lines()
                .flat_map(|line| {
                    let heading = !line.is_empty() && !line.starts_with(' ');
                    wrap(line, width).into_iter().map(move |part| {
                        if heading {
                            Line::from(Span::styled(part, accent().add_modifier(Modifier::BOLD)))
                        } else {
                            Line::from(part)
                        }
                    })
                })
                .collect();
            let last = lines.len().saturating_sub(usize::from(inner.height));
            let visible: Vec<Line> = lines.into_iter().skip(top.min(last)).collect();
            frame.render_widget(Paragraph::new(visible).block(block), area);
            let keys = Span::styled(" Up/Down scroll | Esc close", dim());
            frame.render_widget(Paragraph::new(keys), hint);
            return;
        }
        self.draw_menu(frame, menu);
        self.draw_form(frame, form, roomy);
        self.draw_output(frame, output);

        let mut line = Vec::new();
        if let Some(running) = &self.running {
            const SPIN: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            let spent = running.since.elapsed();
            let frame_index = (spent.as_millis() / 100) as usize % SPIN.len();
            line.push(Span::styled(
                format!(" {} {}s  Esc cancels ", SPIN[frame_index], spent.as_secs()),
                badge(ACCENT),
            ));
            line.push(Span::raw(" "));
        }
        if let Some(code) = self.code {
            let (word, color) = outcome(code);
            line.push(Span::styled(format!(" {word} "), badge(color)));
            line.push(Span::raw(" "));
        }
        line.push(Span::raw(printable(&self.status)));
        frame.render_widget(Paragraph::new(Line::from(line)), status);
        frame.render_widget(Paragraph::new(self.hints()), hint);
    }

    fn draw_header(&self, frame: &mut Frame, area: Rect) {
        let title = Line::from(vec![
            Span::styled(" SNIPE-CODE ", badge(ACCENT)),
            Span::styled(concat!(" v", env!("CARGO_PKG_VERSION")), dim()),
        ]);
        frame.render_widget(Paragraph::new(title), area);
        let place = std::env::current_dir()
            .map(|dir| printable(&dir.display().to_string()))
            .unwrap_or_default();
        let note = format!("offline  {place} ");
        // Skip the location rather than overwrite the title in narrow windows.
        if note.chars().count() + 22 <= usize::from(area.width) {
            frame.render_widget(
                Paragraph::new(Span::styled(note, dim())).alignment(Alignment::Right),
                area,
            );
        }
    }

    fn draw_menu(&self, frame: &mut Frame, area: Rect) {
        let lines = self.menu_lines();
        let selected = lines.iter().position(|line| *line == Some(self.selected));
        let items: Vec<ListItem> = lines
            .iter()
            .enumerate()
            .map(|(at, line)| match line {
                Some(index) => ListItem::new(format!("  {}", ACTIONS[*index].title)),
                None => {
                    let group = lines
                        .get(at + 1)
                        .copied()
                        .flatten()
                        .map_or("", |index| ACTIONS[index].group);
                    ListItem::new(Span::styled(
                        group.to_uppercase(),
                        Style::new().fg(tint(group)).add_modifier(Modifier::BOLD),
                    ))
                }
            })
            .collect();
        let title = match &self.filter {
            Some(text) => format!("Search: {text}█"),
            None => "Actions".into(),
        };
        let block = self.block(&title, Focus::Menu);
        let inner = block.inner(area);
        // Keep the first group heading on screen when the list scrolls back up.
        let offset = (selected == Some(1)).then_some(0);
        let shown = list(
            frame,
            area,
            block,
            items,
            selected,
            (self.focus == Focus::Menu, tint(self.action().group)),
            offset,
        );
        let mut hit = self.hit.get();
        hit.menu = inner;
        hit.menu_offset = shown;
        self.hit.set(hit);

        // Say what is below the fold, or whole groups look missing.
        let below = shown + usize::from(inner.height);
        if below < lines.len() {
            let groups: Vec<&str> = lines[below..]
                .iter()
                .flatten()
                .map(|index| ACTIONS[*index].group)
                .fold(Vec::new(), |mut groups, group| {
                    if !groups.contains(&group) {
                        groups.push(group);
                    }
                    groups
                });
            // Only whole groups that start below, unless none does.
            let new: Vec<&str> = groups
                .iter()
                .copied()
                .filter(|group| {
                    !lines[shown..below]
                        .iter()
                        .flatten()
                        .any(|index| ACTIONS[*index].group == *group)
                })
                .collect();
            let named = if new.is_empty() { groups } else { new };
            let note = Rect {
                x: area.x + 2,
                y: area.bottom().saturating_sub(1),
                width: area.width.saturating_sub(4),
                height: 1,
            };
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!(" more: {} ", named.join(", ")),
                    accent(),
                )),
                note,
            );
        }
    }

    fn draw_form(&self, frame: &mut Frame, area: Rect, roomy: bool) {
        let action = self.action();
        let block = self.block(action.title, Focus::Form);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let [about, fields, preview] = Layout::vertical([
            Constraint::Length(if roomy { 3 } else { 0 }),
            Constraint::Min(0),
            Constraint::Length(if roomy { 2 } else { 1 }),
        ])
        .areas(inner);
        let button = Rect {
            y: preview.bottom().saturating_sub(1),
            height: preview.height.min(1),
            width: preview.width.min(7),
            ..preview
        };
        let mut hit = self.hit.get();
        (hit.form, hit.fields, hit.run, hit.skip) = (area, fields, button, 0);

        let (purpose, result) = ABOUT[self.selected];
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(purpose),
                Line::from(vec![
                    Span::styled("Result: ", accent()),
                    Span::styled(result, dim()),
                ]),
            ]),
            about,
        );

        let width = action
            .fields
            .iter()
            .map(|field| field.label.len())
            .max()
            .unwrap_or(0);
        let lines: Vec<Line> = action
            .fields
            .iter()
            .zip(&self.values)
            .enumerate()
            .map(|(index, (field, value))| {
                let active = self.focus == Focus::Form && index == self.field;
                let mut spans = vec![
                    Span::styled(if active { "› " } else { "  " }, accent()),
                    Span::styled(
                        format!("{:width$}  ", field.label),
                        if active {
                            accent().add_modifier(Modifier::BOLD)
                        } else {
                            Style::new()
                        },
                    ),
                ];
                match field.kind {
                    Kind::Switch(_) if value.is_empty() => {
                        spans.push(Span::styled("[ ] no", dim()));
                    }
                    Kind::Switch(_) => spans.push(Span::styled("[x] yes", accent())),
                    Kind::Pick(..) | Kind::Token(_) => {
                        let shown = if value.is_empty() { "none" } else { value };
                        spans.push(Span::styled("‹ ", dim()));
                        spans.push(Span::raw(shown.to_string()));
                        spans.push(Span::styled(" ›", dim()));
                    }
                    _ => {
                        spans.push(Span::raw(value.clone()));
                        if active {
                            spans.push(Span::styled("█", accent()));
                        }
                        if value.is_empty() {
                            let need = match field.kind {
                                Kind::Arg | Kind::Required(_) => "required",
                                Kind::Guard(_) => "type it to confirm",
                                _ => "optional",
                            };
                            spans.push(Span::styled(need, dim()));
                        }
                    }
                }
                Line::from(spans)
            })
            .collect();
        if lines.is_empty() {
            self.hit.set(hit);
            frame.render_widget(Paragraph::new("  Press Enter to run."), fields);
        } else {
            let visible = usize::from(fields.height);
            let skip = (self.field + 1).saturating_sub(visible);
            hit.skip = skip;
            self.hit.set(hit);
            frame.render_widget(Paragraph::new(lines).scroll((skip as u16, 0)), fields);
        }

        let color = tint(action.group);
        let command = match build_args(action, &self.values) {
            Ok(args) => Line::from(vec![
                Span::styled("  Run > ", badge(color)),
                Span::styled("  $ ", dim()),
                Span::raw(printable(&format!("snipe-code {}", quoted(&args)))),
            ]),
            Err(message) => Line::from(vec![
                Span::styled("  Run > ", dim().add_modifier(Modifier::REVERSED)),
                Span::raw("  "),
                Span::styled(message, Style::new().fg(Color::Yellow)),
            ]),
        };
        // A command too long for one row takes the blank row above it as well.
        if command.width() > usize::from(preview.width) {
            let mut hit = self.hit.get();
            hit.run.y = preview.y;
            self.hit.set(hit);
            frame.render_widget(Paragraph::new(command).wrap(Wrap { trim: false }), preview);
        } else {
            let mut content = vec![Line::default(); usize::from(preview.height.saturating_sub(1))];
            content.push(command);
            frame.render_widget(Paragraph::new(content), preview);
        }
    }

    fn draw_output(&self, frame: &mut Frame, area: Rect) {
        let mut hit = self.hit.get();
        (hit.output, hit.table) = (area, Rect::default());
        if self.rows.is_empty() {
            self.hit.set(hit);
            let block = self.block("Output", Focus::Output);
            let inner = block.inner(area);
            if self.status.is_empty() && inner.width >= 44 && inner.height >= 16 {
                frame.render_widget(block, area);
                let [logo, text] =
                    Layout::vertical([Constraint::Length(7), Constraint::Min(0)]).areas(inner);
                let art: Vec<Line> = LOGO
                    .lines()
                    .map(|line| Line::from(Span::styled(line, accent())))
                    .collect();
                frame.render_widget(Paragraph::new(art), logo);
                self.draw_text(frame, text, Block::new(), &self.text, false);
            } else {
                self.draw_text(frame, area, block, &self.text, false);
            }
            return;
        }
        let [table, detail] =
            Layout::vertical([Constraint::Percentage(55), Constraint::Min(3)]).areas(area);
        let title = format!("Results {}/{}", self.row + 1, self.rows.len());
        let mut counts = Vec::new();
        for (word, color) in SEVERITIES {
            let count = self
                .rows
                .iter()
                .filter(|row| row.title.contains(word))
                .count();
            if count > 0 {
                counts.push(Span::styled(format!(" {word} {count} "), badge(color)));
                counts.push(Span::raw(" "));
            }
        }
        let items = self
            .rows
            .iter()
            .map(|row| ListItem::new(highlight(row.title.clone())))
            .collect();
        let block = self
            .block(&title, Focus::Output)
            .title(Line::from(counts).right_aligned());
        hit.table = block.inner(table);
        hit.table_offset = list(
            frame,
            table,
            block,
            items,
            Some(self.row),
            (self.focus == Focus::Output, ACCENT),
            None,
        );
        self.hit.set(hit);
        self.draw_text(
            frame,
            detail,
            panel().title(" Detail (PgUp/PgDn) "),
            &self.rows[self.row].detail,
            true,
        );
    }

    fn hints(&self) -> Line<'static> {
        let keys = match self.focus {
            Focus::Menu => "Up/Down choose | Enter open | / search | ? guide | Tab output | q quit",
            Focus::Form => "Up/Down field | Left/Right change | Enter run | Esc back | ? guide",
            Focus::Output if self.rows.is_empty() => "Up/Down scroll | Esc menu | ? guide",
            Focus::Output => "Up/Down move | Enter pick row | Esc menu | ? guide",
        };
        let mut spans = vec![Span::raw(" ")];
        for (index, part) in keys.split(" | ").enumerate() {
            if index > 0 {
                spans.push(Span::styled(" | ", dim()));
            }
            let (key, what) = part.split_once(' ').unwrap_or((part, ""));
            spans.push(Span::styled(key, accent().add_modifier(Modifier::BOLD)));
            spans.push(Span::styled(format!(" {what}"), dim()));
        }
        Line::from(spans)
    }

    fn block(&self, title: &str, focus: Focus) -> Block<'static> {
        if self.focus == focus {
            let color = Style::new().fg(tint(self.action().group));
            panel().border_style(color).title(Span::styled(
                format!("> {title} "),
                color.add_modifier(Modifier::BOLD),
            ))
        } else {
            panel().title(format!(" {title} "))
        }
    }

    fn draw_text(&self, frame: &mut Frame, area: Rect, block: Block, text: &str, detail: bool) {
        let inner = block.inner(area);
        let width = usize::from(inner.width).max(1);
        let lines: Vec<Line> = text
            .lines()
            .flat_map(|line| {
                wrap(line, width)
                    .into_iter()
                    .map(|part| match part.split_once(": ") {
                        Some((key, value)) if detail && !key.contains(' ') => {
                            let mut line = highlight(value.to_string());
                            line.spans
                                .insert(0, Span::styled(format!("{key}: "), dim()));
                            line
                        }
                        _ => highlight(part),
                    })
            })
            .collect();
        let height = usize::from(inner.height);
        let start = self.scroll.min(lines.len().saturating_sub(height));
        let visible: Vec<Line> = lines.into_iter().skip(start).take(height).collect();
        frame.render_widget(Paragraph::new(visible).block(block), area);
    }
}

const ACCENT: Color = Color::Cyan;

fn accent() -> Style {
    Style::new().fg(ACCENT)
}

fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

/// Reversed, so it stays visible when the terminal has colors turned off.
fn badge(color: Color) -> Style {
    Style::new()
        .fg(color)
        .add_modifier(Modifier::REVERSED | Modifier::BOLD)
}

fn panel() -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(Color::DarkGray))
        .padding(Padding::horizontal(1))
}

/// Exit 0 means the command finished, not that the project is safe.
fn outcome(code: i32) -> (&'static str, Color) {
    match code {
        0 => ("DONE", Color::Green),
        1 => ("ATTENTION", Color::Yellow),
        2 => ("USAGE", Color::Yellow),
        4 => ("INCOMPLETE", Color::Yellow),
        _ => ("ERROR", Color::Red),
    }
}

const SEVERITIES: [(&str, Color); 3] = [
    ("HIGH", Color::Red),
    ("MEDIUM", Color::Yellow),
    ("LOW", Color::Blue),
];

const LOGO: &str = r"
 ███  █   █  ███  ████  █████
█     ██  █   █   █   █ █
 ███  █ █ █   █   ████  ████
    █ █  ██   █   █     █
 ███  █   █  ███  █     █████";

const GUIDE: &str = "Where to start
  1. Analyze: see what the project is made of. Changes nothing.
  2. Scan: turn Save to history on, then run it.
  3. Read the table. The panel under it shows file and line.

Follow the findings up
  4. List saved scans, press Enter on your scan.
  5. Sync a saved scan, then List issues.
  6. Press Enter on an issue, then Assign owner or Start work.
  7. Fix the code, scan and sync again. Fixed issues become verified
     when the two scans can be compared.

Where the results are
  Findings      the table after Scan
  Saved scans   List saved scans
  Issues        List issues
  Web report    Export scan JSON, then Dashboard (HTML)
  PDF or Word   Export scan JSON, then Export report

Keys
  Up and Down   move
  Enter         open, run, or pick a row
  Left, Right   change a choice
  /             search the actions
  Tab           jump to the results
  Ctrl+U        clear a field
  Esc           go back, or cancel a running command
  q, Ctrl+C     quit
  Mouse         click an action, a field or Run; wheel scrolls
  Shift+drag    select text to copy

Questions
  Does a clean result mean the project is safe?
    No. Only some languages and problems are checked.
  What changes my files?
    New project, Verify and Legacy audit. Export, Dashboard and QA plan
    write only the new file or folder you name.
  Where is the history kept?
    On this computer only. Teammates do not see it.
  I see unknown or incomplete.
    Something was not evaluated. It is not a pass.

Words
  SBOM          a list of the libraries a project uses
  SARIF         a findings file that code hosting sites can read
  LCOV          a test coverage file from your test runner
  Baseline      an earlier scan to compare with
  Gate          a pass or fail decision for CI";

/// Each action group has its own color.
fn tint(group: &str) -> Color {
    match group {
        "Security" => Color::Red,
        "Quality" => Color::Green,
        "History" => Color::Magenta,
        "Issues" => Color::Yellow,
        "Help" => Color::Blue,
        _ => ACCENT,
    }
}

/// Colors the first severity word of a line.
fn highlight(text: String) -> Line<'static> {
    let found = SEVERITIES
        .into_iter()
        .filter_map(|(word, color)| text.find(word).map(|at| (at, word, color)))
        .min_by_key(|(at, ..)| *at);
    let Some((at, word, color)) = found else {
        return Line::from(text);
    };
    Line::from(vec![
        Span::raw(text[..at].to_string()),
        Span::styled(word, Style::new().fg(color).add_modifier(Modifier::BOLD)),
        Span::raw(text[at + word.len()..].to_string()),
    ])
}

fn quoted(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.contains(' ') {
                format!("\"{arg}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Draws a list and returns the index of its first visible item.
fn list(
    frame: &mut Frame,
    area: Rect,
    block: Block,
    items: Vec<ListItem>,
    selected: Option<usize>,
    (focused, color): (bool, Color),
    offset: Option<usize>,
) -> usize {
    let style = if focused {
        badge(color)
    } else {
        Style::new().fg(color).add_modifier(Modifier::BOLD)
    };
    let widget = List::new(items).block(block).highlight_style(style);
    let mut state = ListState::default().with_selected(selected);
    if let Some(offset) = offset {
        *state.offset_mut() = offset;
    }
    frame.render_stateful_widget(widget, area, &mut state);
    state.offset()
}

pub fn run() -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    let result = events(&mut terminal);
    // Release the mouse even when the loop failed.
    let released = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result.and(released)
}

fn events(terminal: &mut ratatui::DefaultTerminal) -> io::Result<()> {
    execute!(io::stdout(), EnableMouseCapture)?;
    let mut app = App::new();
    loop {
        app.poll()?;
        terminal.draw(|frame| app.draw(frame))?;
        // Wake up to animate the spinner and collect a finished command.
        if app.running.is_some() && !event::poll(Duration::from_millis(100))? {
            continue;
        }
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if !app.key(key, terminal)? {
                    app.cancel();
                    return Ok(());
                }
            }
            Event::Mouse(mouse) => {
                if app.mouse(mouse) {
                    app.run(terminal)?;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn filled(action: &Action) -> Vec<String> {
        action
            .fields
            .iter()
            .map(|field| match field.kind {
                Kind::Switch(_) => "yes".into(),
                Kind::Pick(_, options) | Kind::Token(options) => {
                    options.last().copied().unwrap_or_default().into()
                }
                Kind::Guard(word) => word.into(),
                _ => "x".into(),
            })
            .collect()
    }

    /// The guarantee the skills give: whatever the menu can do, an agent can learn.
    #[test]
    fn skills_cover_every_menu_command_and_flag() {
        let skills: String = crate::global_skill::SKILLS
            .iter()
            .map(|(_, text)| *text)
            .collect();
        for action in ACTIONS {
            let command = action.command.join(" ");
            assert!(
                skills.contains(&format!("snipe-code {command}")),
                "{command}"
            );
            for arg in build_args(action, &filled(action)).unwrap() {
                if arg.starts_with("--") {
                    assert!(skills.contains(&arg), "{command} {arg}");
                }
            }
        }
    }

    #[test]
    fn arguments_omit_empty_values_and_require_the_rest() {
        let scan = ACTIONS.iter().find(|a| a.command == ["scan"]).unwrap();
        let values: Vec<String> = ["\"C:/my app\"", "", "", "yes", "", ""]
            .map(String::from)
            .to_vec();
        assert_eq!(
            build_args(scan, &values).unwrap(),
            ["scan", "C:/my app", "--json"]
        );
        let confirm = ACTIONS
            .iter()
            .find(|a| a.title == "Delete project: confirm")
            .unwrap();
        let mut values: Vec<String> = ["p", "t", "delete"].map(String::from).to_vec();
        assert!(build_args(confirm, &values).is_err());
        values[2] = "DELETE".into();
        assert_eq!(
            build_args(confirm, &values).unwrap(),
            ["history", "delete", "p", "--confirm", "t"]
        );
        values[1].clear();
        assert!(build_args(confirm, &values).is_err());
    }

    fn click(app: &mut App, column: u16, row: u16) -> bool {
        app.mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    #[test]
    fn search_narrows_the_list_and_clicks_hit_what_is_drawn() {
        let mut app = App::new();
        app.filter = Some(String::new());
        for c in "false".chars() {
            app.search(|text| text.push(c));
        }
        assert_eq!(app.action().title, "Mark false positive");
        app.filter = None;
        app.select(0);

        let mut terminal = Terminal::new(TestBackend::new(120, 50)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        // Line 0 is the first group heading, line 3 the third action.
        let menu = app.hit.get().menu;
        assert!(!click(&mut app, menu.x + 3, menu.y + 3));
        assert_eq!(app.action().title, "Inventory and SBOM");

        terminal.draw(|frame| app.draw(frame)).unwrap();
        let hit = app.hit.get();
        assert!(!click(&mut app, hit.fields.x + 3, hit.fields.y + 1));
        assert_eq!(app.values[1], "--cyclonedx");
        assert!(click(&mut app, hit.run.x + 1, hit.run.y));
    }

    #[test]
    fn sast_and_dependency_findings_are_not_hidden() {
        let mut app = App::new();
        app.finish(
            &["scan".into()],
            Some(1),
            r#"{"result":{"findings":[],"security_gate":{"scope":"all","state":"fail"},
                "sast":[{"status":"evaluated","findings":[{"rule_id":"rust-sql","severity":"HIGH","file":"src/a.rs","line":3}]}],
                "sca":{"status":"vulnerable","packages":[{"package":"left-pad","version":"1.0.0","severity":"HIGH","advisory_id":"GHSA-x"},
                    {"package":"ok","version":"2.0.0","severity":"NONE","advisory_id":null}]}}}"#,
            "",
        );
        assert_eq!(app.rows.len(), 2);
        assert!(app.rows[0].title.contains("src/a.rs:3"));
        assert!(app.rows[1].title.contains("left-pad"));
        assert!(app.status.contains("gate: fail"));
    }

    #[test]
    fn empty_results_and_errors_say_what_to_do() {
        let mut app = App::new();
        let empty = r#"{"result":{"findings":[],"sast":[],"sca":null}}"#;
        app.finish(&["scan".into()], Some(0), empty, "");
        assert!(app.text.contains("No findings"));
        assert!(app.text.contains("does not prove"));
        for (args, out, wanted) in [
            (["history", "list"], "", "Save to history"),
            (["issues", "list"], "[]", "Sync a saved scan"),
            (["issues", "notify"], "[]", "Nothing is overdue"),
        ] {
            app.finish(&args.map(String::from), Some(0), out, "");
            assert!(app.text.contains(wanted), "{args:?}: {}", app.text);
        }
        app.select(1);
        app.focus = Focus::Form;
        app.finish(
            &["analyze".into()],
            Some(3),
            "",
            "Folder 'x' does not exist",
        );
        assert!(app.focus == Focus::Form);
        assert!(app.text.contains("Check the path"));
    }

    #[test]
    fn an_exported_scan_file_is_offered_to_the_report_forms() {
        let mut app = App::new();
        let args = ["history", "export", "r1", "--output", "scan.json"].map(String::from);
        app.finish(&args, Some(0), "Exported scan.json", "");
        for title in ["Dashboard (HTML)", "Export report"] {
            app.select(ACTIONS.iter().position(|a| a.title == title).unwrap());
            assert_eq!(app.values[0], "scan.json", "{title}");
        }
    }

    #[test]
    fn issue_changes_and_history_read_as_text() {
        let mut app = App::new();
        app.finish(
            &["issues".into(), "sync".into()],
            Some(0),
            r#"{"created":3,"inconclusive":0,"reopened":0,"verified":1}"#,
            "",
        );
        assert!(app.text.contains("New issues: 3"));
        app.finish(
            &["issues".into(), "start".into()],
            Some(0),
            r#"{"id":1,"status":"in-progress","owner":"team-a"}"#,
            "",
        );
        assert!(app.text.contains("Saved issue #1"));
        app.finish(
            &["issues".into(), "audit".into()],
            Some(0),
            r#"[{"action":"assigned","at_utc":"2026-12-30T16:06:24Z","owner":"team-a","reason":null}]"#,
            "",
        );
        assert!(app.rows[0].title.contains("assigned"));
        assert!(app.rows[0].title.contains("team-a"));
        app.finish(
            &["issues".into(), "notify".into()],
            Some(3),
            r#"[{"id":1,"severity":"HIGH","status":"open"}]"#,
            "",
        );
        assert_eq!(app.code, Some(1));
    }

    #[test]
    fn hidden_menu_groups_are_announced_and_the_guide_opens() {
        let mut app = App::new();
        let screen = |app: &App| {
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            let buffer = terminal.backend().buffer();
            buffer
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>()
        };
        assert!(screen(&app).contains("more: Issues, Help"));
        app.guide = Some(0);
        assert!(screen(&app).contains("Where to start"));
    }

    #[test]
    fn results_render_as_a_table_and_draw_at_small_sizes() {
        let mut app = App::new();
        app.finish(
            &["issues".into(), "list".into()],
            Some(0),
            r#"[{"id":7,"project_id":"p1","severity":"HIGH","status":"open"}]"#,
            "",
        );
        assert_eq!(app.rows.len(), 1);
        assert!(app.rows[0].title.contains("#7 HIGH"));
        for (width, height) in [(120, 40), (60, 12), (10, 4)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
        }
        assert_eq!(printable("a\u{1b}[31mb\u{7}\tc"), "ab    c");
    }
}
