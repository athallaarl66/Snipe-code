use crate::{history::ScanResult, sast::SastStatus};

pub(super) fn lines(scan: &ScanResult) -> Vec<String> {
    let mut output: Vec<_> = scan
        .evaluated_rule_groups
        .iter()
        .map(|g| format!("{}: {}", g.rule_group, g.status))
        .collect();
    let count = |status| scan.sast.iter().filter(|r| r.status == status).count();
    if scan.sast.is_empty() {
        output.push("SAST: unknown".into());
    } else {
        output.push(format!(
            "SAST: evaluated={}, unknown={}, error={}, not-applicable={}, unsupported={}",
            count(SastStatus::Evaluated),
            count(SastStatus::Unknown),
            count(SastStatus::Error),
            count(SastStatus::NotApplicable),
            scan.sast
                .iter()
                .filter(|r| r.language == "unsupported")
                .count()
        ));
    }
    for f in scan.sast.iter().flat_map(|r| &r.findings) {
        let evidence = f
            .evidence
            .iter()
            .map(|e| format!("{}:{}", e.kind, e.line))
            .collect::<Vec<_>>();
        output.push(format!(
            "{} {}:{} confidence={} {}",
            f.rule_id,
            f.file,
            f.line,
            f.confidence,
            evidence.join(", ")
        ));
    }
    if let Some(sca) = &scan.sca {
        output.push(format!(
            "SCA: {} (npm package-lock.json v3 only)",
            sca.status
        ));
        if let Some(snapshot) = &sca.snapshot {
            output.push(format!(
                "{} fetched_at={} expires_at={} (Unix seconds)",
                snapshot.source, snapshot.fetched_at, snapshot.expires_at
            ));
        }
        for p in &sca.packages {
            if let Some(id) = &p.advisory_id {
                let kind = if p.direct { "direct" } else { "transitive" };
                output.push(format!(
                    "{}@{} {kind} {id} severity={} status={} {}",
                    p.package, p.version, p.severity, p.status, p.path
                ));
            }
        }
    } else {
        output.push("SCA: unknown".into());
    }
    if let Some(gate) = &scan.security_gate {
        output.push(format!(
            "Security gate ({:?}): {}",
            gate.scope,
            gate.state.name()
        ));
    }
    if let Some(q) = &scan.quality {
        output.push(format!("Quality: {}", q.state.name()));
        for m in &q.metrics {
            let value = m
                .value
                .map(|v| format!(" ({v} {})", m.policy.unit))
                .unwrap_or_default();
            output.push(format!("{}: {}{value}", m.policy.id, m.state.name()));
        }
        if let Some(d) = &q.delta {
            output.push(if d.state == crate::quality::State::Pass {
                format!(
                    "Delta: pass, new={}, unchanged={}, resolved={}",
                    d.new.len(),
                    d.unchanged.len(),
                    d.resolved.len()
                )
            } else {
                format!("Delta: {}", d.state.name())
            });
        }
    }
    output.push("Unknown or excluded scope is not evidence of safety.".into());
    output
}
