//! Offline, read-only presentation of validated scan results.
use crate::history::{ScanResult, read_scan};
use crate::quality::{self, Comparison, State};
use crate::sast::SastStatus;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::path::Path;

pub const HELP: &str =
    "Usage: snipe-code dashboard <scan.json> --output <new.html> [--previous <previous.json>]
Create a standalone offline HTML report. The output file must not exist.
Use --previous for a same-project count comparison. The quality delta comes from the saved scan.";

pub fn run(args: &[String]) -> Result<(), String> {
    if matches!(args, [flag] if matches!(flag.as_str(), "-h" | "--help")) {
        println!("{HELP}");
        return Ok(());
    }
    let path = |s: &String| !s.is_empty() && !s.starts_with('-');
    let Some((input, options)) = args.split_first().filter(|(s, _)| path(s)) else {
        return Err(HELP.into());
    };
    let mut output = None;
    let mut previous = None;
    for option in options.chunks(2) {
        match option {
            [flag, value] if flag == "--output" && output.is_none() && path(value) => {
                output = Some(value)
            }
            [flag, value] if flag == "--previous" && previous.is_none() && path(value) => {
                previous = Some(value)
            }
            _ => return Err(HELP.into()),
        }
    }
    let output = output.ok_or(HELP)?;
    let scan = read_scan(Path::new(input))?;
    let prior_count = if let Some(path) = previous {
        let prior = read_scan(Path::new(path))?.result;
        if prior.project_id != scan.result.project_id {
            return Err("previous scan belongs to another project".into());
        }
        Some(prior.findings.len())
    } else {
        None
    };
    let html = render(&scan.result, prior_count);
    File::create_new(output)
        .and_then(|mut file| file.write_all(html.as_bytes()))
        .map_err(|e| format!("cannot create dashboard: {e}"))?;
    println!("Exported {output}");
    Ok(())
}

// Scan strings only enter text nodes, never markup, scripts, URLs or styles.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => out.push('�'),
            c if c.is_control() => out.push('�'),
            c => out.push(c),
        }
    }
    out
}

fn quality_summary(html: &mut String, report: Option<&quality::Report>) {
    let state = report.map_or("unknown", |r| r.state.name());
    write!(
        html,
        "<section id=\"quality\"><h2>Quality gate: {state}</h2>"
    )
    .unwrap();
    let mut coverage = None;
    if let Some(report) = report {
        for metric in &report.metrics {
            let policy = &metric.policy;
            let amount = |value: u64| {
                if policy.unit == "basis-points" {
                    format!("{}.{:02}%", value / 100, value % 100)
                } else {
                    format!("{value} {}", escape(&policy.unit))
                }
            };
            let limit = match policy.comparison {
                Comparison::Minimum => "min",
                Comparison::Maximum => "max",
            };
            let value = metric.value.map_or_else(|| "unavailable".into(), amount);
            write!(
                html,
                "<p class=\"metric\"><code>{}</code> <span>{value} ({limit} {})</span> <strong>{}</strong>",
                escape(&policy.id), amount(policy.threshold), metric.state.name()
            ).unwrap();
            if let Some(e) = &metric.evidence {
                write!(html, "<code>{}:{}</code>", escape(&e.file), e.line).unwrap();
            }
            html.push_str("</p>");
            if let Some(c) = &metric.coverage {
                coverage = Some(format!(
                    "{} of {} lines (LCOV)",
                    c.covered_lines, c.total_lines
                ));
            }
        }
    }
    write!(
        html,
        "<p>Coverage: {}</p>",
        coverage.as_deref().unwrap_or("unknown")
    )
    .unwrap();
    match report.and_then(|r| r.delta.as_ref()) {
        Some(d) if d.state == State::Pass => {
            write!(
                html,
                "<p>Delta: {} new · {} resolved · {} unchanged against the saved baseline.</p>",
                d.new.len(),
                d.resolved.len(),
                d.unchanged.len()
            )
            .unwrap();
        }
        _ => html.push_str("<p>Delta: unknown. No verified baseline comparison recorded.</p>"),
    }
    html.push_str("</section>");
}

