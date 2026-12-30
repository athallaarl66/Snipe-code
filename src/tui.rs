//! Full-screen offline front end over the CLI. Every action is one row of `ACTIONS`
//! and runs this executable as a child process, so the CLI stays the only
//! implementation of behavior and safety checks. `advisory refresh` is absent on
//! purpose: it sends data to the network.

use std::collections::HashMap;
use std::io;
use std::process::{Command, Stdio};

use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, List, ListItem, ListState, Paragraph};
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
        "Legacy audit (writes into target)",
        &["audit"],
        &[
            PROJECT,
            field("Formats", Kind::Flag("--export"), ""),
            field("JSON", Kind::Switch("--json"), ""),
        ],
    )),
    interactive(action(
        "Quality",
        "Verify (runs project commands)",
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

struct App {
    selected: usize,
    focus: Focus,
    field: usize,
    values: Vec<String>,
    memory: HashMap<&'static str, String>,
    status: String,
    text: String,
    rows: Vec<Row>,
    row: usize,
    scroll: usize,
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
    let items = json
        .as_array()
        .or_else(|| json["result"]["findings"].as_array());
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(Value::as_object)
        .map(|item| {
            let get = |key: &str| item.get(key).map(scalar);
            let title = if let Some(severity) = get("severity") {
                let place = get("file").map_or_else(String::new, |file| {
                    format!("{file}:{}", get("line").unwrap_or_default())
                });
                let lead = get("id").map_or_else(String::new, |id| format!("#{id} "));
                let label = get("category").or_else(|| get("status"));
                format!("{lead}{severity:6} {} {place}", label.unwrap_or_default())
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
            text: "Choose an action and press Enter.\n\nA clean result is never proof of safety: \
                   unknown and incomplete mean not evaluated."
                .into(),
            rows: Vec::new(),
            row: 0,
            scroll: 0,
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
        let code = code.map_or_else(|| "unknown".to_string(), |code| code.to_string());
        self.status = format!("Exit code {code}: snipe-code {}", args.join(" "));
        self.rows = table(args, stdout);
        self.row = 0;
        self.scroll = 0;
        self.text = printable(&format!("{stderr}{stdout}"));
        if code == "0" {
            for (field, value) in self.action().fields.iter().zip(&self.values) {
                if SHARED.contains(&field.label) && !value.is_empty() {
                    self.memory.insert(field.label, value.clone());
                }
            }
        }
        // The delete preview prints the token the confirm action needs.
        if let Some(token) = stdout
            .split_once("--confirm ")
            .and_then(|(_, rest)| rest.split_whitespace().next())
        {
            self.memory.insert("Preview token", token.into());
        }
        self.focus = Focus::Output;
    }

    /// Returns false when the user quits.
    fn key(&mut self, key: KeyEvent, terminal: &mut ratatui::DefaultTerminal) -> io::Result<bool> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Ok(false);
        }
        match (self.focus, key.code) {
            // Esc only steps back, so pressing it once too often never closes the app.
            (Focus::Menu, KeyCode::Char('q')) => return Ok(false),
            (Focus::Menu, KeyCode::Up) => {
                self.selected = (self.selected + ACTIONS.len() - 1) % ACTIONS.len();
                self.load_form();
            }
            (Focus::Menu, KeyCode::Down) => {
                self.selected = (self.selected + 1) % ACTIONS.len();
                self.load_form();
            }
            (Focus::Menu, KeyCode::Enter | KeyCode::Right) => {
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
            (Focus::Output, KeyCode::Enter) => {
                if let Some(row) = self.rows.get(self.row) {
                    self.memory.extend(row.values.iter().cloned());
                    self.status = "Row values copied into the matching form fields.".into();
                    self.focus = Focus::Menu;
                    self.load_form();
                }
            }
            _ => {}
        }
        Ok(true)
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
                self.status = message;
                return Ok(());
            }
        };
        let exe = std::env::current_exe()?;
        if self.action().interactive {
            // Hand the terminal to the command so its own prompts and approvals work.
            ratatui::restore();
            println!("Running: snipe-code {}", args.join(" "));
            let status = Command::new(exe).args(&args).status();
            println!("\nPress Enter to return to the menu.");
            io::stdin().read_line(&mut String::new())?;
            *terminal = ratatui::init();
            terminal.clear()?;
            let code = status?.code();
            self.finish(&args, code, "", "Output was shown in the terminal.");
        } else {
            self.status = format!("Running: snipe-code {}", args.join(" "));
            terminal.draw(|frame| self.draw(frame))?;
            let output = Command::new(exe)
                .args(&args)
                .stdin(Stdio::null())
                .output()?;
            self.finish(
                &args,
                output.status.code(),
                &String::from_utf8_lossy(&output.stdout),
                &String::from_utf8_lossy(&output.stderr),
            );
        }
        Ok(())
    }

    fn draw(&self, frame: &mut Frame) {
        let [body, status, hint] = Layout::vertical([
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let [menu, right] =
            Layout::horizontal([Constraint::Length(44), Constraint::Min(20)]).areas(body);
        let form_height = (self.action().fields.len() as u16 + 2).min(right.height / 2);
        let [form, output] =
            Layout::vertical([Constraint::Length(form_height), Constraint::Min(3)]).areas(right);

        let items: Vec<ListItem> = ACTIONS
            .iter()
            .map(|a| ListItem::new(format!("{:8} {}", a.group, a.title)))
            .collect();
        list(
            frame,
            menu,
            self.block("SNIPE-CODE", Focus::Menu),
            items,
            self.selected,
        );

        let fields: Vec<ListItem> = self
            .action()
            .fields
            .iter()
            .zip(&self.values)
            .map(|(field, value)| {
                let shown = match field.kind {
                    Kind::Switch(_) if value.is_empty() => "< no >".into(),
                    Kind::Switch(_) => "< yes >".into(),
                    Kind::Pick(..) | Kind::Token(_) if value.is_empty() => "< none >".into(),
                    Kind::Pick(..) | Kind::Token(_) => format!("< {value} >"),
                    _ => value.clone(),
                };
                ListItem::new(format!("{}: {shown}", field.label))
            })
            .collect();
        list(
            frame,
            form,
            self.block(self.action().title, Focus::Form),
            fields,
            self.field,
        );

        if self.rows.is_empty() {
            self.draw_text(
                frame,
                output,
                self.block("Output", Focus::Output),
                &self.text,
            );
        } else {
            let [table, detail] =
                Layout::vertical([Constraint::Percentage(55), Constraint::Min(3)]).areas(output);
            let title = format!("Results {}/{}", self.row + 1, self.rows.len());
            let items = self
                .rows
                .iter()
                .map(|row| ListItem::new(row.title.clone()))
                .collect();
            list(
                frame,
                table,
                self.block(&title, Focus::Output),
                items,
                self.row,
            );
            self.draw_text(
                frame,
                detail,
                Block::bordered().title("Detail (PgUp/PgDn)"),
                &self.rows[self.row].detail,
            );
        }

        frame.render_widget(Paragraph::new(printable(&self.status)), status);
        let keys = match self.focus {
            Focus::Menu => "Up/Down choose | Enter open | Tab output | q quit",
            Focus::Form => {
                "Up/Down field | type to edit | Left/Right change | Ctrl+U clear | Enter run | Esc back"
            }
            Focus::Output => "Up/Down move | Enter pick row | PgUp/PgDn scroll | Esc menu",
        };
        frame.render_widget(Paragraph::new(keys), hint);
    }

    fn block<'a>(&self, title: &'a str, focus: Focus) -> Block<'a> {
        let block = Block::bordered();
        if self.focus == focus {
            block
                .title(format!("> {title}"))
                .border_style(Style::new().add_modifier(Modifier::BOLD))
        } else {
            block.title(title)
        }
    }

    fn draw_text(&self, frame: &mut Frame, area: Rect, block: Block, text: &str) {
        let width = usize::from(area.width.saturating_sub(2)).max(1);
        let lines: Vec<Line> = text
            .lines()
            .flat_map(|line| {
                let chars: Vec<char> = line.chars().collect();
                if chars.is_empty() {
                    return vec![Line::default()];
                }
                chars
                    .chunks(width)
                    .map(|chunk| Line::from(chunk.iter().collect::<String>()))
                    .collect()
            })
            .collect();
        let height = usize::from(area.height.saturating_sub(2));
        let start = self.scroll.min(lines.len().saturating_sub(height));
        let visible: Vec<Line> = lines.into_iter().skip(start).take(height).collect();
        frame.render_widget(Paragraph::new(visible).block(block), area);
    }
}

fn list(frame: &mut Frame, area: Rect, block: Block, items: Vec<ListItem>, selected: usize) {
    let empty = items.is_empty();
    let widget = List::new(items)
        .block(block)
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = ListState::default().with_selected((!empty).then_some(selected));
    frame.render_stateful_widget(widget, area, &mut state);
}

pub fn run() -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    let mut app = App::new();
    let result = loop {
        if let Err(error) = terminal.draw(|frame| app.draw(frame)) {
            break Err(error);
        }
        match event::read() {
            Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                match app.key(key, &mut terminal) {
                    Ok(true) => {}
                    Ok(false) => break Ok(()),
                    Err(error) => break Err(error),
                }
            }
            Ok(_) => {}
            Err(error) => break Err(error),
        }
    };
    ratatui::restore();
    result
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
