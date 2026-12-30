use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use dialoguer::MultiSelect;
use docx_rs::*;
use printpdf::*;
use serde::{Deserialize, Serialize};

use crate::date;
use crate::history::{ScanEnvelope, ScanResult};

mod checks;
mod coverage;
mod sarif;

/// Directories no traversal descends into: dependencies, build output, generated
/// reports. Hidden directories are skipped as well. Shared by the audit walkers and
/// the analysis walkers so one edit keeps both views of a project in step.
pub(crate) const EXCLUDED_DIRS: &[&str] = &[
    "node_modules",
    "vendor",
    "target",
    "dist",
    "build",
    "bin",
    "obj",
    "out",
    "coverage",
    "reports",
];

/// True for a directory every traversal skips. Hidden directories are skipped,
/// and `bin`/`obj` are build output everywhere except below a source directory:
/// `src/bin` is where a Rust crate keeps its additional binaries.
pub(crate) fn is_excluded_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|name| name.to_string_lossy()) else {
        return false;
    };
    if name.starts_with('.') {
        return true;
    }
    if !EXCLUDED_DIRS.contains(&name.as_ref()) {
        return false;
    }
    let under_source = path
        .parent()
        .and_then(|parent| parent.file_name())
        .is_some_and(|parent| parent == "src");
    !(under_source && matches!(name.as_ref(), "bin" | "obj"))
}

fn is_within_root(root: &Path, candidate: &Path) -> bool {
    let Ok(root) = fs::canonicalize(root) else {
        return false;
    };
    fs::canonicalize(candidate).is_ok_and(|resolved| resolved.starts_with(root))
}

#[cfg(test)]
mod root_boundary_tests {
    use super::is_within_root;
    use std::fs;

    #[test]
    fn canonical_boundary_rejects_sibling_and_parent_escape() {
        let base =
            std::env::temp_dir().join(format!("snipe-audit-boundary-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let root = base.join("project");
        let sibling = base.join("project-other");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&sibling).unwrap();
        fs::write(root.join("inside.js"), "inside").unwrap();
        fs::write(sibling.join("outside.js"), "outside").unwrap();
        assert!(is_within_root(&root, &root.join("inside.js")));
        assert!(!is_within_root(&root, &sibling.join("outside.js")));
        assert!(!is_within_root(
            &root,
            &root.join("../project-other/outside.js")
        ));
        fs::remove_dir_all(base).unwrap();
    }
}

fn is_safe_entry(root: &Path, candidate: &Path) -> bool {
    use std::path::Component;

    let Ok(relative) = candidate.strip_prefix(root) else {
        return false;
    };
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return false;
        };
        current.push(name);
        let Ok(metadata) = fs::symlink_metadata(&current) else {
            return false;
        };
        if metadata.file_type().is_symlink() {
            return false;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return false;
            }
        }
    }
    is_within_root(root, candidate)
}

pub(crate) fn read_within_root(root: &Path, file: &Path) -> Option<String> {
    if !is_safe_entry(root, file) {
        return None;
    }
    fs::read_to_string(file).ok()
}

