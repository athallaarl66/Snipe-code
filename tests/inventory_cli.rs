mod common;

use common::Workspace;
use serde_json::Value;
use std::fs;
use std::process::{Command, Output};

fn inventory(args: &[&str]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_snipe-code"))
        .arg("inventory")
        .args(args)
        .output()
        .unwrap();
    for bytes in [&out.stdout, &out.stderr] {
        assert!(!String::from_utf8_lossy(bytes).contains("private-canary"));
    }
    out
}

fn report(args: &[&str]) -> Value {
    let out = inventory(args);
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn composer_separates_scopes_and_omits_manifest_metadata() {
    let ws = Workspace::new("inventory-composer");
    let lock = r#"{
        "packages": [{"name":"vendor/app","version":"v1.2.3","dist":{"url":"https://private-canary.invalid/a"}}],
        "packages-dev": [{"name":"vendor/test","version":"dev-main"}],
        "extra": {"token":"private-canary"}
    }"#;
    fs::write("composer.lock", lock).unwrap();
    let data = report(&["--json"]);
    assert_eq!(data["status"], "complete");
    assert_eq!(data["vulnerability_assessment"], "not_performed");
    assert_eq!(data["sources"][0]["file"], "composer.lock");
    let packages = data["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 2);
    assert_eq!(packages[0]["name"], "vendor/app");
    assert_eq!(packages[0]["scope"], "production");
    assert_eq!(packages[1]["scope"], "dev");
    assert_eq!(packages[1]["version"], "dev-main");
    assert_eq!(fs::read_dir(&ws.dir).unwrap().count(), 1);
    assert_eq!(fs::read_to_string("composer.lock").unwrap(), lock);
}

#[test]
fn invalid_inputs_cannot_turn_into_complete_or_disclose_values() {
    let _ws = Workspace::new("inventory-invalid");
    assert_eq!(report(&["--json"])["status"], "unsupported");
    fs::write("requirements.txt", "https://private-canary.invalid").unwrap();
    let data = report(&["--json"]);
    assert_eq!(data["sources"][0]["status"], "unsupported");
    fs::write(
        "composer.lock",
        r#"{"packages":[{"name":"vendor/ok","version":"1.0.0"},{"name":"vendor/bad","version":"https://private-canary.invalid"}],"packages-dev":[]}"#,
    ).unwrap();
    let data = report(&["--json"]);
    assert_eq!(data["status"], "partial");
    assert_eq!(data["packages"].as_array().unwrap().len(), 1);
    for flag in ["--cyclonedx", "--json"] {
        report(&[flag]);
    }
    assert!(inventory(&[]).status.success());
    fs::write("composer.lock", "{private-canary").unwrap();
    let data = report(&["--json"]);
    assert_ne!(data["status"], "complete");
    assert_eq!(data["packages"], serde_json::json!([]));
}

#[test]
fn bounds_reads_and_rejects_invalid_cli_arguments() {
    let _ws = Workspace::new("inventory-boundaries");
    fs::create_dir("project").unwrap();
    fs::create_dir("project/Cargo.lock").unwrap();
    let mut huge = r#"{"packages":[],"packages-dev":[]}"#.to_owned();
    huge.push_str(&" ".repeat(4 * 1024 * 1024));
    fs::write("project/composer.lock", huge).unwrap();
    let data = report(&["project", "--json"]);
    assert_eq!(data["sources"].as_array().unwrap().len(), 2);
    assert!(
        data["sources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["status"] != "complete")
    );
    assert_eq!(report(&["--json"])["status"], "unsupported");
    for args in [
        &["--json", "--cyclonedx"][..],
        &[".", "."],
        &["--bogus"],
        &["missing"],
        &["project/composer.lock"],
        &["https://private-canary.invalid"],
    ] {
        assert!(!inventory(args).status.success(), "{args:?}");
    }
}

#[test]
fn multi_ecosystem_sbom_preserves_evidence_limits_and_unique_coordinates() {
    let _ws = Workspace::new("inventory-mixed");
    fs::write(
        "Cargo.lock",
        r#"version = 4

[[package]]
name = "some-crate"
version = "0.1.2+local"
source = "git+https://private-canary.invalid/repo"
dependencies = [
 "other",
]

[[package]]
name = "other"
version = "1.0.0"
"#,
    )
    .unwrap();
    fs::write("go.mod", "module private-canary.invalid\nrequire example.org/mod v1.2.3\nrequire (\n example.org/util v1.0.0 // indirect\n)\n").unwrap();
    fs::write("go.sum", "private-canary.invalid v0.0.1/go.mod h1:ignored").unwrap();
    fs::write(
        "package-lock.json",
        r#"{"lockfileVersion":3,"packages":{
        "":{"dependencies":{"@org/tool":"1.0.0"}},
        "node_modules/@org/tool":{"version":"1.0.0"},
        "node_modules/a/node_modules/@org/tool":{"version":"1.0.0"}
    }}"#,
    )
    .unwrap();
    fs::write(
        "composer.lock",
        r#"{"packages":[],"packages-dev":[{"name":"vendor/test","version":"2.1.0"}]}"#,
    )
    .unwrap();
    let data = report(&["--json"]);
    assert_eq!(data["status"], "partial");
    assert_eq!(data["sources"].as_array().unwrap().len(), 4);
    let packages = data["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 6);
    assert!(
        packages
            .iter()
            .any(|p| p["name"] == "example.org/util" && p["scope"] == "indirect")
    );
    let bom = report(&["--cyclonedx"]);
    assert_eq!(bom, report(&["--cyclonedx"]));
    assert_eq!(bom["bomFormat"], "CycloneDX");
    assert_eq!(bom["specVersion"], "1.5");
    assert_eq!(bom["version"], 1);
    assert!(bom.get("vulnerabilities").is_none());
    let properties = bom["metadata"]["properties"].as_array().unwrap();
    assert!(
        properties
            .iter()
            .any(|p| p["name"] == "snipe-code:inventory:status" && p["value"] == "partial")
    );
    let components = bom["components"].as_array().unwrap();
    assert_eq!(components.len(), 6);
    for purl in [
        "pkg:cargo/some-crate@0.1.2%2Blocal",
        "pkg:golang/example.org/mod@v1.2.3",
        "pkg:npm/%40org/tool@1.0.0",
        "pkg:composer/vendor/test@2.1.0",
    ] {
        assert!(
            components
                .iter()
                .any(|c| c["type"] == "library" && c["purl"] == purl),
            "{purl}"
        );
    }
}

#[test]
fn refuses_unsupported_graphs_and_unfinished_records() {
    let _ws = Workspace::new("inventory-unsupported");
    fs::write(
        "package-lock.json",
        r#"{"lockfileVersion":2,"packages":{"":{}}}"#,
    )
    .unwrap();
    fs::write("Cargo.lock", "[[package]]\nname = \"unfinished\"\n").unwrap();
    fs::write(
        "go.mod",
        "module example.org\nrequire (\n https://private-canary.invalid v1.0.0\n",
    )
    .unwrap();
    let data = report(&["--json"]);
    assert_ne!(data["status"], "complete");
    assert_eq!(data["packages"], serde_json::json!([]));
    assert!(
        data["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["file"] == "package-lock.json" && s["status"] == "unsupported")
    );
    fs::write(
        "package-lock.json",
        r#"{"lockfileVersion":3,"packages":{"":{},"node_modules/example":{"version":"1.0.0","resolved":"https://private-canary.invalid/archive"}}}"#,
    ).unwrap();
    fs::write(
        "Cargo.lock",
        "[[package]]\nname = \"bad\"\nversion = \"1private-canary\"\n",
    )
    .unwrap();
    assert_eq!(report(&["--json"])["packages"], serde_json::json!([]));
}

#[cfg(unix)]
#[test]
fn refuses_linked_lockfiles() {
    let _ws = Workspace::new("inventory-symlink");
    fs::create_dir("project").unwrap();
    fs::write(
        "outside",
        r#"{"packages":[{"name":"vendor/private-canary","version":"1.0.0"}],"packages-dev":[]}"#,
    )
    .unwrap();
    std::os::unix::fs::symlink("../outside", "project/composer.lock").unwrap();
    let data = report(&["project", "--json"]);
    assert_ne!(data["status"], "complete");
    assert_eq!(data["packages"], serde_json::json!([]));
}
