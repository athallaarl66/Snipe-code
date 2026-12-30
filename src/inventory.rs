//! Offline inventory of package coordinates recorded in root-level project files.
use crate::{audit, sca};
use serde::Serialize;
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::Path};

pub const HELP: &str = "\
Usage: snipe-code inventory [PATH] [--json|--cyclonedx]

List local dependencies in a project directory (default: current directory).
Reads root-level composer.lock, Cargo.lock, go.mod and npm package-lock.json v3.
Go requirements are declarations only. No installs, network or vulnerability checks.
--json        Print inventory and per-file coverage.
--cyclonedx   Print a CycloneDX 1.5 JSON SBOM with coverage metadata.";

const COVERAGE: &str = "Recognized root files only; completeness covers recorded package coordinates, not installed or deployed dependencies.";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PACKAGES: usize = 20_000;

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Package {
    ecosystem: &'static str,
    name: String,
    version: String,
    scope: &'static str,
}

#[derive(Serialize)]
struct Source {
    file: &'static str,
    status: &'static str,
    detail: &'static str,
}

#[derive(Serialize)]
struct Inventory {
    status: &'static str,
    coverage: &'static str,
    vulnerability_assessment: &'static str,
    sources: Vec<Source>,
    packages: Vec<Package>,
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut path = None;
    let mut format = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            flag @ ("--json" | "--cyclonedx") if format.is_none() => format = Some(flag),
            p if !p.starts_with('-') && path.is_none() => path = Some(p),
            _ => return Err("Usage: snipe-code inventory [PATH] [--json|--cyclonedx]".into()),
        }
    }
    let path = path.unwrap_or(".");
    if (path.starts_with(['/', '\\']) && path[1..].starts_with(['/', '\\'])) || path.contains("://")
    {
        return Err("inventory requires a local project directory".into());
    }
    let root = Path::new(path);
    if !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err("inventory requires an accessible project directory".into());
    }
    let data = collect(root);
    match format {
        Some("--json") => println!(
            "{}",
            serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?
        ),
        Some("--cyclonedx") => println!("{:#}", cyclonedx(&data)),
        _ => {
            println!(
                "Dependency inventory: {} ({} packages)",
                data.status,
                data.packages.len()
            );
            println!("{COVERAGE}\nNo vulnerability assessment performed.");
            for source in &data.sources {
                println!("{}: {} ({})", source.file, source.status, source.detail);
            }
            for p in &data.packages {
                println!("{} {}@{} [{}]", p.ecosystem, p.name, p.version, p.scope);
            }
        }
    }
    Ok(())
}

fn collect(root: &Path) -> Inventory {
    let mut sources = Vec::new();
    let mut packages = Vec::new();
    for (file, fallback) in [
        ("composer.lock", "composer.json"),
        ("Cargo.lock", "Cargo.toml"),
        ("go.mod", "go.sum"),
        ("package-lock.json", "package.json"),
    ] {
        let path = root.join(file);
        let meta = fs::symlink_metadata(&path);
        if matches!(&meta, Err(e) if e.kind() == ErrorKind::NotFound) {
            if !matches!(fs::symlink_metadata(root.join(fallback)), Err(e) if e.kind() == ErrorKind::NotFound)
            {
                sources.push(Source {
                    file: fallback,
                    status: "unsupported",
                    detail: "corresponding lockfile or go.mod missing",
                });
            }
            continue;
        }
        let text = meta
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_BYTES)
            .and_then(|_| audit::read_bounded_within_root(root, &path, MAX_BYTES));
        let (status, detail) = match (file, text.as_deref()) {
            (_, None) => ("partial", "unsafe, unreadable or exceeds 4 MiB"),
            ("composer.lock", Some(text)) => composer(text, &mut packages),
            ("Cargo.lock", Some(text)) => cargo(text, &mut packages),
            ("go.mod", Some(text)) => go(text, &mut packages),
            (_, Some(text)) => npm(root, text, &mut packages),
        };
        sources.push(Source {
            file,
            status,
            detail,
        });
    }
    for file in [
        "yarn.lock",
        "pnpm-lock.yaml",
        "npm-shrinkwrap.json",
        "bun.lock",
        "bun.lockb",
        "requirements.txt",
        "pyproject.toml",
        "poetry.lock",
        "uv.lock",
        "Gemfile.lock",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "packages.lock.json",
        "go.work",
    ] {
        if !matches!(fs::symlink_metadata(root.join(file)), Err(e) if e.kind() == ErrorKind::NotFound)
        {
            sources.push(Source {
                file,
                status: "unsupported",
                detail: "format not supported",
            });
        }
    }
    packages.sort_unstable();
    // A hoisted npm dependency may also occur transitively. Sorting keeps direct first.
    packages.dedup_by(|a, b| {
        a.ecosystem == b.ecosystem
            && a.name == b.name
            && a.version == b.version
            && (a.scope == b.scope || a.ecosystem == "npm")
    });
    let status = if sources.iter().all(|s| s.status == "unsupported") {
        "unsupported"
    } else if sources.iter().all(|s| s.status == "complete") {
        "complete"
    } else {
        "partial"
    };
    Inventory {
        status,
        coverage: COVERAGE,
        vulnerability_assessment: "not_performed",
        sources,
        packages,
    }
}