pub(crate) fn read_bounded_within_root(root: &Path, file: &Path, max_bytes: u64) -> Option<String> {
    use std::io::Read;
    if !is_safe_entry(root, file) {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(file)
        .ok()?
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > max_bytes {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Select audit report formats; cancellation leaves the target unchanged.
pub fn select_export_formats() -> Result<Option<Vec<String>>, String> {
    let options = ["Markdown (.md)", "PDF (.pdf)", "DOCX (.docx)"];
    let ids = ["md", "pdf", "docx"];

    loop {
        let picked = MultiSelect::new()
            .with_prompt(
                "Select report formats (arrows move, Space selects, Enter confirms, Esc cancels)",
            )
            .items(&options)
            .defaults(&[true, false, false])
            .interact_opt()
            .map_err(|error| format!("Failed to read format selection: {error}"))?;

        let Some(picked) = picked else {
            return Ok(None);
        };

        if picked.is_empty() {
            println!("Select at least one report format.");
            continue;
        }
        return Ok(Some(picked.iter().map(|&i| ids[i].to_string()).collect()));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditResult {
    #[serde(default)]
    pub exported_files: Vec<String>,
    pub findings: Vec<Finding>,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub highest_severity: Option<String>,
    pub policy_failed: bool,
    pub detected_scopes: Vec<String>,
    pub evaluated_rule_groups: Vec<String>,
    pub exclusions: Vec<String>,
    #[serde(default)]
    pub sast: Vec<crate::sast::SastReport>,
    #[serde(default)]
    pub sca: Option<crate::sca::Report>,
}

pub fn run_audit(project_path: &str, export_format: &str) -> Result<Vec<String>, String> {
    Ok(run_audit_report(project_path, export_format)?.exported_files)
}

pub fn run_audit_scan(project_path: &str) -> Result<AuditResult, String> {
    let path = Path::new(project_path);
    if !path.is_dir() {
        return Err(format!("Folder '{}' does not exist", project_path));
    }
    let root = fs::canonicalize(path).map_err(|error| error.to_string())?;
    let mut findings = Vec::new();
    let mut files = Vec::new();
    let complete = walk_files_from(&root, &root, &mut files);
    files.sort();
    let (detected_scopes, scopes_complete) = scopes_from_files(&root, &files);
    let (sast, evaluated_rule_groups) =
        checks::scan(&root, &files, complete, scopes_complete, &mut findings);
    check_security_configs(&root, &mut findings);
    for report in &sast {
        for finding in &report.findings {
            findings.push(Finding {
                severity: finding.severity.clone(),
                category: "Static Analysis".to_string(),
                description: format!("Candidate static analysis finding: {}", finding.rule_id),
                file: finding.file.clone(),
                line: finding.line,
            });
        }
    }
    let high = findings.iter().filter(|f| f.severity == "HIGH").count();
    let medium = findings.iter().filter(|f| f.severity == "MEDIUM").count();
    let low = findings.iter().filter(|f| f.severity == "LOW").count();
    let highest_severity = if high > 0 {
        Some("HIGH")
    } else if medium > 0 {
        Some("MEDIUM")
    } else if low > 0 {
        Some("LOW")
    } else {
        None
    };
    Ok(AuditResult {
        exported_files: Vec::new(),
        sast,
        sca: Some(crate::sca::analyze(&root, None, crate::sca::now())),
        findings,
        high,
        medium,
        low,
        highest_severity: highest_severity.map(str::to_string),
        policy_failed: high > 0,
        detected_scopes,
        evaluated_rule_groups,
        exclusions: vec![
            ".git, node_modules, vendor, target, dist, build, reports, symlinked directories"
                .to_string(),
        ],
    })
}

pub fn run_audit_report(project_path: &str, export_format: &str) -> Result<AuditResult, String> {
    let formats = validate_formats(export_format)?;
    let path = Path::new(project_path);
    let mut result = run_audit_scan(project_path)?;
    let scan = ScanEnvelope::from_audit(path, result.clone())?;
    for format in formats {
        let filename = format!("Audit_Report.{format}");
        let output = path.join(&filename);
        write_report(&format, &scan.result, &output)?;
        result.exported_files.push(filename);
    }
    Ok(result)
}

fn validate_formats(value: &str) -> Result<Vec<String>, String> {
    let mut formats = Vec::new();
    for token in value.split(',').map(str::trim) {
        if token.is_empty() {
            return Err("export format contains an empty token".to_string());
        }
        if !matches!(token, "md" | "pdf" | "docx" | "sarif") {
            return Err(format!("unsupported export format: {token}"));
        }
        if !formats.iter().any(|format| format == token) {
            formats.push(token.to_string());
        }
    }
    if formats.is_empty() {
        return Err("at least one export format is required".to_string());
    }
    Ok(formats)
}

pub(crate) fn detect_scopes(path: &Path) -> Vec<String> {
    scopes_from_files(path, &walk_files(path)).0
}

fn write_report(format: &str, result: &ScanResult, path: &Path) -> Result<(), String> {
    match format {
        "md" => fs::write(path, generate_markdown(result)).map_err(|e| e.to_string()),
        "pdf" => generate_pdf(result, path),
        "docx" => generate_docx(result, path),
        "sarif" => fs::write(path, sarif::render(result)).map_err(|e| e.to_string()),
        _ => unreachable!("formats validated before export"),
    }
}

fn scopes_from_files(path: &Path, files: &[PathBuf]) -> (Vec<String>, bool) {
    let mut complete = true;
    let mut scopes = vec!["common".to_string()];
    if is_safe_entry(path, &path.join("frontend/package.json")) {
        scopes.push("frontend".to_string());
    }
    if is_safe_entry(path, &path.join("backend/go.mod")) {
        scopes.push("backend:go".to_string());
    }
    if is_safe_entry(path, &path.join("backend/package.json")) {
        scopes.push("backend:node".to_string());
    }
    if is_safe_entry(path, &path.join("backend/pom.xml")) {
        scopes.push("backend:java".to_string());
    }
    let backend = path.join("backend");
    if files.iter().any(|file| {
        file.parent() == Some(&backend) && file.extension().is_some_and(|ext| ext == "csproj")
    }) {
        scopes.push("backend:dotnet".to_string());
    }
    if is_safe_entry(path, &path.join("backend/composer.json")) {
        scopes.push("backend:php".to_string());
    }
    for manifest in files.iter().filter(|file| {
        matches!(
            file.file_name().and_then(|n| n.to_str()),
            Some("package.json" | "composer.json" | "go.mod" | "pom.xml" | "Cargo.toml")
        )
    }) {
        let Some(text) = read_within_root(path, manifest) else {
            complete = false;
            continue;
        };
        let text = text.to_lowercase();
        let identity = if manifest.file_name().is_some_and(|name| name == "go.mod") {
            "go"
        } else if manifest.file_name().is_some_and(|name| name == "pom.xml") {
            if text.contains("spring") {
                "java:spring"
            } else {
                "java"
            }
        } else if manifest
            .file_name()
            .is_some_and(|name| name == "composer.json")
        {
            if text.contains("laravel") {
                "php:laravel"
            } else {
                "php"
            }
        } else if manifest
            .file_name()
            .is_some_and(|name| name == "Cargo.toml")
        {
            "rust"
        } else if text.contains("nuxt") {
            "javascript:nuxt"
        } else if text.contains("vue") {
            "javascript:vue"
        } else if text.contains("react") {
            "javascript:react"
        } else {
            "javascript/typescript"
        };
        let label = format!(
            "{} ({})",
            identity,
            manifest.parent().unwrap_or(path).display()
        );
        if !scopes.contains(&label) {
            scopes.push(label);
        }
    }
    (scopes, complete)
}

pub(crate) fn find_named_files(root: &Path, names: &[&str]) -> Vec<std::path::PathBuf> {
    walk_files(root)
        .into_iter()
        .filter(|file| {
            file.file_name()
                .is_some_and(|name| names.contains(&name.to_string_lossy().as_ref()))
        })
        .collect()
}

/// One audit result. Public because the structured report serializes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: String,
    pub category: String,
    pub description: String,
    pub file: String,
    pub line: usize,
}

/// The audit result as structured data: contexts, findings with severity and
/// location, totals, and the files the human-readable report was written to.
pub fn render_json(result: &AuditResult) -> Result<String, String> {
    serde_json::to_string_pretty(result).map_err(|error| error.to_string())
}

pub fn render_scan_json(root: &Path, result: AuditResult) -> Result<String, String> {
    let envelope = crate::history::ScanEnvelope::from_audit(root, result)?;
    serde_json::to_string_pretty(&envelope).map_err(|error| error.to_string())
}

pub fn export_scan_json(input: &Path, formats: &str, output: &Path) -> Result<Vec<String>, String> {
    let formats = validate_formats(formats)?;
    let scan = crate::history::read_scan(input)?;
    if !output.is_dir() {
        return Err(format!(
            "output directory does not exist: {}",
            output.display()
        ));
    }
    for format in &formats {
        let path = output.join(format!("Audit_Report.{format}"));
        if path.symlink_metadata().is_ok() {
            return Err(format!("output already exists: {}", path.display()));
        }
    }
    let mut exported = Vec::new();
    for format in formats {
        let path = output.join(format!("Audit_Report.{format}"));
        write_report(&format, &scan.result, &path)?;
        exported.push(path.display().to_string());
    }
    Ok(exported)
}

pub fn validate_export_formats(value: &str) -> Result<(), String> {
    validate_formats(value).map(|_| ())
}

pub fn validate_audit_args(args: &[String]) -> Result<(), String> {
    let mut path_seen = false;
    let mut export_seen = false;
    let mut json_seen = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--export" => {
                if export_seen {
                    return Err("duplicate --export".to_string());
                }
                export_seen = true;
                let Some(value) = args.get(i + 1) else {
                    return Err("missing value for --export".to_string());
                };
                validate_formats(value)?;
                i += 2;
            }
            "--json" => {
                if json_seen {
                    return Err("duplicate --json".to_string());
                }
                json_seen = true;
                i += 1;
            }
            token if token.starts_with('-') => return Err(format!("unknown option {token}")),
            _ if path_seen => return Err("multiple audit paths".to_string()),
            _ => {
                path_seen = true;
                i += 1;
            }
        }
    }
    Ok(())
}

// === CHECKS ===

fn check_security_configs(path: &Path, findings: &mut Vec<Finding>) {
    if !path.join(".env.example").exists() {
        findings.push(Finding {
            severity: "LOW".to_string(),
            category: "Security Config".to_string(),
            description: "Missing .env.example file".to_string(),
            file: ".env.example".to_string(),
            line: 0,
        });
    }

    if !path.join(".gitignore").exists() {
        findings.push(Finding {
            severity: "MEDIUM".to_string(),
            category: "Security Config".to_string(),
            description: "Missing .gitignore file".to_string(),
            file: ".gitignore".to_string(),
            line: 0,
        });
    }
}

/// Every file under `path` that is not inside an excluded directory. The single
/// traversal shared by the audit and by the analysis report; callers filter.
pub(crate) fn walk_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    walk_files_from(root, root, &mut files);
    files
}

