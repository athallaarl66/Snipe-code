//! Explicit CI decision, separate from the legacy source-only severity summary.
use crate::{history::ScanResult, quality::State, sast::SastStatus};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Source,
    Dependencies,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub scope: Scope,
    pub state: State,
}

pub(crate) fn complete(scan: &ScanResult) -> bool {
    let groups = &scan.evaluated_rule_groups;
    groups.iter().all(|g| g.status == "evaluated")
        && ["common", "stack-specific heuristic rules"]
            .iter()
            .all(|name| groups.iter().any(|g| &g.rule_group == name))
        && !scan.sast.is_empty()
        && scan.sast.iter().all(|r| {
            r.error.is_none()
                && matches!(r.status, SastStatus::Evaluated | SastStatus::NotApplicable)
        })
}

impl Gate {
    pub fn evaluate(scope: Scope, result: &ScanResult) -> Self {
        let mut failed = false;
        let mut incomplete = false;
        if scope != Scope::Dependencies {
            failed = result.high > 0;
            incomplete = !complete(result)
                || !result
                    .sast
                    .iter()
                    .any(|r| r.status == SastStatus::Evaluated);
        }
        if scope != Scope::Source {
            if let Some(report) = &result.sca {
                incomplete |= !matches!(report.status.as_str(), "clean" | "vulnerable")
                    || report.snapshot.is_none()
                    || !report.issues.is_empty();
                for package in &report.packages {
                    if package.status == "vulnerable" {
                        failed |= matches!(package.severity.as_str(), "critical" | "high");
                        incomplete |= package.severity == "unknown";
                    } else if package.status != "clean" {
                        incomplete = true;
                    }
                }
            } else {
                incomplete = true;
            }
        }
        let state = if failed {
            State::Fail
        } else if incomplete {
            State::Unknown
        } else {
            State::Pass
        };
        Self { scope, state }
    }

    pub fn exit_code(&self) -> i32 {
        match self.state {
            State::Pass => 0,
            State::Fail => 1,
            _ => 4,
        }
    }
}
