use std::path::{Path, PathBuf};

use super::{Finding, read_within_root};
use crate::sast::{PACK_VERSION, SastReport, SastStatus, analyze_rust_source};

pub(super) fn scan(
    root: &Path,
    files: &[PathBuf],
    complete: bool,
    scopes_complete: bool,
    findings: &mut Vec<Finding>,
) -> (Vec<SastReport>, Vec<String>) {
    let mut reports = Vec::new();
    let mut common = complete;
    let mut stack = complete && scopes_complete;
    for file in files {
        let ext = file.extension().and_then(|s| s.to_str()).unwrap_or("");
        let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let env = matches!(name, ".env" | ".env.local");
        let gitignore = name == ".gitignore" && file.parent() == Some(root);
        let backend = matches!(ext, "php" | "go" | "java" | "cs" | "rs");
        let js = matches!(
            ext,
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts"
        );
        let unsupported = matches!(ext, "py" | "c" | "cpp" | "rb" | "swift" | "kt");
        let checked = backend || js || env || gitignore || matches!(ext, "json" | "vue");
        if !checked && !unsupported {
            continue;
        }
        let source = if checked {
            read_within_root(root, file)
        } else {
            None
        };
        if backend || js || unsupported || ext == "vue" {
            let relative = file
                .strip_prefix(root)
                .expect("walk stays in root")
                .to_string_lossy()
                .replace('\\', "/");
            reports.push(match (ext, source.as_deref()) {
                // The Rust adapter enforces its own byte and depth budgets before parsing.
                ("rs", Some(text)) => analyze_rust_source(&relative, text),
                ("rs", None) => unavailable(relative, "rust", SastStatus::Unknown),
                _ => unavailable(relative, "unsupported", SastStatus::Unknown),
            });
        }
        if !checked {
            continue;
        }
        let Some(source) = source else {
            if backend {
                stack = false;
            } else {
                common = false;
            }
            continue;
        };
        if gitignore {
            if !source.contains(".env") {
                findings.push(Finding {
                    severity: "MEDIUM".into(),
                    category: "Git Security".into(),
                    description: ".env files not in .gitignore".into(),
                    file: ".gitignore".into(),
                    line: 0,
                });
            }
            continue;
        }
        for (index, line) in source.lines().enumerate() {
            let mut add = |severity: &str, category: &str, description: &str| {
                findings.push(Finding {
                    severity: severity.into(),
                    category: category.into(),
                    description: description.into(),
                    file: file.display().to_string(),
                    line: index + 1,
                });
            };
            if matches!(ext, "tsx" | "jsx" | "vue")
                && (line.contains("dangerouslySetInnerHTML") || line.contains("v-html"))
            {
                add("MEDIUM", "XSS Risk", "Direct HTML injection detected");
            }
            let lower = line.trim().to_ascii_lowercase();
            let sql = (backend || js || ext == "vue") && sql_risk(&lower, ext);
            let secret = secret_key(&lower, env, ext == "php");
            if backend {
                if sql || secret.is_some() {
                    add(
                        "HIGH",
                        "Stack Source Risk",
                        "Heuristic unsafe query or secret pattern in supported stack source",
                    );
                }
            } else {
                if let Some(key) = secret {
                    add(
                        "HIGH",
                        "Hardcoded Secret",
                        &format!("Potential hardcoded secret: {key}"),
                    );
                }
                if sql {
                    add(
                        "HIGH",
                        "SQL Injection",
                        "Potential SQL injection: string concatenation in query",
                    );
                }
            }
        }
    }
    if !complete {
        reports.push(unavailable(String::new(), "rust", SastStatus::Unknown));
    } else if reports.is_empty() {
        reports.push(unavailable(
            String::new(),
            "rust",
            SastStatus::NotApplicable,
        ));
    }
    let mut groups = Vec::new();
    if common {
        groups.push("common".into());
    }
    if stack {
        groups.push("stack-specific heuristic rules".into());
    }
    (reports, groups)
}

fn unavailable(file: String, language: &str, status: SastStatus) -> SastReport {
    SastReport {
        file,
        status,
        language: language.into(),
        rule_pack_version: PACK_VERSION.into(),
        findings: Vec::new(),
        error: (status == SastStatus::Unknown && language == "rust")
            .then(|| "source unavailable or input budget exceeded".into()),
    }
}

fn is_comment(line: &str) -> bool {
    line.starts_with('#') || line.starts_with("//") || line.starts_with("/*")
}