fn walk_files_from(root: &Path, path: &Path, files: &mut Vec<PathBuf>) -> bool {
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    let mut complete = true;
    for entry in entries {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let Ok(metadata) = entry.metadata() else {
            complete = false;
            continue;
        };
        if metadata.is_symlink() {
            continue;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x0400 != 0 {
                continue;
            }
        }
        let candidate = entry.path();
        if metadata.is_dir() && is_excluded_dir(&candidate) {
            continue;
        }
        if !is_within_root(root, &candidate) {
            complete = false;
        } else if metadata.is_dir() {
            complete &= walk_files_from(root, &candidate, files);
        } else if metadata.is_file() {
            files.push(candidate);
        } else {
            complete = false;
        }
    }
    complete
}

pub(crate) fn find_files(path: &Path, extension: &str) -> Vec<std::path::PathBuf> {
    let wanted = extension.trim_start_matches('.');
    walk_files(path)
        .into_iter()
        .filter(|file| {
            file.extension()
                .is_some_and(|found| found.to_string_lossy() == wanted)
        })
        .collect()
}

// === EXPORT: MARKDOWN ===

fn generate_markdown(result: &ScanResult) -> String {
    let findings = &result.findings;
    let scopes = &result.detected_scopes;
    let mut report = String::new();

    report.push_str("# Security Audit Report\n\n");
    report.push_str("**Generated by:** SNIPE-CODE CLI\n");
    report.push_str(&format!("**Date:** {}\n", date::real_date_yyyymmdd()));
    report.push_str(&format!("**Total Findings:** {}\n\n", findings.len()));
    report.push_str(&format!(
        "**Detected contexts:** {}\n",
        if scopes.is_empty() {
            "unknown".to_string()
        } else {
            scopes.join(", ")
        }
    ));
    report.push_str("\n**Rule coverage:**\n\n");
    for line in coverage::lines(result) {
        report.push_str(&format!("- {line}\n"));
    }
    report.push('\n');
    let (high, medium, low) = (result.high, result.medium, result.low);

    report.push_str("## Summary\n\n");
    report.push_str(&format!("- HIGH: {}\n", high));
    report.push_str(&format!("- MEDIUM: {}\n", medium));
    report.push_str(&format!("- LOW: {}\n\n", low));

    if findings.is_empty() {
        report.push_str("## No findings detected by evaluated rules\n\n");
        report.push_str("No findings detected by evaluated rules. Heuristic checks do not prove complete security.\n");
    } else {
        report.push_str("## Findings\n\n");
        for (i, finding) in findings.iter().enumerate() {
            report.push_str(&format!(
                "### {}. {} [{}]\n",
                i + 1,
                finding.category,
                finding.severity
            ));
            report.push_str(&format!(
                "**File:** `{}` (line {})\n",
                finding.file, finding.line
            ));
            report.push_str(&format!("**Description:** {}\n\n", finding.description));
        }
    }

    report.push_str("---\n");
    report.push_str("*Report generated by SNIPE-CODE CLI*\n");

    report
}

