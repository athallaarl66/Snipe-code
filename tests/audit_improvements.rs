use snipe_code::audit;
use std::{fs, path::PathBuf};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("snipe-audit-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn scan(&self) -> audit::AuditResult {
        audit::run_audit_scan(self.0.to_str().unwrap()).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_completed_heuristic_groups_count_and_vue_is_unsupported() {
    use snipe_code::sast::SastStatus;
    let project = Project::new();
    fs::write(project.0.join("view.vue"), r#"<div v-html="body"/>"#).unwrap();
    fs::write(project.0.join("main.rs"), "fn main() {}").unwrap();
    fs::create_dir(project.0.join("target")).unwrap();
    fs::write(project.0.join("target/skip.js"), [0xff]).unwrap();
    let first = project.scan();
    assert_eq!(
        first.evaluated_rule_groups,
        ["common", "stack-specific heuristic rules"]
    );
    assert!(first.findings.iter().any(|f| f.category == "XSS Risk"));
    assert!(first.sast.iter().any(|r| r.file == "view.vue"
        && r.language == "unsupported"
        && r.status == SastStatus::Unknown));
    assert_eq!(first.sast.len(), 2);
    fs::write(project.0.join("main.rs"), [0xff]).unwrap();
    let partial = project.scan();
    assert_eq!(partial.evaluated_rule_groups, ["common"]);
    assert!(
        partial
            .sast
            .iter()
            .any(|r| r.file == "main.rs" && r.status == SastStatus::Unknown)
    );
    fs::write(project.0.join(".gitignore"), [0xff]).unwrap();
    assert!(project.scan().evaluated_rule_groups.is_empty());
    fs::remove_file(project.0.join("main.rs")).unwrap();
    fs::write(project.0.join("bad.js"), [0xff]).unwrap();
    assert_eq!(
        project.scan().evaluated_rule_groups,
        ["stack-specific heuristic rules"]
    );
}

#[test]
fn secrets_require_a_literal_value_and_never_echo_it() {
    let project = Project::new();
    let marker = uuid::Uuid::new_v4().to_string();
    for (file, text) in [
        (
            "patterns.rs",
            r#"const KEYS: [&str; 3] = ["password=", "api_key=", "token="];"#,
        ),
        (
            "fields.tsx",
            r#"<input name="password" type="password" />
const field = "token";
const passwordLabel = "Password";
const token = process.env.TOKEN || "";
const tokenName = "access_token";
// const password = "disabled";
const secret = "";
const token = getConfig('token');
const fields = { name: 'password', type: 'password' };"#,
        ),
        (
            "form.php",
            r#"<input name="api_key" value="token=">
$token=getenv('TOKEN');"#,
        ),
        (
            ".env.local",
            "API_KEY=your-key-here\nTOKEN=${MY_TOKEN}\nPASSWORD=\n",
        ),
    ] {
        fs::write(project.0.join(file), text).unwrap();
    }
    assert_eq!(project.scan().high, 0);

    for (file, text) in [
        ("app.js", format!("const api_key = '{marker}';")),
        ("app.php", format!("$password = \"{marker}\";")),
        ("app.go", format!("token := \"{marker}\"")),
        ("app.rs", format!("fn demo() {{ let token=\"{marker}\"; }}")),
        ("config.json", format!(r#"{{"access_token":"{marker}"}}"#)),
        (".env", format!("DB_PASSWORD=secret-token-{marker}")),
    ] {
        fs::write(project.0.join(file), text).unwrap();
        let result = project.scan();
        assert_eq!(
            result
                .findings
                .iter()
                .filter(|f| f.file.ends_with(file) && f.severity == "HIGH")
                .count(),
            1,
            "{file}"
        );
        assert!(!audit::render_json(&result).unwrap().contains(&marker));
    }
    let result = project.scan();
    assert_eq!(result.high, 6);
    assert!(
        !audit::render_scan_json(&project.0, result)
            .unwrap()
            .contains(&marker)
    );
}