/// Line heuristic over a lowercased line: a SQL statement assembled from parts.
fn sql_risk(line: &str, ext: &str) -> bool {
    // A whole word, so `querySelector`, `updatedId` and `.delete(` do not count.
    let statement = ["select", "insert", "update", "delete"].iter().any(|verb| {
        line.match_indices(verb).any(|(i, _)| {
            !line[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_')
                && line[i + verb.len()..]
                    .starts_with(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`'))
        })
    });
    if !statement || is_comment(line) {
        return false;
    }
    let go_format = ext == "go"
        && line.contains("sprintf(")
        && (line.contains("%s") || line.contains("%v"))
        && [" from ", " into ", " set "]
            .iter()
            .any(|clause| line.contains(clause));
    if go_format {
        return true;
    }
    if !["query", "sql", "db::", "raw("]
        .iter()
        .any(|context| line.contains(context))
    {
        return false;
    }
    match ext {
        "php" => {
            line.contains('+')
                || [" . ", "'.$", "\".$"].iter().any(|j| line.contains(j))
                // Only double-quoted PHP strings interpolate variables.
                || line
                    .split('"')
                    .skip(1)
                    .step_by(2)
                    .any(|text| text.contains('$'))
        }
        "go" | "java" | "cs" | "rs" => line.contains('+') || line.contains(" . "),
        _ => line.contains('+') || (line.contains("${") && unsafe_template(line)),
    }
}

/// Tagged templates such as ``sql`...` `` and Prisma's ``$queryRaw`...` `` bind their values.
fn unsafe_template(line: &str) -> bool {
    let Some((mut tag, _)) = line.split_once('`') else {
        return false;
    };
    if tag.ends_with('>') {
        tag = tag.split_once('<').map_or(tag, |(head, _)| head);
    }
    !["sql", "$queryraw", "$executeraw"]
        .iter()
        .any(|safe| tag.ends_with(safe))
}

/// Values of `key: value` and `'key' => value` entries that are labels or rules.
fn descriptive_value(key: &str, value: &str, arrow: bool) -> bool {
    let plain = |s: &str| s.replace(['_', '-'], "");
    value.contains(char::is_whitespace)
        || plain(value) == plain(key)
        || (arrow
            && (value.contains('|')
                || [
                    "required",
                    "nullable",
                    "sometimes",
                    "confirmed",
                    "string",
                    "hashed",
                    "encrypted",
                ]
                .contains(&value)))
}

fn secret_key(line: &str, env: bool, php: bool) -> Option<&'static str> {
    if is_comment(line) {
        return None;
    }
    let mut start = 0;
    for (i, op) in line.match_indices(['=', ':']) {
        let mut raw = line[start..i].trim_end();
        start = i + 1;
        // `name: string = "..."` and Go's `name string = "..."` put a type before `=`.
        // Look before any earlier separator: the `:` of an annotation also splits the line.
        let typed = line[..i].trim_end().strip_suffix("string");
        if let Some(head) = typed.filter(|head| op == "=" && head.ends_with([' ', ':'])) {
            raw = head.trim_end().trim_end_matches([':', '?', ' ']);
        }
        let lhs = raw.trim_end_matches(['"', '\'']);
        let key = lhs
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()?;
        // A quoted key closes before the separator, unlike the string "password=".
        if raw == lhs && lhs[..lhs.len() - key.len()].ends_with(['"', '\'', '`']) {
            continue;
        }
        let Some(pattern) = [
            "password",
            "secret",
            "api_key",
            "apikey",
            "token",
            "private_key",
        ]
        .into_iter()
        .find(|pattern| key.ends_with(pattern)) else {
            continue;
        };
        let mut rhs = line[start..].trim_start();
        let arrow = php && op == "=" && rhs.starts_with('>');
        // Go's `:=` assigns; a bare `:` is an object or map entry.
        let entry = arrow || (op == ":" && !rhs.starts_with('='));
        if arrow {
            rhs = rhs[1..].trim_start();
        } else if op == ":" {
            rhs = rhs.strip_prefix('=').unwrap_or(rhs).trim_start();
        }
        let value = match rhs.chars().next() {
            Some(quote @ ('"' | '\'' | '`')) => {
                let Some((value, _)) = rhs[1..].split_once(quote) else {
                    continue;
                };
                value.trim()
            }
            _ if env => rhs.split_whitespace().next().unwrap_or(""),
            _ => continue,
        };
        let ignored = value.is_empty()
            || value.starts_with(['$', '#', '{'])
            || ["process.env", "your-", "placeholder", "example"]
                .iter()
                .any(|s| value.contains(s))
            || (entry && descriptive_value(key, value, arrow));
        if !ignored {
            return Some(pattern);
        }
    }
    None
}
