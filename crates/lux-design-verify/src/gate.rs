//! Standalone deterministic gate trait (`Check`, `VerifierResult`, `Verdict`),
//! extracted cleanly so `lux-design-verify` has zero dependency on `lux-code-agent`
//! or the broader 188-crate Lux workspace.

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifierResult {
    pub ok: bool,
    pub passed: Option<u32>,
    pub failed: Option<u32>,
    pub summary: String,
}

impl VerifierResult {
    pub fn failures(&self) -> u32 {
        self.failed.unwrap_or(if self.ok { 0 } else { 1 })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Improved,
    Regressed,
    Unchanged,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Improved => "improved",
            Verdict::Regressed => "regressed",
            Verdict::Unchanged => "unchanged",
        }
    }
}

pub fn regressed(before: &VerifierResult, after: &VerifierResult) -> bool {
    (before.ok && !after.ok) || after.failures() > before.failures()
}

pub fn improved(before: &VerifierResult, after: &VerifierResult) -> bool {
    !regressed(before, after) && ((after.ok && !before.ok) || after.failures() < before.failures())
}

pub fn verdict(before: &VerifierResult, after: &VerifierResult) -> Verdict {
    if regressed(before, after) {
        Verdict::Regressed
    } else if improved(before, after) {
        Verdict::Improved
    } else {
        Verdict::Unchanged
    }
}

pub trait Check {
    fn describe(&self) -> String;
    fn run(&self, dir: &Path) -> std::io::Result<VerifierResult>;
}