type Coverage = (&'static str, &'static str);
const INVALID: Coverage = ("partial", "malformed, unsupported or over budget records");

fn segment(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn add(
    packages: &mut Vec<Package>,
    ecosystem: &'static str,
    name: &str,
    version: &str,
    scope: &'static str,
) -> bool {
    if packages.len() >= MAX_PACKAGES
        || name.len() > 256
        || version.len() > 128
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b))
    {
        return false;
    }
    let core = version
        .strip_prefix('v')
        .unwrap_or(version)
        .split(['-', '+'])
        .next()
        .unwrap_or_default();
    let numeric = core
        .split('.')
        .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
    let triple = numeric && core.split('.').count() == 3;
    let valid = match ecosystem {
        "composer" => {
            name.split('/').count() == 2
                && name.split('/').all(segment)
                && (numeric || version.strip_prefix("dev-").is_some_and(segment))
        }
        "cargo" => segment(name) && !name.contains('.') && triple && !version.starts_with('v'),
        "go" => {
            name.contains('/') && name.split('/').all(segment) && version.starts_with('v') && triple
        }
        "npm" => {
            name.strip_prefix('@')
                .unwrap_or(name)
                .split('/')
                .all(segment)
                && triple
        }
        _ => false,
    };
    if valid {
        packages.push(Package {
            ecosystem,
            name: name.into(),
            version: version.into(),
            scope,
        });
    }
    valid
}

fn composer(text: &str, packages: &mut Vec<Package>) -> Coverage {
    let Ok(lock) = serde_json::from_str::<Value>(text) else {
        return INVALID;
    };
    let mut valid = true;
    for (field, scope) in [("packages", "production"), ("packages-dev", "dev")] {
        let Some(rows) = lock[field].as_array() else {
            valid = false;
            continue;
        };
        for row in rows {
            valid &= add(
                packages,
                "composer",
                row["name"].as_str().unwrap_or_default(),
                row["version"].as_str().unwrap_or_default(),
                scope,
            );
        }
    }
    if valid {
        ("complete", "production and dev lock entries")
    } else {
        INVALID
    }
}

fn npm(root: &Path, text: &str, packages: &mut Vec<Package>) -> Coverage {
    // Bound nested resolution work before handing the graph to the existing offline reader.
    let Ok(lock) = serde_json::from_str::<Value>(text) else {
        return INVALID;
    };
    if lock["lockfileVersion"] != 3 {
        return ("unsupported", "requires package-lock v3");
    }
    if !lock["packages"].as_object().is_some_and(|rows| {
        rows.len() <= MAX_PACKAGES + 1 && rows.keys().all(|path| path.len() <= 1024)
    }) {
        return INVALID;
    }
    drop(lock);
    let report = sca::analyze(root, None, 0);
    if report.issues != ["snapshot missing"] {
        return ("unsupported", "invalid or unsupported npm graph");
    }
    for p in report.packages {
        let scope = if p.direct { "direct" } else { "transitive" };
        if !add(packages, "npm", &p.package, &p.version, scope) {
            return INVALID;
        }
    }
    ("complete", "npm v3 package/version pairs")
}

