use serde_json::{Value, json};
use snipe_code::quality::*;

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("snipe-quality-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn source_standards_count_unicode_and_trailing_lines_across_supported_languages() {
    let f = Fixture::new();
    let extensions = [
        "php", "vue", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "rs", "py", "cs",
        "java",
    ];
    for ext in extensions {
        f.write(&format!("src/code.{ext}"), "é中🙂\r\nx \t\r\n");
    }
    for path in [
        "vendor/a.php",
        "node_modules/a.js",
        "target/a.rs",
        "dist/a.vue",
        "src/gen/a.ts",
        "README.md",
    ] {
        f.write(path, "ignored file \n");
    }
    f.write("src/genuine/app.vue", "\nabcdef\n");
    let mut length = policy("source-line-length", "characters", 6);
    length.exclusions.push("src/gen".into());
    let m = source_metric(&f.0, &length).unwrap();
    assert_eq!(m.files.len(), extensions.len() + 1);
    assert_eq!(m.value, Some(6));
    assert_eq!(m.state, State::Pass);
    assert_eq!(
        serde_json::to_value(&m).unwrap()["evidence"],
        json!({"file":"src/genuine/app.vue","line":2})
    );
    length.exclusions.push("src/genuine/app.vue".into());
    length.threshold = 2;
    let m = source_metric(&f.0, &length).unwrap();
    assert_eq!(m.value, Some(3));
    assert_eq!(m.state, State::Fail);
    let mut trailing = policy("source-trailing-whitespace", "lines", 0);
    trailing.exclusions = length.exclusions;
    let m = source_metric(&f.0, &trailing).unwrap();
    assert_eq!(m.value, Some(extensions.len() as u64));
    assert_eq!(m.state, State::Fail);
    assert_eq!(
        serde_json::to_value(&m).unwrap()["evidence"],
        json!({"file":"src/code.cjs","line":2})
    );
}

#[test]
fn unsupported_or_unreadable_inputs_never_produce_partial_passes() {
    let f = Fixture::new();
    let mut p = policy("source-line-length", "characters", 120);
    f.write("README.md", "ignored");
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Unknown);
    f.write("a.go", "package main");
    f.write("b.js", &"x".repeat(262_145));
    let m = source_metric(&f.0, &p).unwrap();
    assert_eq!(m.state, State::Unknown);
    assert!(m.value.is_none() && m.evidence.is_none() && m.files.is_empty());
    p.exclusions.push("b.js".into());
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Pass);
    std::fs::write(f.0.join("a.go"), [0xff]).unwrap();
    p.unknown = Missing::Fail;
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Fail);
}

#[test]
fn rust_complexity_scores_the_most_complex_function_and_reports_its_location() {
    let f = Fixture::new();
    f.write("a.rs", "fn simple() { let note = \"if && while\"; }\n");
    f.write(
        "src/b.rs",
        "impl A {\n  fn check(a: bool, b: bool, c: bool) {\n    if a && b && c {\n      for n in 0..5 { if n > 2 { break; } }\n    } else if b { return; } else { return; }\n  }\n}",
    );
    // Base 1 + two ifs in the chain + two && + for + nested if.
    for (id, expected, simple) in [
        ("rust-cyclomatic-complexity", 7, 1),
        // if 1 + one && run + for 2 + if 3 + else-if 1 + else 1.
        ("rust-cognitive-complexity", 9, 0),
    ] {
        let mut p = policy(id, "points", expected);
        let m = source_metric(&f.0, &p).unwrap();
        assert_eq!(m.value, Some(expected), "{id}");
        assert_eq!(m.state, State::Pass);
        assert_eq!(
            serde_json::to_value(&m).unwrap()["evidence"],
            json!({"file":"src/b.rs","line":2})
        );
        p.threshold -= 1;
        assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Fail);
        p.exclusions.push("src".into());
        assert_eq!(source_metric(&f.0, &p).unwrap().value, Some(simple));
    }
}

