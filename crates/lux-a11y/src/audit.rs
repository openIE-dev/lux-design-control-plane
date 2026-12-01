//! Top-level accessibility audit — runs all checks and produces a scored report.
//!
//! Aggregates issues from contrast, structure, media, and interactive modules
//! into a single `A11yReport` with a conformance level and 0–100 score.

use serde::{Deserialize, Serialize};

/// WCAG conformance level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConformanceLevel {
    A,
    AA,
    AAA,
    None,
}

/// Severity of an accessibility issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Critical,
    Serious,
    Moderate,
    Minor,
}

/// A single accessibility issue found during audit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct A11yIssue {
    pub rule_id: String,
    pub severity: Severity,
    pub element: String,
    pub message: String,
    pub suggestion: String,
    pub wcag_criterion: String,
}

/// Full accessibility audit report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct A11yReport {
    pub score: f32,
    pub issues: Vec<A11yIssue>,
    pub level: ConformanceLevel,
    pub checks_run: u32,
    pub checks_passed: u32,
}

/// Accessibility auditor.
pub struct A11yAudit;

impl A11yAudit {
    /// Run a full accessibility audit on the given HTML.
    pub fn audit_html(html: &str) -> A11yReport {
        let mut issues = Vec::new();
        let mut checks_run = 0u32;
        let mut checks_passed = 0u32;

        // Structure checks
        let heading_issues = crate::structure::check_heading_hierarchy(html);
        checks_run += 1;
        if heading_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(heading_issues);

        let landmark_issues = crate::structure::check_landmark_regions(html);
        checks_run += 1;
        if landmark_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(landmark_issues);

        let lang_issues = crate::structure::check_language_attr(html);
        checks_run += 1;
        if lang_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(lang_issues);

        let list_issues = crate::structure::check_lists(html);
        checks_run += 1;
        if list_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(list_issues);

        let table_issues = crate::structure::check_tables(html);
        checks_run += 1;
        if table_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(table_issues);

        // Media checks
        let img_issues = crate::media::check_images(html);
        checks_run += 1;
        if img_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(img_issues);

        let video_issues = crate::media::check_video(html);
        checks_run += 1;
        if video_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(video_issues);

        let audio_issues = crate::media::check_audio(html);
        checks_run += 1;
        if audio_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(audio_issues);

        // Interactive checks
        let form_issues = crate::interactive::check_forms(html);
        checks_run += 1;
        if form_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(form_issues);

        let aria_issues = crate::interactive::check_aria(html);
        checks_run += 1;
        if aria_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(aria_issues);

        let focus_issues = crate::interactive::check_focus_management(html);
        checks_run += 1;
        if focus_issues.is_empty() {
            checks_passed += 1;
        }
        issues.extend(focus_issues);

        let score = if checks_run > 0 {
            (checks_passed as f32 / checks_run as f32) * 100.0
        } else {
            100.0
        };

        let has_critical = issues
            .iter()
            .any(|i| matches!(i.severity, Severity::Critical));
        let has_serious = issues
            .iter()
            .any(|i| matches!(i.severity, Severity::Serious));

        let level = if has_critical {
            ConformanceLevel::None
        } else if has_serious {
            ConformanceLevel::A
        } else if issues.is_empty() {
            ConformanceLevel::AAA
        } else {
            ConformanceLevel::AA
        };

        A11yReport {
            score,
            issues,
            level,
            checks_run,
            checks_passed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_html() -> &'static str {
        r##"<html lang="en"><head><title>Test</title></head><body><nav><a href="#main">Skip to content</a></nav><main id="main"><h1>Welcome</h1><h2>Section</h2><p>Content</p><img src="photo.jpg" alt="A photo"></main><footer>Footer</footer></body></html>"##
    }

    fn bad_html() -> &'static str {
        r#"<html><body><h3>Skipped</h3><img src="x.jpg"><input type="text"><video src="v.mp4"></video></body></html>"#
    }

    #[test]
    fn good_html_scores_high() {
        let report = A11yAudit::audit_html(good_html());
        assert!(report.score >= 50.0, "Score was {}", report.score);
    }

    #[test]
    fn bad_html_has_issues() {
        let report = A11yAudit::audit_html(bad_html());
        assert!(!report.issues.is_empty());
    }

    #[test]
    fn bad_html_lower_conformance() {
        let report = A11yAudit::audit_html(bad_html());
        assert!(matches!(
            report.level,
            ConformanceLevel::None | ConformanceLevel::A
        ));
    }

    #[test]
    fn report_has_checks_run() {
        let report = A11yAudit::audit_html(good_html());
        assert!(report.checks_run > 0);
    }

    #[test]
    fn empty_html_produces_report() {
        let report = A11yAudit::audit_html("");
        assert!(report.checks_run > 0);
    }

    #[test]
    fn severity_variants() {
        let issue = A11yIssue {
            rule_id: "test".into(),
            severity: Severity::Critical,
            element: "<img>".into(),
            message: "Missing alt".into(),
            suggestion: "Add alt attribute".into(),
            wcag_criterion: "1.1.1".into(),
        };
        assert!(matches!(issue.severity, Severity::Critical));
    }

    #[test]
    fn conformance_level_serialization() {
        let json = serde_json::to_string(&ConformanceLevel::AA).unwrap();
        let parsed: ConformanceLevel = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, ConformanceLevel::AA);
    }
}
