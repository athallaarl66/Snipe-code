use snipe_code::quality::{self, Config, Report, State};
use std::{fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn profile(name: &str) -> (PathBuf, Config) {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(format!("quality-{name}.json"));
    let config = quality::parse_config(&fs::read_to_string(&file).unwrap()).unwrap();
    (file, config)
}

#[test]
fn example_profiles_run_on_disposable_roots_and_roundtrip_evidence() {
    for (name, file, text, count) in [
        ("rust", "lib.rs", "fn check() { if active { run(); } }\n", 6),
        ("polyglot", "page.vue", "<template />\n", 2),
    ] {
        let (path, config) = profile(name);
        assert_eq!(config.metrics.len(), count);
        let root = Fixture(std::env::temp_dir().join(format!("quality-{}", uuid::Uuid::new_v4())));
        fs::create_dir(&root.0).unwrap();
        fs::write(root.0.join(file), text).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_snipe-code"))
            .current_dir(&root.0)
            .env("SNIPE_CODE_DATA_DIR", root.0.join("data"))
            .args(["quality", ".", "--config"])
            .arg(path)
            .arg("--json")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut report: Report = serde_json::from_value(json["result"]["quality"].take()).unwrap();
        quality::validate_report(&report).unwrap();
        assert_eq!(report.config, config);
        assert_eq!(report.state, State::Pass);
        let metric = report
            .metrics
            .iter_mut()
            .find(|m| m.policy.id == "source-line-length")
            .unwrap();
        assert_eq!(metric.evidence.as_ref().unwrap().file, file);
        metric.evidence.as_mut().unwrap().line = 0;
        assert!(quality::validate_report(&report).is_err());
        assert!(!root.0.join("data").exists());
    }
}
