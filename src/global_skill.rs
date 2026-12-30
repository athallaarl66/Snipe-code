use std::fs::{self, OpenOptions};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

/// One focused skill per task, so an agent loads only what it needs. The safety
/// rules are appended from one file so the copies cannot drift apart.
macro_rules! skill {
    ($name:literal, $file:literal) => {
        (
            $name,
            concat!(
                include_str!($file),
                "\n",
                include_str!("../templates/skills/safety.md")
            ),
        )
    };
}
pub(crate) const SKILLS: &[(&str, &str)] = &[
    skill!("snipe-code", "../templates/global-snipe-code-skill.md"),
    skill!("snipe-code-audit", "../templates/skills/audit.md"),
    skill!("snipe-code-triage", "../templates/skills/triage.md"),
    skill!("snipe-code-verify", "../templates/skills/verify.md"),
    skill!("snipe-code-quality", "../templates/skills/quality.md"),
];
pub const HELP: &str = "Usage: snipe-code skill [<claude|opencode|codex|hermes|cursor|github-copilot|windsurf|antigravity|gemini-cli> [--install]]\nWithout --install, preview only. --install creates the displayed skills that are missing, without overwriting.\nWith no arguments, choose an agent interactively. Hermes requires HERMES_HOME for the intended profile.";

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

fn install(
    root: &Path,
    name: &str,
    write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    fs::create_dir_all(root)?;
    let dir = root.join(name);
    fs::create_dir(&dir)?;
    let file = dir.join("SKILL.md");
    let mut output = match OpenOptions::new().write(true).create_new(true).open(&file) {
        Ok(output) => output,
        Err(error) => {
            // Only remove an empty directory: never remove a competing writer's file.
            let _ = fs::remove_dir(&dir);
            return Err(error);
        }
    };
    // A failed write may leave a partial file. Keep it: deleting by pathname could
    // remove another process's replacement or edits instead.
    write(&mut output)
}

/// Compares an installed skill with the embedded one; its content is never printed.
fn status(dir: &Path, file: &Path, skill: &str) -> &'static str {
    match fs::read_to_string(file) {
        Ok(text) if text.replace("\r\n", "\n") == skill.replace("\r\n", "\n") => {
            "matches this version"
        }
        Ok(_) => "differs from this version; install keeps it, remove it yourself to reinstall",
        Err(_) if dir.symlink_metadata().is_ok() => "directory exists but SKILL.md is unreadable",
        Err(_) => "not installed",
    }
}

pub fn run(args: &[String]) -> i32 {
    if args.is_empty() {
        if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
            eprintln!("{HELP}");
            return 2;
        }
        let choice = match dialoguer::Select::new()
            .with_prompt("Choose AI for global skill")
            .items(AGENTS)
            .default(0)
            .interact_opt()
        {
            Ok(Some(choice)) => choice,
            Ok(None) => return 0,
            Err(error) => {
                eprintln!("Selection failed: {error}");
                return 3;
            }
        };
        let selected = vec![AGENTS[choice].to_string()];
        let preview = run(&selected);
        if preview != 0 {
            return preview;
        }
        match dialoguer::Confirm::new()
            .with_prompt("Install at this location?")
            .default(false)
            .interact()
        {
            Ok(true) => return run(&[selected[0].clone(), "--install".to_string()]),
            Ok(false) => return 0,
            Err(error) => {
                eprintln!("Confirmation failed: {error}");
                return 3;
            }
        }
    }
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{HELP}");
        return 0;
    }
    if !(args.len() == 1 || (args.len() == 2 && args[1] == "--install")) {
        eprintln!("{HELP}");
        return 2;
    }
    let agent = args[0].as_str();
    if !AGENTS.contains(&agent) {
        eprintln!("Unsupported agent: {agent}\n{HELP}");
        return 2;
    }
    let base = if agent == "hermes" {
        std::env::var_os("HERMES_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    } else {
        #[cfg(windows)]
        let home = std::env::var_os("USERPROFILE");
        #[cfg(not(windows))]
        let home = std::env::var_os("HOME");
        home.filter(|v| !v.is_empty()).map(PathBuf::from)
    };
    let Some(base) = base else {
        eprintln!(
            "Cannot resolve home for {agent}; set {}.",
            if agent == "hermes" {
                "HERMES_HOME"
            } else if cfg!(windows) {
                "USERPROFILE"
            } else {
                "HOME"
            }
        );
        return 3;
    };
    if !base.is_absolute() {
        eprintln!("Home path must be absolute: {}", base.display());
        return 3;
    }
    let root = match agent {
        "claude" => base.join(".claude/skills"),
        "opencode" => base.join(".config/opencode/skills"),
        "codex" => base.join(".agents/skills"),
        "hermes" => base.join("skills"),
        "cursor" => base.join(".cursor/skills"),
        "github-copilot" => base.join(".copilot/skills"),
        "windsurf" => base.join(".codeium/windsurf/skills"),
        "antigravity" => base.join(".gemini/config/skills"),
        "gemini-cli" => base.join(".gemini/skills"),
        _ => unreachable!(),
    };
    println!("Agent: {agent}");
    let (mut installed, mut failed) = (0, false);
    for (name, skill) in SKILLS {
        let dir = root.join(name);
        let file = dir.join("SKILL.md");
        println!("Skill: {}", file.display());
        if args.len() == 1 {
            println!("Status: {}", status(&dir, &file, skill));
        } else if dir.symlink_metadata().is_ok() {
            println!("Kept: {}", status(&dir, &file, skill));
        } else {
            match install(&root, name, |output| output.write_all(skill.as_bytes())) {
                Ok(()) => installed += 1,
                Err(e) => {
                    eprintln!("Installation failed for {name}: {e}");
                    failed = true;
                }
            }
        }
    }
    if args.len() == 1 {
        println!(
            "Preview only; pass --install to create the missing skills. Existing skill directories are never overwritten."
        );
        0
    } else if failed || installed == 0 {
        eprintln!(
            "Nothing new installed or installation failed; existing skills are not overwritten."
        );
        3
    } else {
        println!("Installed {installed} skill(s).");
        0
    }
}