#[test]
fn rust_complexity_keeps_nested_bodies_separate_and_counts_match_alternatives() {
    let f = Fixture::new();
    f.write(
        "lib.rs",
        "mod helpers;\ntrait T { fn check() { if flag { return; } } }",
    );
    f.write(
        "helpers.rs",
        r#"
fn outer() {
    fn inner() { if cond { return; } }
    let next = |item| {
        let Some(n) = item else { return None };
        match n {
            0 => None,
            1 if a || b && c => Some(load()?),
            _ => { while enabled { work(); } None }
        }
    };
    if enabled { next(None); }
}
"#,
    );
    for (id, expected) in [
        // Base, let-else, two alternatives, guard, ||, &&, ?, while.
        ("rust-cyclomatic-complexity", 9),
        // Let-else, match, guard, ||, &&, nested while.
        ("rust-cognitive-complexity", 7),
    ] {
        let m = source_metric(&f.0, &policy(id, "points", expected)).unwrap();
        assert_eq!(m.value, Some(expected));
        assert_eq!(m.evidence.unwrap().line, 4);
    }
}

#[test]
fn rust_complexity_needs_valid_bodies_and_a_supported_corpus() {
    let f = Fixture::new();
    let mut p = policy("rust-cyclomatic-complexity", "points", 10);
    for source in [
        "trait T { fn check(); }",
        "fn broken(",
        "generate!(); fn f() {}",
    ] {
        f.write("lib.rs", source);
        let m = source_metric(&f.0, &p).unwrap();
        assert_eq!(m.state, State::Unknown);
        assert!(m.reason.is_some() && m.evidence.is_none());
    }
    f.write("lib.rs", "fn f() {}");
    f.write("web/page.vue", "<template/>");
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Unknown);
    p.exclusions.push("web".into());
    assert_eq!(source_metric(&f.0, &p).unwrap().value, Some(1));
}

#[test]
fn function_line_golden_boundaries_exclusions_and_unknown() {
    let f = Fixture::new();
    f.write("src/main.rs", "fn main() {\n let x = 1;\n}\n");
    let mut p = policy("rust-function-lines", "lines", 3);
    let m = source_metric(&f.0, &p).unwrap();
    assert_eq!(m.value, Some(3));
    assert_eq!(m.state, State::Pass);
    p.threshold = 2;
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Fail);
    p.threshold = 4;
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Pass);
    f.write("ignored/bad.rs", "not Rust");
    p.exclusions.push("ignored".into());
    assert_eq!(source_metric(&f.0, &p).unwrap().files, ["src/main.rs"]);
    f.write("src/other.py", "print(1)");
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Unknown);
    p.exclusions.push("src".into());
    assert_eq!(source_metric(&f.0, &p).unwrap().value, None);
    let f = Fixture::new();
    f.write(
        "impl.rs",
        "struct A; impl A { fn method() {\n}\n} trait B { fn f() {\n}\n }",
    );
    assert_eq!(
        source_metric(&f.0, &policy("rust-function-lines", "lines", 2))
            .unwrap()
            .value,
        Some(2)
    );
}

fn policy(id: &str, unit: &str, threshold: u64) -> Policy {
    Policy {
        id: id.into(),
        version: 1,
        unit: unit.into(),
        required: true,
        comparison: if id == "lcov-line-coverage" {
            Comparison::Minimum
        } else {
            Comparison::Maximum
        },
        threshold,
        unknown: Missing::Unknown,
        exclusions: vec![],
    }
}
fn config(p: Policy) -> Config {
    Config {
        version: 1,
        enabled: true,
        metrics: vec![p],
    }
}
#[test]
fn config_schema_requires_every_definition_and_roundtrips() {
    let c = config(policy("rust-function-lines", "lines", 20));
    let value = serde_json::to_value(&c).unwrap();
    assert_eq!(parse_config(&value.to_string()).unwrap(), c);
    for field in [
        "id",
        "version",
        "unit",
        "required",
        "comparison",
        "threshold",
        "unknown",
        "exclusions",
    ] {
        let mut v = value.clone();
        v["metrics"][0].as_object_mut().unwrap().remove(field);
        assert!(parse_config(&v.to_string()).is_err(), "{field}");
    }
    for (field, bad) in [
        ("version", json!(2)),
        ("unit", json!("percent")),
        ("exclusions", json!(["../escape"])),
        ("id", json!("magic-score")),
    ] {
        let mut v = value.clone();
        v["metrics"][0][field] = bad;
        assert!(parse_config(&v.to_string()).is_err());
    }
    assert!(parse_config(&json!({"version":1,"metrics":[]}).to_string()).is_err());
    let mut v: Value = value;
    v["extra"] = json!(true);
    assert!(parse_config(&v.to_string()).is_err());
}