fn analysis(html: &mut String, scan: &ScanResult) {
    let count = |status| scan.sast.iter().filter(|s| s.status == status).count();
    let evaluated = count(SastStatus::Evaluated);
    let unknown = count(SastStatus::Unknown);
    let errors = count(SastStatus::Error);
    let status = if errors > 0 {
        "error"
    } else if unknown > 0 || scan.sast.is_empty() {
        "unknown"
    } else if evaluated > 0 {
        "evaluated"
    } else {
        "not-applicable"
    };
    write!(html, "<section><h2>SAST: {status}</h2>\
        <p>{evaluated} evaluated · {unknown} unknown · {errors} errors</p>\
        <p>Rust candidates only. Checks follow selected patterns within a function. Unsupported code can hide findings.</p>\
        <details><summary>File coverage and rule groups</summary>").unwrap();
    for report in &scan.sast {
        let status = match report.status {
            SastStatus::Unknown => "unknown",
            SastStatus::Error => "error",
            SastStatus::Evaluated => "evaluated",
            SastStatus::NotApplicable => "not-applicable",
        };
        write!(
            html,
            "<p><code>{}</code> {} · {status}</p>",
            escape(&report.file),
            escape(&report.language)
        )
        .unwrap();
    }
    if scan.evaluated_rule_groups.is_empty() {
        html.push_str("<p>Rule groups: unknown</p>");
    }
    for group in &scan.evaluated_rule_groups {
        write!(
            html,
            "<p>{}: {}</p>",
            escape(&group.rule_group),
            escape(&group.status)
        )
        .unwrap();
    }
    for exclusion in &scan.exclusions {
        write!(html, "<p>Excluded: {}</p>", escape(exclusion)).unwrap();
    }
    html.push_str("</details></section>");
}

fn next_step(rule: &str) -> &'static str {
    match rule {
        s if s.starts_with("hardcoded-secret") => {
            "Rotate exposed credentials and move secrets out of source control."
        }
        "sql-injection" | "sast-rust-sql-tainted-format" => {
            "Check the query and bind input as parameters."
        }
        "xss-risk" | "sast-rust-html-tainted-output" => {
            "Check the output context and encode untrusted text."
        }
        "sast-rust-shell-tainted" => "Pass validated arguments directly to the executable.",
        "git-security" => "Exclude local environment files and check tracked files.",
        "security-config" => "Review the missing configuration file and add safe defaults.",
        _ => "Review the flagged location, verify the risk and rescan after changes.",
    }
}

