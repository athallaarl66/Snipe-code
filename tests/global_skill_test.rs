use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        let root = std::env::var_os("TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = root.join(format!("snipe-skill-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_snipe-code"))
            .args(args)
            .env("HOME", &self.0)
            .env("USERPROFILE", &self.0)
            .env("HERMES_HOME", self.0.join("hermes-profile"))
            .output()
            .unwrap()
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

const SKILLS: [&str; 5] = [
    "snipe-code",
    "snipe-code-audit",
    "snipe-code-triage",
    "snipe-code-verify",
    "snipe-code-quality",
];

#[test]
fn preview_install_and_collision_for_supported_agents() {
    let home = Home::new();
    for (agent, relative) in [
        ("claude", ".claude/skills"),
        ("opencode", ".config/opencode/skills"),
        ("codex", ".agents/skills"),
        ("hermes", "hermes-profile/skills"),
        ("cursor", ".cursor/skills"),
        ("github-copilot", ".copilot/skills"),
        ("windsurf", ".codeium/windsurf/skills"),
        ("antigravity", ".gemini/config/skills"),
        ("gemini-cli", ".gemini/skills"),
    ] {
        let path = home.0.join(relative).join("snipe-code/SKILL.md");
        let preview = home.run(&["skill", agent]);
        assert!(preview.status.success(), "{:?}", preview);
        assert!(
            String::from_utf8_lossy(&preview.stdout)
                .replace('\\', "/")
                .contains(&path.to_string_lossy().replace('\\', "/"))
        );
        assert!(!path.exists());
        let installed = home.run(&["skill", agent, "--install"]);
        assert!(installed.status.success(), "{:?}", installed);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("snipe-code analyze <path>"));
        fs::write(&path, "existing user content").unwrap();
        assert!(!home.run(&["skill", agent, "--install"]).status.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), "existing user content");
    }
}

#[test]
fn preview_reports_installed_state_without_changing_it() {
    let home = Home::new();
    let preview = || String::from_utf8(home.run(&["skill", "claude"]).stdout).unwrap();
    assert!(preview().contains("Status: not installed"));
    assert!(home.run(&["skill", "claude", "--install"]).status.success());
    assert!(preview().contains("Status: matches this version"));
    let file = home.0.join(".claude/skills/snipe-code/SKILL.md");
    fs::write(&file, "older private notes").unwrap();
    let text = preview();
    assert!(text.contains("Status: differs from this version"));
    assert!(!text.contains("older private notes"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "older private notes");
}

/// Skills must cover the offline commands and must not name commands that do not exist.
#[test]
fn skill_text_tracks_the_cli_commands() {
    const COMMANDS: &[&str] = &[
        "new",
        "analyze",
        "audit",
        "scan",
        "inventory",
        "issues",
        "dashboard",
        "advisory",
        "quality",
        "qa",
        "export",
        "history",
        "skill",
        "verify",
        "help",
        "version",
        "faq",
    ];
    let templates = Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
    let mut files = vec![templates.join("global-snipe-code-skill.md")];
    for entry in fs::read_dir(templates.join("skills")).unwrap() {
        files.push(entry.unwrap().path());
    }
    let skill: String = files
        .iter()
        .map(|file| fs::read_to_string(file).unwrap())
        .collect();
    for command in [
        "scan",
        "inventory",
        "history",
        "issues",
        "dashboard",
        "quality",
        "qa",
        "export",
    ] {
        assert!(
            skill.contains(&format!("snipe-code {command}")),
            "missing {command}"
        );
    }
    for required in ["--gate source", "unknown", "--cyclonedx", "sarif"] {
        assert!(skill.contains(required), "missing {required}");
    }
    for entry in fs::read_dir(templates.join("ai-tools/content")).unwrap() {
        files.push(entry.unwrap().path());
    }
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        for rest in text.split("`snipe-code ").skip(1) {
            let command = rest.split([' ', '`', '\n', '\r']).next().unwrap();
            assert!(COMMANDS.contains(&command), "{}: {command}", file.display());
        }
    }
}

#[test]
fn invalid_arguments_never_write() {
    let home = Home::new();
    for args in [
        vec!["skill"],
        vec!["skill", "unknown-agent", "--install"],
        vec!["skill", "claude", "--install", "extra"],
        vec!["skill", "claude", "--unknown"],
        vec!["skill", "--install"],
    ] {
        let output = home.run(&args);
        assert_eq!(output.status.code(), Some(2), "{:?}", args);
        assert_eq!(fs::read_dir(&home.0).unwrap().count(), 0);
    }
    assert!(home.run(&["help", "skill"]).status.success());
    assert!(home.run(&["skill", "--help"]).status.success());
}

#[test]
fn existing_directory_is_not_modified() {
    let home = Home::new();
    let dir = home.0.join(Path::new(".claude/skills/snipe-code"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("other"), "keep").unwrap();
    // The existing directory is left alone; the other focused skills still install.
    assert!(home.run(&["skill", "claude", "--install"]).status.success());
    assert_eq!(fs::read_to_string(dir.join("other")).unwrap(), "keep");
    assert!(!dir.join("SKILL.md").exists());
    for name in &SKILLS[1..] {
        let file = home.0.join(".claude/skills").join(name).join("SKILL.md");
        let text = fs::read_to_string(file).unwrap().replace("\r\n", "\n");
        assert!(text.starts_with(&format!("---\nname: {name}\ndescription: ")));
        assert!(text.contains("## Rules for every task"), "{name}");
        // An unquoted ": " in a YAML value makes the frontmatter invalid.
        let description = text.lines().nth(2).unwrap();
        assert!(
            !description["description: ".len()..].contains(": "),
            "{name}"
        );
    }
    assert_eq!(
        home.run(&["skill", "claude", "--install"]).status.code(),
        Some(3)
    );
}