// === EXPORT: PDF ===

fn generate_pdf(result: &ScanResult, output_path: &Path) -> Result<(), String> {
    let findings = &result.findings;
    let scopes = &result.detected_scopes;
    let (doc, page, layer) =
        PdfDocument::new("Security Audit Report", Mm(210.0), Mm(297.0), "Report");
    let mut current_layer = doc.get_page(page).get_layer(layer);
    let font = doc
        .add_builtin_font(BuiltinFont::Courier)
        .map_err(|error| error.to_string())?;
    let mut y = 272.0;

    // Courier's fixed 0.6em advance keeps 70 characters at 11pt inside 20mm margins.
    // ponytail: unsupported WinAnsi characters are escaped; embed a Unicode font for glyphs.
    let mut write = |text: &str, size: f32| {
        for input_line in text.split('\n') {
            let mut visible = String::new();
            for ch in input_line.chars() {
                let encoded = printpdf::lopdf::Document::encode_text(
                    Some("WinAnsiEncoding"),
                    &ch.to_string(),
                );
                let decoded =
                    printpdf::lopdf::Document::decode_text(Some("WinAnsiEncoding"), &encoded);
                if decoded == ch.to_string() && !ch.is_control() {
                    visible.push(ch);
                } else {
                    visible.push_str(&format!("\\u{{{:X}}}", ch as u32));
                }
            }
            let chars: Vec<char> = visible.chars().collect();
            for chunk in chars.chunks(70) {
                if y < 30.0 {
                    current_layer.use_text(
                        "Report generated by SNIPE-CODE CLI",
                        8.0,
                        Mm(20.0),
                        Mm(20.0),
                        &font,
                    );
                    let (page, layer) = doc.add_page(Mm(210.0), Mm(297.0), "Report");
                    current_layer = doc.get_page(page).get_layer(layer);
                    y = 272.0;
                }
                current_layer.use_text(
                    chunk.iter().collect::<String>(),
                    size,
                    Mm(20.0),
                    Mm(y),
                    &font,
                );
                y -= 6.0;
            }
        }
    };

    write("Security Audit Report", 11.0);
    write("Generator: SNIPE-CODE CLI", 9.0);
    write(&format!("Date: {}", date::real_date_yyyymmdd()), 9.0);
    write(
        &format!(
            "Contexts: {}",
            if scopes.is_empty() {
                "unknown".to_string()
            } else {
                scopes.join(", ")
            }
        ),
        9.0,
    );
    write(&format!("Total Findings: {}", findings.len()), 9.0);
    let (high, medium, low) = (result.high, result.medium, result.low);
    write("Summary", 11.0);
    write(
        &format!("HIGH: {high}  |  MEDIUM: {medium}  |  LOW: {low}"),
        9.0,
    );
    write("Rule coverage", 11.0);
    for line in coverage::lines(result) {
        write(&line, 9.0);
    }
    if findings.is_empty() {
        write("No findings detected by evaluated rules", 11.0);
        write("Heuristic checks do not prove complete security.", 9.0);
    } else {
        write("Findings", 11.0);
        for (i, finding) in findings.iter().enumerate() {
            write(
                &format!("{}. {} [{}]", i + 1, finding.category, finding.severity),
                11.0,
            );
            write(
                &format!("File: {} (line {})", finding.file, finding.line),
                9.0,
            );
            write(&format!("Description: {}", finding.description), 9.0);
        }
    }
    current_layer.use_text(
        "Report generated by SNIPE-CODE CLI",
        8.0,
        Mm(20.0),
        Mm(20.0),
        &font,
    );
    let file = fs::File::create(output_path).map_err(|error| error.to_string())?;
    doc.save(&mut BufWriter::new(file))
        .map_err(|error| error.to_string())?;
    Ok(())
}