fn review(html: &mut String, scan: &ScanResult) {
    html.push_str("<section id=\"findings\"><h2>Findings</h2>");
    if scan.findings.is_empty() {
        html.push_str("<p>No findings recorded. Check analysis coverage before drawing conclusions.</p></section>");
        return;
    }
    html.push_str(r#"<div id="filters" hidden>
<label>Search file or rule<input type="search" id="search" autocomplete="off" spellcheck="false"></label>
<label>Severity<select id="severity"><option value="">All levels</option><option>HIGH</option><option>MEDIUM</option><option>LOW</option></select></label>
<button type="button" id="reset">Reset</button>
<output id="count" aria-live="polite"></output></div>
<ol id="results">"#);
    let mut counts = BTreeMap::new();
    let mut findings: Vec<_> = scan.findings.iter().collect();
    findings.sort_by_key(|f| match f.severity.as_str() {
        "HIGH" => 0,
        "MEDIUM" => 1,
        _ => 2,
    });
    for f in findings {
        *counts.entry(&f.file).or_insert(0usize) += 1;
        let mut location = escape(&f.file);
        if f.line > 0 {
            write!(location, ":{}", f.line).unwrap();
        }
        write!(
            html,
            "<li><strong>{}</strong> <div><code>{}</code> <code>{location}</code>\
            <p>Next step: {}</p></div></li>",
            escape(&f.severity),
            escape(&f.rule_id),
            next_step(&f.rule_id)
        )
        .unwrap();
    }
    html.push_str("</ol></section><section id=\"hotspots\"><h2>Hotspots</h2><p>Top files by finding count across all severities</p><ol>");
    let mut files: Vec<_> = counts.into_iter().collect();
    files.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (file, n) in files.into_iter().take(5) {
        write!(
            html,
            "<li><code>{}</code> <strong>{n}</strong></li>",
            escape(file)
        )
        .unwrap();
    }
    html.push_str("</ol></section>");
}

fn render(scan: &ScanResult, prior_count: Option<usize>) -> String {
    let nonce = uuid::Uuid::new_v4().simple();
    let mut html = format!(
        r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action 'none'; style-src 'nonce-{nonce}'; script-src 'nonce-{nonce}'">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Scan dashboard | SNIPE-CODE</title>
<style nonce="{nonce}">{}</style></head>
<body><header><h1>SNIPE-CODE scan dashboard</h1>
<nav><a href="#findings">Findings</a><a href="#quality">Quality</a><a href="#dependencies">Dependencies</a></nav></header><main>"##,
        include_str!("dashboard/style.css")
    );
    write!(
        html,
        "<div class=\"summary\"><h2>{} findings</h2><p>{} high · {} medium · {} low</p>\
        <p>Audit policy: {}</p><time>{}</time></div>",
        scan.findings.len(),
        scan.high,
        scan.medium,
        scan.low,
        if scan.policy_failed {
            "failed"
        } else {
            "no failure recorded"
        },
        escape(&scan.scanned_at_utc)
    )
    .unwrap();
    if let Some(count) = prior_count {
        let change = scan.findings.len() as i64 - count as i64;
        write!(
            html,
            "<p>Previous: {count} findings; change: {change:+}</p>"
        )
        .unwrap();
    }
    if let Some(gate) = &scan.security_gate {
        write!(
            html,
            "<p>Security gate ({:?}): {}</p>",
            gate.scope,
            gate.state.name()
        )
        .unwrap();
    }
    html.push_str("<div class=\"overview\">");
    quality_summary(&mut html, scan.quality.as_ref());
    analysis(&mut html, scan);
    html.push_str("</div>");
    html.push_str("<div class=\"review\">");
    review(&mut html, scan);
    html.push_str("</div><section id=\"dependencies\">");
    if let Some(report) = &scan.sca {
        write!(html, "<h2>SCA: {}</h2><p>Offline npm package-lock.json v3 only. Stale or missing data cannot confirm safety.</p>", escape(&report.status)).unwrap();
        if let Some(snapshot) = &report.snapshot {
            write!(
                html,
                "<p>{} (expires at {} Unix seconds)</p>",
                escape(&snapshot.source),
                snapshot.expires_at
            )
            .unwrap();
        }
        for p in report.packages.iter().filter(|p| p.status != "clean") {
            let kind = if p.direct { "direct" } else { "transitive" };
            write!(
                html,
                "<p><code>{}@{}</code> {kind} ({}) {} {} <code>{}</code></p>",
                escape(&p.package),
                escape(&p.version),
                escape(&p.status),
                escape(p.advisory_id.as_deref().unwrap_or("No advisory recorded")),
                escape(&p.severity),
                escape(&p.path)
            )
            .unwrap();
        }
    } else {
        html.push_str("<h2>SCA: unknown</h2>");
    }
    html.push_str("</section>");
    if !scan.findings.is_empty() {
        write!(
            html,
            "<script nonce=\"{nonce}\">{}</script>",
            include_str!("dashboard/filter.js")
        )
        .unwrap();
    }
    html.push_str("</main></body></html>");
    html
}
