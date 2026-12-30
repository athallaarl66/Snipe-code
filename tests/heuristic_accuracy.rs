//! Paired positive/negative corpus for the line heuristics. All values are synthetic.
use snipe_code::audit;
use std::fs;

/// Scans one synthetic file and reports whether any HIGH finding points at it.
fn flagged(name: &str, source: &str) -> bool {
    let root = std::env::temp_dir().join(format!("snipe-accuracy-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    fs::write(root.join(name), source).unwrap();
    let result = audit::run_audit_scan(root.to_str().unwrap()).unwrap();
    fs::remove_dir_all(&root).unwrap();
    result
        .findings
        .iter()
        .any(|f| f.severity == "HIGH" && f.file.ends_with(name))
}

fn check(expected: bool, cases: &[(&str, &str)]) {
    let wrong: Vec<_> = cases
        .iter()
        .filter(|(name, source)| flagged(name, source) != expected)
        .collect();
    assert!(wrong.is_empty(), "expected flagged={expected}: {wrong:#?}");
}

#[test]
fn identifiers_containing_sql_verbs_are_not_sql() {
    check(
        false,
        &[
            ("dom.ts", "const el = document.querySelector('#row-' + id);"),
            (
                "dom.vue",
                "const el = root.querySelectorAll('.item-' + kind);",
            ),
            ("cache.ts", "queryClient.setData(updatedKey + suffix);"),
            ("params.js", "queryParams.delete(prefix + name);"),
            (
                "note.go",
                "// query := \"SELECT * FROM users WHERE id=\" + id",
            ),
        ],
    );
}

#[test]
fn interpolated_and_concatenated_sql_is_flagged() {
    check(
        true,
        &[
            (
                "a.ts",
                "await db.query(`SELECT * FROM users WHERE id = ${id}`);",
            ),
            (
                "b.ts",
                "await prisma.$queryRawUnsafe(`SELECT * FROM users WHERE id = ${id}`);",
            ),
            ("c.vue", "db.query(\"SELECT * FROM users WHERE id=\" + id);"),
            ("d.mjs", "db.query(\"SELECT * FROM users WHERE id=\" + id);"),
            ("e.cts", "db.query(\"DELETE FROM users WHERE id=\" + id);"),
            (
                "f.php",
                "<?php DB::select(\"select * from users where id = $id\");",
            ),
            (
                "g.php",
                "<?php $q->whereRaw(\"id in (select id from t where a = {$a})\");",
            ),
            (
                "h.php",
                "<?php $pdo->query('SELECT * FROM users WHERE id='.$id);",
            ),
            (
                "i.go",
                "q := fmt.Sprintf(\"SELECT * FROM users WHERE id = %s\", id)",
            ),
            (
                "j.go",
                "rows, _ := db.Query(\"SELECT * FROM users WHERE id=\" + id)",
            ),
        ],
    );
}

#[test]
fn parameterized_sql_is_not_flagged() {
    check(
        false,
        &[
            (
                "a.ts",
                "await db.query(\"SELECT * FROM users WHERE id = $1\", [id]);",
            ),
            ("b.ts", "await sql`SELECT * FROM users WHERE id = ${id}`;"),
            (
                "c.ts",
                "await prisma.$queryRaw<User[]>`SELECT * FROM users WHERE id = ${id}`;",
            ),
            (
                "d.php",
                "<?php DB::select('select * from users where id = ?', [$id]);",
            ),
            (
                "e.php",
                "<?php DB::select(\"select * from users where id = :id\", ['id' => $id]);",
            ),
            (
                "f.go",
                "rows, _ := db.Query(\"SELECT * FROM users WHERE id = $1\", id)",
            ),
            ("g.go", "msg := fmt.Sprintf(\"user %s not found\", id)"),
        ],
    );
}

#[test]
fn literal_secrets_behind_types_arrows_and_vue_are_flagged() {
    check(
        true,
        &[
            ("a.ts", "const apiKey: string = \"k9f2c1a7\";"),
            ("b.ts", "private readonly token?: string = 'k9f2c1a7';"),
            ("c.go", "const apiKey string = \"k9f2c1a7\""),
            ("d.go", "var dbPassword string = \"k9f2c1a7\""),
            ("e.php", "<?php return ['password' => 'k9f2c1a7'];"),
            ("f.php", "<?php $config = ['api_key' => \"k9f2c1a7\"];"),
            (
                "g.vue",
                "<script setup>\nconst token = 'k9f2c1a7'\n</script>",
            ),
            ("h.go", "token := \"correct horse battery\""),
        ],
    );
}

#[test]
fn validation_rules_labels_and_references_are_not_secrets() {
    check(
        false,
        &[
            (
                "a.php",
                "<?php $rules = ['password' => 'required|string|min:8'];",
            ),
            ("b.php", "<?php $casts = ['password' => 'hashed'];"),
            (
                "c.php",
                "<?php return ['password' => 'The password is incorrect.'];",
            ),
            (
                "d.php",
                "<?php $map = ['current_password' => 'current_password'];",
            ),
            (
                "e.php",
                "<?php return ['password' => env('DB_PASSWORD', '')];",
            ),
            (
                "f.vue",
                "<script>\nconst labels = { password: 'Kata sandi' }\n</script>",
            ),
            ("g.json", "{\"password\": \"Kata sandi\"}"),
            ("h.ts", "const token: string = process.env.TOKEN ?? \"\";"),
            ("i.ts", "const next = token => \"Bearer\";"),
            (
                "j.vue",
                "<input type=\"password\" autocomplete=\"current-password\">",
            ),
        ],
    );
}
