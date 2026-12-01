//! Document structure checks — headings, landmarks, lists, tables, and language.
//!
//! Validates that HTML documents follow WCAG structural best practices:
//! proper heading hierarchy, landmark regions, accessible tables, and
//! language attributes.

use crate::audit::{A11yIssue, Severity};

/// Check heading hierarchy for skipped levels, missing h1, or multiple h1s.
pub fn check_heading_hierarchy(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    let mut found_levels: Vec<u8> = Vec::new();
    let mut h1_count = 0u32;

    for level in 1..=6u8 {
        let tag = format!("<h{}", level);
        let count = lower.matches(&tag).count();
        if count > 0 {
            found_levels.push(level);
            if level == 1 {
                h1_count = count as u32;
            }
        }
    }

    if h1_count == 0 {
        issues.push(A11yIssue {
            rule_id: "heading-h1-missing".into(),
            severity: Severity::Serious,
            element: "<h1>".into(),
            message: "Page is missing an <h1> element".into(),
            suggestion: "Add a single <h1> heading that describes the page content".into(),
            wcag_criterion: "1.3.1".into(),
        });
    } else if h1_count > 1 {
        issues.push(A11yIssue {
            rule_id: "heading-h1-multiple".into(),
            severity: Severity::Moderate,
            element: "<h1>".into(),
            message: format!("Page has {} <h1> elements, expected 1", h1_count),
            suggestion: "Use a single <h1> per page".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    found_levels.sort();
    found_levels.dedup();
    for w in found_levels.windows(2) {
        if w[1] - w[0] > 1 {
            issues.push(A11yIssue {
                rule_id: "heading-skip-level".into(),
                severity: Severity::Moderate,
                element: format!("<h{}>", w[1]),
                message: format!("Heading level skipped from h{} to h{}", w[0], w[1]),
                suggestion: format!("Add an h{} before using h{}", w[0] + 1, w[1]),
                wcag_criterion: "1.3.1".into(),
            });
        }
    }

    issues
}

/// Check that key landmark regions are present (nav, main, footer).
pub fn check_landmark_regions(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    if !lower.contains("<nav") && !lower.contains(r#"role="navigation""#) {
        issues.push(A11yIssue {
            rule_id: "landmark-nav-missing".into(),
            severity: Severity::Moderate,
            element: "<nav>".into(),
            message: "No <nav> landmark region found".into(),
            suggestion: "Wrap navigation links in a <nav> element".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    if !lower.contains("<main") && !lower.contains(r#"role="main""#) {
        issues.push(A11yIssue {
            rule_id: "landmark-main-missing".into(),
            severity: Severity::Serious,
            element: "<main>".into(),
            message: "No <main> landmark region found".into(),
            suggestion: "Wrap the primary content in a <main> element".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    if !lower.contains("<footer") && !lower.contains(r#"role="contentinfo""#) {
        issues.push(A11yIssue {
            rule_id: "landmark-footer-missing".into(),
            severity: Severity::Minor,
            element: "<footer>".into(),
            message: "No <footer> landmark region found".into(),
            suggestion: "Add a <footer> element for page footer content".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    issues
}

/// Check that the html element has a lang attribute.
pub fn check_language_attr(html: &str) -> Vec<A11yIssue> {
    let lower = html.to_lowercase();
    let mut issues = Vec::new();

    if let Some(idx) = lower.find("<html")
        && let Some(end) = lower[idx..].find('>')
    {
        let tag = &lower[idx..idx + end + 1];
        if !tag.contains("lang=") {
            issues.push(A11yIssue {
                rule_id: "html-lang-missing".into(),
                severity: Severity::Serious,
                element: "<html>".into(),
                message: "The <html> element is missing a lang attribute".into(),
                suggestion: r#"Add lang="en" (or appropriate language) to the <html> tag"#.into(),
                wcag_criterion: "3.1.1".into(),
            });
        }
    }

    issues
}

/// Check that list items are properly nested in list containers.
pub fn check_lists(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    // Check for <li> outside of <ul> or <ol> (simplified check)
    let li_count = lower.matches("<li").count();
    let ul_count = lower.matches("<ul").count();
    let ol_count = lower.matches("<ol").count();

    if li_count > 0 && ul_count == 0 && ol_count == 0 {
        issues.push(A11yIssue {
            rule_id: "list-item-outside-list".into(),
            severity: Severity::Moderate,
            element: "<li>".into(),
            message: "List items found but no <ul> or <ol> container".into(),
            suggestion: "Wrap <li> elements in a <ul> or <ol>".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    issues
}

/// Check that tables have proper headers, captions, and scope attributes.
pub fn check_tables(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    if !lower.contains("<table") {
        return issues;
    }

    if !lower.contains("<th") {
        issues.push(A11yIssue {
            rule_id: "table-missing-th".into(),
            severity: Severity::Serious,
            element: "<table>".into(),
            message: "Table is missing header cells (<th>)".into(),
            suggestion: "Add <th> elements for column and/or row headers".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    if !lower.contains("<caption") {
        issues.push(A11yIssue {
            rule_id: "table-missing-caption".into(),
            severity: Severity::Moderate,
            element: "<table>".into(),
            message: "Table is missing a <caption> element".into(),
            suggestion: "Add a <caption> to describe the table's purpose".into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    if lower.contains("<th") && !lower.contains("scope=") {
        issues.push(A11yIssue {
            rule_id: "table-th-no-scope".into(),
            severity: Severity::Moderate,
            element: "<th>".into(),
            message: "Table headers are missing scope attributes".into(),
            suggestion: r#"Add scope="col" or scope="row" to <th> elements"#.into(),
            wcag_criterion: "1.3.1".into(),
        });
    }

    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_hierarchy_valid() {
        let html = "<h1>Title</h1><h2>Sub</h2><h3>Detail</h3>";
        assert!(check_heading_hierarchy(html).is_empty());
    }

    #[test]
    fn heading_hierarchy_missing_h1() {
        let html = "<h2>No h1</h2><h3>Detail</h3>";
        let issues = check_heading_hierarchy(html);
        assert!(issues.iter().any(|i| i.rule_id == "heading-h1-missing"));
    }

    #[test]
    fn heading_hierarchy_skipped_level() {
        let html = "<h1>Title</h1><h3>Skipped h2</h3>";
        let issues = check_heading_hierarchy(html);
        assert!(issues.iter().any(|i| i.rule_id == "heading-skip-level"));
    }

    #[test]
    fn heading_hierarchy_multiple_h1() {
        let html = "<h1>First</h1><h1>Second</h1>";
        let issues = check_heading_hierarchy(html);
        assert!(issues.iter().any(|i| i.rule_id == "heading-h1-multiple"));
    }

    #[test]
    fn landmark_regions_present() {
        let html = "<nav>Nav</nav><main>Content</main><footer>Footer</footer>";
        assert!(check_landmark_regions(html).is_empty());
    }

    #[test]
    fn landmark_regions_missing() {
        let html = "<div>No landmarks</div>";
        let issues = check_landmark_regions(html);
        assert!(issues.len() >= 2);
    }

    #[test]
    fn language_attr_present() {
        let html = r#"<html lang="en"><body></body></html>"#;
        assert!(check_language_attr(html).is_empty());
    }

    #[test]
    fn language_attr_missing() {
        let html = "<html><body></body></html>";
        let issues = check_language_attr(html);
        assert!(!issues.is_empty());
    }

    #[test]
    fn table_with_proper_headers() {
        let html = r#"<table><caption>Data</caption><tr><th scope="col">Name</th></tr></table>"#;
        assert!(check_tables(html).is_empty());
    }

    #[test]
    fn table_missing_headers() {
        let html = "<table><tr><td>No headers</td></tr></table>";
        let issues = check_tables(html);
        assert!(issues.iter().any(|i| i.rule_id == "table-missing-th"));
    }
}
