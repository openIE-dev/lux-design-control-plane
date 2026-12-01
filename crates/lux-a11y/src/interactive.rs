//! Interactive element checks — focus management, forms, ARIA, and motion.
//!
//! Validates that interactive elements are keyboard-accessible, forms have
//! proper labels, ARIA attributes are valid, and motion preferences are respected.

use crate::audit::{A11yIssue, Severity};

/// Check focus management: tabindex usage, skip links.
pub fn check_focus_management(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    // Check for skip navigation link
    let has_skip_link = lower.contains(r##"href="#main"##)
        || lower.contains(r##"href="#content"##)
        || lower.contains("skip to")
        || lower.contains("skip nav");

    if !has_skip_link && (lower.contains("<nav") || lower.contains("<header")) {
        issues.push(A11yIssue {
            rule_id: "focus-skip-link".into(),
            severity: Severity::Moderate,
            element: "<body>".into(),
            message: "No skip navigation link found".into(),
            suggestion: r##"Add <a href="#main" class="skip-link">Skip to content</a> at the start of the body"##.into(),
            wcag_criterion: "2.4.1".into(),
        });
    }

    // Check for positive tabindex (anti-pattern)
    let mut pos = 0;
    while let Some(start) = lower[pos..].find("tabindex=\"") {
        let abs = pos + start + 10;
        if let Some(end) = lower[abs..].find('"') {
            let value = &lower[abs..abs + end];
            if let Ok(n) = value.parse::<i32>()
                && n > 0
            {
                issues.push(A11yIssue {
                        rule_id: "focus-positive-tabindex".into(),
                        severity: Severity::Moderate,
                        element: format!("tabindex=\"{}\"", n),
                        message: format!("Positive tabindex ({}) disrupts natural tab order", n),
                        suggestion: "Use tabindex=\"0\" to add to tab order, or tabindex=\"-1\" for programmatic focus only".into(),
                        wcag_criterion: "2.4.3".into(),
                    });
            }
        }
        pos = abs + 1;
    }

    issues
}

/// Check forms for labels, fieldsets, error identification, and autocomplete.
pub fn check_forms(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    // Check for input elements without associated labels
    let input_count = lower.matches("<input").count();
    let label_count = lower.matches("<label").count();
    let aria_label_count = lower.matches("aria-label=").count();

    if input_count > 0 && label_count == 0 && aria_label_count == 0 {
        issues.push(A11yIssue {
            rule_id: "form-input-no-label".into(),
            severity: Severity::Critical,
            element: "<input>".into(),
            message: "Form inputs have no associated <label> or aria-label".into(),
            suggestion: "Add <label for=\"id\"> or aria-label attribute to each input".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    // Check for fieldset/legend on radio/checkbox groups
    let has_radio_or_checkbox =
        lower.contains(r#"type="radio""#) || lower.contains(r#"type="checkbox""#);
    if has_radio_or_checkbox && !lower.contains("<fieldset") {
        issues.push(A11yIssue {
            rule_id: "form-missing-fieldset".into(),
            severity: Severity::Moderate,
            element: "<input type=\"radio/checkbox\">".into(),
            message: "Radio/checkbox group is not wrapped in a <fieldset>".into(),
            suggestion: "Wrap related radio/checkbox inputs in <fieldset> with a <legend>".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    // Check for autocomplete on common fields
    let has_form = lower.contains("<form");
    if has_form && !lower.contains("autocomplete=") {
        issues.push(A11yIssue {
            rule_id: "form-missing-autocomplete".into(),
            severity: Severity::Minor,
            element: "<form>".into(),
            message: "Form inputs are missing autocomplete attributes".into(),
            suggestion:
                "Add autocomplete attributes (e.g. autocomplete=\"name\", autocomplete=\"email\")"
                    .into(),
            wcag_criterion: "1.3.5".into(),
        });
    }

    issues
}

/// Check ARIA attributes for valid roles and required properties.
pub fn check_aria(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    let valid_roles = [
        "alert",
        "alertdialog",
        "application",
        "article",
        "banner",
        "button",
        "cell",
        "checkbox",
        "columnheader",
        "combobox",
        "complementary",
        "contentinfo",
        "definition",
        "dialog",
        "directory",
        "document",
        "feed",
        "figure",
        "form",
        "grid",
        "gridcell",
        "group",
        "heading",
        "img",
        "link",
        "list",
        "listbox",
        "listitem",
        "log",
        "main",
        "marquee",
        "math",
        "menu",
        "menubar",
        "menuitem",
        "menuitemcheckbox",
        "menuitemradio",
        "navigation",
        "none",
        "note",
        "option",
        "presentation",
        "progressbar",
        "radio",
        "radiogroup",
        "region",
        "row",
        "rowgroup",
        "rowheader",
        "scrollbar",
        "search",
        "searchbox",
        "separator",
        "slider",
        "spinbutton",
        "status",
        "switch",
        "tab",
        "table",
        "tablist",
        "tabpanel",
        "term",
        "textbox",
        "timer",
        "toolbar",
        "tooltip",
        "tree",
        "treegrid",
        "treeitem",
    ];

    // Check for invalid roles
    let mut pos = 0;
    while let Some(start) = lower[pos..].find("role=\"") {
        let abs = pos + start + 6;
        if let Some(end) = lower[abs..].find('"') {
            let role = &lower[abs..abs + end];
            if !valid_roles.contains(&role) {
                issues.push(A11yIssue {
                    rule_id: "aria-invalid-role".into(),
                    severity: Severity::Serious,
                    element: format!("role=\"{}\"", role),
                    message: format!("Invalid ARIA role: \"{}\"", role),
                    suggestion: "Use a valid WAI-ARIA role".into(),
                    wcag_criterion: "4.1.2".into(),
                });
            }
        }
        pos = abs + 1;
    }

    // Check for aria-hidden="true" on focusable elements
    if lower.contains(r#"aria-hidden="true""#) {
        // Simplified: flag if aria-hidden is on a button or link
        if lower.contains(r#"<button"#) || lower.contains(r#"<a "#) {
            // Check if the aria-hidden is near interactive elements (simplified)
            let mut p = 0;
            while let Some(idx) = lower[p..].find(r#"aria-hidden="true""#) {
                let abs = p + idx;
                // Look backwards for the opening tag
                if let Some(tag_start) = lower[..abs].rfind('<') {
                    let tag = &lower[tag_start..abs + 18];
                    if tag.contains("<button") || tag.contains("<a ") {
                        issues.push(A11yIssue {
                            rule_id: "aria-hidden-focusable".into(),
                            severity: Severity::Serious,
                            element: "aria-hidden on interactive element".into(),
                            message: "aria-hidden=\"true\" on a focusable element hides it from assistive technology".into(),
                            suggestion: "Remove aria-hidden or make the element non-focusable".into(),
                            wcag_criterion: "4.1.2".into(),
                        });
                    }
                }
                p = abs + 18;
            }
        }
    }

    issues
}

/// Check for prefers-reduced-motion handling.
pub fn check_motion(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    // Check CSS for prefers-reduced-motion media query
    let has_animation = lower.contains("animation") || lower.contains("transition");
    let has_reduced_motion = lower.contains("prefers-reduced-motion");

    if has_animation && !has_reduced_motion {
        issues.push(A11yIssue {
            rule_id: "motion-no-reduced-motion".into(),
            severity: Severity::Moderate,
            element: "<style>".into(),
            message: "Page has animations but no prefers-reduced-motion media query".into(),
            suggestion:
                "Add @media (prefers-reduced-motion: reduce) to disable or simplify animations"
                    .into(),
            wcag_criterion: "2.3.3".into(),
        });
    }

    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_link_present() {
        let html =
            r##"<a href="#main">Skip to content</a><nav>Nav</nav><main id="main">Content</main>"##;
        let issues = check_focus_management(html);
        assert!(!issues.iter().any(|i| i.rule_id == "focus-skip-link"));
    }

    #[test]
    fn skip_link_missing() {
        let html = "<nav>Navigation</nav><main>Content</main>";
        let issues = check_focus_management(html);
        assert!(issues.iter().any(|i| i.rule_id == "focus-skip-link"));
    }

    #[test]
    fn positive_tabindex_flagged() {
        let html = r#"<div tabindex="5">Focusable</div>"#;
        let issues = check_focus_management(html);
        assert!(
            issues
                .iter()
                .any(|i| i.rule_id == "focus-positive-tabindex")
        );
    }

    #[test]
    fn form_with_labels() {
        let html = r#"<form><label for="name">Name</label><input id="name" type="text" autocomplete="name"></form>"#;
        let issues = check_forms(html);
        assert!(!issues.iter().any(|i| i.rule_id == "form-input-no-label"));
    }

    #[test]
    fn form_missing_labels() {
        let html = r#"<form><input type="text"><input type="email"></form>"#;
        let issues = check_forms(html);
        assert!(issues.iter().any(|i| i.rule_id == "form-input-no-label"));
    }

    #[test]
    fn aria_valid_role() {
        let html = r#"<div role="navigation">Nav</div>"#;
        let issues = check_aria(html);
        assert!(!issues.iter().any(|i| i.rule_id == "aria-invalid-role"));
    }

    #[test]
    fn aria_invalid_role() {
        let html = r#"<div role="fancywidget">Custom</div>"#;
        let issues = check_aria(html);
        assert!(issues.iter().any(|i| i.rule_id == "aria-invalid-role"));
    }

    #[test]
    fn motion_with_reduced_motion() {
        let html = r#"<style>div{animation:fade 1s}@media(prefers-reduced-motion:reduce){div{animation:none}}</style>"#;
        assert!(check_motion(html).is_empty());
    }
}