#[test]
fn duplicate_blocks_golden_comments_literals_and_exclusions() {
    let f = Fixture::new();
    let code = format!("fn main() {{ {} }}", "let x = 1;".repeat(10));
    f.write("a.rs", &code);
    let mut p = policy("rust-duplicate-blocks", "blocks", 0);
    assert_eq!(source_metric(&f.0, &p).unwrap().value, Some(0));
    f.write("b.rs", &code.replace("let", "/* comment */ let\n"));
    let m = source_metric(&f.0, &p).unwrap();
    assert_eq!(m.value, Some(1));
    assert_eq!(m.state, State::Fail);
    p.threshold = 1;
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Pass);
    p.exclusions.push("b.rs".into());
    assert_eq!(source_metric(&f.0, &p).unwrap().value, Some(0));
    p.exclusions.clear();
    f.write("b.rs", &code.replace("1", "2"));
    assert_eq!(source_metric(&f.0, &p).unwrap().value, Some(0));
    f.write("b.rs", "fn broken(");
    assert_eq!(source_metric(&f.0, &p).unwrap().state, State::Unknown);
}

#[test]
fn coverage_checks_highest_line_even_when_records_are_out_of_order() {
    let f = Fixture::new();
    f.write("a.rs", &"// line\r\n".repeat(4096));
    let p = policy("lcov-line-coverage", "basis-points", 5000);
    let report = f.0.join("lcov.info");
    let mut text = String::from("SF:a.rs\n");
    for line in (1..=4096).rev() {
        text.push_str(&format!("DA:{line},{}\n", line % 2));
    }
    text.push_str("end_of_record\n");
    f.write("lcov.info", &text);
    let metric = coverage_metric(&f.0, &p, Some(&report)).unwrap();
    assert_eq!(metric.value, Some(5000));
    assert_eq!(metric.coverage.unwrap().total_lines, 4096);
    f.write("lcov.info", &text.replace("DA:4096,", "DA:4097,"));
    let invalid = coverage_metric(&f.0, &p, Some(&report)).unwrap();
    assert_eq!(invalid.state, State::Unknown);
    assert_eq!(
        invalid.reason.as_deref(),
        Some("LCOV line outside source file")
    );
}

#[test]
fn coverage_import_valid_paths_provenance_invalid_and_budget() {
    let f = Fixture::new();
    f.write("src/main.rs", "fn main() {\n let x=1;\n}\n");
    let p = policy("lcov-line-coverage", "basis-points", 5000);
    let report = f.0.join("lcov.info");
    let valid = "TN:test\nSF:src/main.rs\nDA:1,1\nDA:2,0\nLF:2\nLH:1\nend_of_record\n";
    f.write("lcov.info", valid);
    let m = coverage_metric(&f.0, &p, Some(&report)).unwrap();
    assert_eq!(m.value, Some(5000));
    assert_eq!(m.state, State::Pass);
    assert_eq!(m.files, ["src/main.rs"]);
    assert_eq!(m.coverage.as_ref().unwrap().payload_sha256.len(), 64);
    assert_eq!(m.coverage.as_ref().unwrap().covered_lines, 1);
    assert_eq!(
        coverage_metric(&f.0, &p, None).unwrap().state,
        State::Unknown
    );
    for text in [
        "<coverage/>",
        "SF:src/main.rs\nDA:1,1",
        "SF:../escape\nDA:1,1\nend_of_record\n",
        "SF:src/main.rs\nDA:999,1\nend_of_record\n",
        "SF:src/main.rs\nDA:1,1\nDA:1,0\nend_of_record\n",
    ] {
        f.write("lcov.info", text);
        assert_eq!(
            coverage_metric(&f.0, &p, Some(&report)).unwrap().state,
            State::Unknown
        );
    }
    f.write("lcov.info", &valid.repeat(2));
    assert_eq!(
        coverage_metric(&f.0, &p, Some(&report)).unwrap().state,
        State::Unknown
    );
    f.write("lcov.info", &"x".repeat(MAX_INPUT as usize + 1));
    assert_eq!(
        coverage_metric(&f.0, &p, Some(&report)).unwrap().state,
        State::Unknown
    );
    f.write("lcov.info", valid);
    let mut excluded = p.clone();
    excluded.exclusions.push("src".into());
    assert_eq!(
        coverage_metric(&f.0, &excluded, Some(&report))
            .unwrap()
            .state,
        State::Unknown
    );
    let abs = f.0.join("src/main.rs").canonicalize().unwrap();
    f.write(
        "lcov.info",
        &valid.replace("src/main.rs", abs.to_str().unwrap()),
    );
    assert_eq!(
        coverage_metric(&f.0, &p, Some(&report)).unwrap().value,
        Some(5000)
    );
}