// Only accept the simple table form generated by Cargo. Never evaluate TOML.
fn cargo(text: &str, packages: &mut Vec<Package>) -> Coverage {
    let mut record = false;
    let start = packages.len();
    let mut name = None;
    let mut version = None;
    let mut valid = true;
    let mut dependencies = false;
    for line in text.lines().map(str::trim).chain(["[[package]]"]) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[package]]" {
            if record {
                valid &= !dependencies
                    && add(
                        packages,
                        "cargo",
                        name.unwrap_or(""),
                        version.unwrap_or(""),
                        "locked",
                    );
            }
            record = true;
            name = None;
            version = None;
            dependencies = false;
        } else if !record {
            if !matches!(line, "version = 3" | "version = 4") {
                return ("unsupported", "unrecognized Cargo.lock header");
            }
        } else if dependencies {
            dependencies = line != "]";
            valid &= !dependencies || (line.starts_with('"') && line.ends_with("\","));
        } else if line == "dependencies = [" {
            dependencies = true;
        } else if let Some((key, value)) = line.split_once('=') {
            let quoted = value
                .trim()
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'));
            match key.trim() {
                "name" if name.is_none() => name = quoted,
                "version" if version.is_none() => version = quoted,
                "source" | "checksum" if quoted.is_some() => (),
                "dependencies" if value.trim().starts_with('[') && value.ends_with(']') => (),
                _ => valid = false,
            }
        } else {
            valid = false;
        }
    }
    if valid && packages.len() > start {
        (
            "complete",
            "Cargo package records including workspace crates",
        )
    } else {
        INVALID
    }
}

fn go(text: &str, packages: &mut Vec<Package>) -> Coverage {
    let mut block = false;
    for line in text.lines() {
        let (body, comment) = line.split_once("//").unwrap_or((line, ""));
        let mut words = body.split_whitespace();
        let Some(first) = words.next() else { continue };
        let name = if block {
            if first == ")" {
                block = false;
                continue;
            }
            first
        } else if first == "require" {
            let Some(name) = words.next() else {
                return INVALID;
            };
            if name == "(" {
                block = true;
                continue;
            }
            name
        } else {
            continue;
        };
        let scope = if comment.trim() == "indirect" {
            "indirect"
        } else {
            "direct"
        };
        let version = words.next().unwrap_or_default();
        if words.next().is_some() || !add(packages, "go", name, version, scope) {
            return INVALID;
        }
    }
    if block {
        INVALID
    } else {
        (
            "partial",
            "go.mod requirements only; replacements and resolved graph not evaluated",
        )
    }
}

fn cyclonedx(data: &Inventory) -> Value {
    let mut properties = vec![
        json!({"name":"snipe-code:inventory:status", "value":data.status}),
        json!({"name":"snipe-code:inventory:coverage", "value":data.coverage}),
        json!({"name":"snipe-code:vulnerability_assessment", "value":data.vulnerability_assessment}),
    ];
    for s in &data.sources {
        properties.push(json!({"name":format!("snipe-code:inventory:{}",s.file), "value":format!("{}: {}",s.status,s.detail)}));
    }
    let components: Vec<_> = data
        .packages
        .iter()
        .map(|p| {
            let kind = if p.ecosystem == "go" {
                "golang"
            } else {
                p.ecosystem
            };
            let purl = format!(
                "pkg:{kind}/{}@{}",
                p.name.replace('@', "%40"),
                p.version.replace('+', "%2B")
            );
            json!({
                "type":"library", "name":p.name, "version":p.version, "purl":purl,
                "properties":[{"name":"snipe-code:scope","value":p.scope}]
            })
        })
        .collect();
    json!({
        "bomFormat":"CycloneDX", "specVersion":"1.5", "version":1,
        "metadata":{"properties":properties}, "components":components
    })
}