// === EXPORT: DOCX ===

fn generate_docx(result: &ScanResult, output_path: &Path) -> Result<(), String> {
    let findings = &result.findings;
    let scopes = &result.detected_scopes;
    let (high, medium, low) = (result.high, result.medium, result.low);

    let doc = Docx::new()
        .add_paragraph(
            Paragraph::new().add_run(Run::new().add_text("Security Audit Report").bold().size(36)),
        )
        .add_paragraph(
            Paragraph::new().add_run(
                Run::new()
                    .add_text("Generated by: SNIPE-CODE CLI".to_string())
                    .size(20),
            ),
        )
        .add_paragraph(
            Paragraph::new().add_run(
                Run::new()
                    .add_text(format!("Date: {}", date::real_date_yyyymmdd()))
                    .size(20),
            ),
        )
        .add_paragraph(
            Paragraph::new().add_run(
                Run::new()
                    .add_text(format!("Total Findings: {}", findings.len()))
                    .size(20),
            ),
        )
        .add_paragraph(
            Paragraph::new().add_run(
                Run::new()
                    .add_text(format!(
                        "Contexts: {}",
                        if scopes.is_empty() {
                            "unknown".to_string()
                        } else {
                            scopes.join(", ")
                        }
                    ))
                    .size(18),
            ),
        )
        .add_paragraph(Paragraph::new())
        .add_paragraph(Paragraph::new().add_run(Run::new().add_text("Summary").bold().size(28)))
        .add_paragraph(
            Paragraph::new().add_run(
                Run::new()
                    .add_text(format!(
                        "HIGH: {}  |  MEDIUM: {}  |  LOW: {}",
                        high, medium, low
                    ))
                    .size(20),
            ),
        )
        .add_paragraph(Paragraph::new());

    let mut doc = doc.add_paragraph(
        Paragraph::new().add_run(Run::new().add_text("Rule coverage").bold().size(28)),
    );
    for line in coverage::lines(result) {
        doc = doc.add_paragraph(Paragraph::new().add_run(Run::new().add_text(line).size(18)));
    }
    let doc = if findings.is_empty() {
        doc.add_paragraph(
            Paragraph::new().add_run(
                Run::new()
                    .add_text("No findings detected by evaluated rules")
                    .bold()
                    .size(24),
            ),
        )
        .add_paragraph(
            Paragraph::new().add_run(
                Run::new()
                    .add_text("Heuristic checks do not prove complete security.")
                    .size(20),
            ),
        )
    } else {
        let mut doc = doc.add_paragraph(
            Paragraph::new().add_run(Run::new().add_text("Findings").bold().size(28)),
        );

        for (i, finding) in findings.iter().enumerate() {
            doc = doc
                .add_paragraph(
                    Paragraph::new().add_run(
                        Run::new()
                            .add_text(format!(
                                "{}. {} [{}]",
                                i + 1,
                                finding.category,
                                finding.severity
                            ))
                            .bold()
                            .size(22),
                    ),
                )
                .add_paragraph(
                    Paragraph::new().add_run(
                        Run::new()
                            .add_text(format!("File: {} (line {})", finding.file, finding.line))
                            .size(18),
                    ),
                )
                .add_paragraph(
                    Paragraph::new().add_run(
                        Run::new()
                            .add_text(format!("Description: {}", finding.description))
                            .size(18),
                    ),
                )
                .add_paragraph(Paragraph::new());
        }

        doc
    };

    let doc = doc.add_paragraph(
        Paragraph::new().add_run(
            Run::new()
                .add_text("Report generated by SNIPE-CODE CLI")
                .size(16)
                .italic(),
        ),
    );

    let file = fs::File::create(output_path).map_err(|e| e.to_string())?;
    doc.build().pack(file).map_err(|e| e.to_string())?;

    Ok(())
}
