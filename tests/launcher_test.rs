use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_snipe-code");
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture(std::path::PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "snipe-launcher-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn no_arguments_without_terminal_is_usage_and_does_not_write() {
    let fixture = Fixture::new();
    fs::write(fixture.0.join("canary"), "unchanged").unwrap();
    let output = Command::new(BIN)
        .current_dir(&fixture.0)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage:"));
    let entries: Vec<_> = fs::read_dir(&fixture.0).unwrap().collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("canary")).unwrap(),
        "unchanged"
    );
}

#[test]
fn direct_commands_bypass_launcher_and_keep_status_and_json() {
    let fixture = Fixture::new();
    for args in [&["analyze", "--json"][..], &["verify", "--json"][..]] {
        let output = Command::new(BIN)
            .current_dir(&fixture.0)
            .stdin(Stdio::null())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(if args[0] == "verify" { 3 } else { 0 })
        );
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(value.is_object());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("What would you like to do?"));
    }
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
}

// Drives every menu action in a real Windows terminal; opt-in because it needs pywinpty.
#[cfg(windows)]
#[test]
#[ignore = "requires Python with pywinpty"]
fn windows_pty_drives_every_menu_action() {
    let fixture = Fixture::new();
    let output = Command::new("python")
        .args([
            "-c",
            include_str!("fixtures/tui/drive_every_action.py"),
            BIN,
        ])
        .arg(&fixture.0)
        .output()
        .expect("Python with pywinpty is required");
    assert!(
        output.status.success(),
        "PTY harness failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn direct_scan_and_help_bypass_launcher() {
    let fixture = Fixture::new();
    for args in [&["scan"][..], &["help"][..]] {
        let output = Command::new(BIN)
            .current_dir(&fixture.0)
            .stdin(Stdio::null())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("What would you like to do?"));
    }
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
}
