//! Keyboard reachability and focus visibility.
//!
//! [`lux_a11y::interactive`] already checks two focus concerns — a missing skip
//! link and positive `tabindex` — but both are `Moderate`, so both are advisory
//! here and neither can fail a gate. What it does not check is the pair that
//! makes an interface unusable without a mouse:
//!
//! - an interactive element keyboard users cannot **reach** (WCAG 2.1.1), and
//! - a focus indicator that has been switched off with nothing put back
//!   (WCAG 2.4.7).
//!
//! Both are blocking here because both are unambiguous. There is no reading of
//! `<div onClick=…>` with no `tabindex` under which a keyboard user can operate
//! it, and no reading of a project-wide `outline: none` with no focus style
//! anywhere under which they can see where they are. That certainty is the bar
//! for blocking; the overflow rules in [`crate::overflow`] mostly sit below it
//! and are advisory accordingly.
//!
//! Generated UI is where this bites hardest. A model emitting a clickable card
//! reaches for `<div>` far more readily than `<button>`, and the result looks
//! perfect in a screenshot.

/// One focus defect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusIssue {
    /// Stable rule identifier.
    pub id: &'static str,
    /// The WCAG success criterion it fails.
    pub wcag: &'static str,
    /// What is wrong, as a fact.
    pub detail: String,
    /// Does this fail the gate?
    pub blocking: bool,
}

/// Tags that are focusable without help.
///
/// `a` is deliberately absent: an anchor is focusable only with an `href`, and
/// that is checked separately rather than assumed.
const NATIVELY_FOCUSABLE: &[&str] =
    &["button", "input", "select", "textarea", "summary", "details", "iframe"];

/// The click-handler spellings the generators and the frameworks emit.
const CLICK_HANDLERS: &[&str] = &["onClick", "onclick", "@click", "v-on:click", "on:click"];

/// Interactive elements a keyboard cannot reach.
///
/// An element carrying a click handler must be operable by keyboard. It is, if
/// it is natively focusable, or an anchor with an `href`, or carries an explicit
/// `tabindex`. Otherwise it is mouse-only, and this is WCAG 2.1.1.
pub fn unfocusable_interactive(src: &str) -> Vec<FocusIssue> {
    let mut out = Vec::new();
    // One element can match several handler spellings — `v-on:click` contains
    // `on:click` — so findings are keyed by the element that owns them, not by
    // the match. Without this a single Vue div is reported twice.
    let mut reported: Vec<usize> = Vec::new();
    for handler in CLICK_HANDLERS {
        for (i, _) in src.match_indices(handler) {
            let Some(tag_start) = src[..i].rfind('<') else { continue };
            if reported.contains(&tag_start) {
                continue;
            }
            let tag = &src[tag_start..i];
            // A `<` that opened a closing tag or a comment is not an element.
            if tag.starts_with("</") || tag.starts_with("<!") {
                continue;
            }
            let Some(name) = element_name(tag) else { continue };

            if NATIVELY_FOCUSABLE.contains(&name.as_str()) {
                continue;
            }
            // Attributes may follow the handler as well as precede it, so the
            // whole opening tag is what has to be inspected.
            let Some(open) = opening_tag(src, tag_start) else { continue };
            // React spells it `tabIndex`, HTML and Vue spell it `tabindex`.
            let open_lower = open.to_ascii_lowercase();
            if open_lower.contains("tabindex") {
                continue;
            }
            if name == "a" && open_lower.contains("href") {
                continue;
            }
            reported.push(tag_start);
            out.push(FocusIssue {
                id: "focus-unreachable-interactive",
                wcag: "2.1.1",
                detail: format!(
                    "<{name}> has a click handler but no tabindex and is not natively \
                     focusable — it cannot be operated by keyboard"
                ),
                blocking: true,
            });
        }
    }
    out
}

/// Does this source provide a focus indicator anywhere?
///
/// Used to sweep the whole project before judging any single file, because a
/// component may legitimately clear the default outline while the theme
/// supplies the replacement.
pub fn provides_focus_style(src: &str) -> bool {
    src.contains(":focus-visible") || src.contains(":focus")
}

/// Does this source suppress the focus outline?
pub fn suppresses_outline(src: &str) -> bool {
    outline_suppressions(src) > 0
}

fn outline_suppressions(src: &str) -> usize {
    let mut n = 0;
    for (i, _) in src.match_indices("outline") {
        let rest = &src[i + "outline".len()..];
        let rest = rest.trim_start();
        let Some(value) = rest.strip_prefix(':') else { continue };
        let value = value.trim_start();
        if value.starts_with("none") || value.starts_with('0') {
            n += 1;
        }
    }
    n
}

/// A focus indicator removed with nothing put back.
///
/// `project_provides_focus_style` comes from sweeping every source first:
/// clearing the outline is only a defect when *nothing anywhere* restores a
/// visible focus state. Judging file by file would fire on the extremely common
/// and correct split of `outline: none` in a reset and `:focus-visible` in a
/// theme.
pub fn focus_indicator_removed(
    src: &str,
    project_provides_focus_style: bool,
) -> Vec<FocusIssue> {
    if project_provides_focus_style || !suppresses_outline(src) {
        return Vec::new();
    }
    vec![FocusIssue {
        id: "focus-indicator-removed",
        wcag: "2.4.7",
        detail: "the focus outline is suppressed and no :focus or :focus-visible style \
                 anywhere in the project replaces it — keyboard users cannot see where \
                 they are"
            .into(),
        blocking: true,
    }]
}

/// The element name from a fragment starting at `<`.
fn element_name(tag: &str) -> Option<String> {
    let rest = tag.strip_prefix('<')?;
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    let name = &rest[..end];
    if name.is_empty() || !name.chars().next()?.is_ascii_alphabetic() {
        return None;
    }
    Some(name.to_ascii_lowercase())
}

/// The full opening tag starting at `from`, up to its closing `>`.
///
/// Bounded so a stray `<` in prose cannot make this scan the rest of the file.
fn opening_tag(src: &str, from: usize) -> Option<&str> {
    const MAX_TAG: usize = 2048;
    let window = &src[from..src.len().min(from + MAX_TAG)];
    let end = window.find('>')?;
    Some(&window[..=end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clickable_div_is_unreachable_by_keyboard() {
        // The defect generated UI produces constantly: a model reaches for
        // `<div>` before `<button>`, and it looks perfect in a screenshot.
        let issues = unfocusable_interactive(r#"<div onClick={go}>Open</div>"#);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].id, "focus-unreachable-interactive");
        assert_eq!(issues[0].wcag, "2.1.1");
        assert!(issues[0].blocking);
    }

    #[test]
    fn natively_focusable_elements_are_fine() {
        for html in [
            r#"<button onClick={go}>Open</button>"#,
            r#"<input onClick={go} />"#,
            r#"<summary onClick={go}>x</summary>"#,
            r#"<textarea onClick={go}></textarea>"#,
        ] {
            assert!(unfocusable_interactive(html).is_empty(), "flagged: {html}");
        }
    }

    #[test]
    fn an_explicit_tabindex_makes_it_reachable() {
        assert!(unfocusable_interactive(r#"<div onClick={go} tabIndex={0}>x</div>"#).is_empty());
        // …including when the attribute precedes the handler.
        assert!(unfocusable_interactive(r#"<div tabindex="0" onClick={go}>x</div>"#).is_empty());
    }

    #[test]
    fn an_anchor_needs_an_href_to_be_focusable() {
        assert!(unfocusable_interactive(r#"<a href="/x" onClick={go}>go</a>"#).is_empty());
        // A bare `<a>` is not in the tab order, whatever it looks like.
        assert_eq!(unfocusable_interactive(r#"<a onClick={go}>go</a>"#).len(), 1);
    }

    #[test]
    fn every_framework_click_spelling_is_recognised() {
        for handler in [r#"onClick={go}"#, r#"onclick="go()""#, r#"@click="go""#, r#"v-on:click="go""#, r#"on:click={go}"#] {
            let html = format!("<div {handler}>x</div>");
            assert_eq!(unfocusable_interactive(&html).len(), 1, "missed: {handler}");
        }
    }

    #[test]
    fn tabindex_is_matched_in_either_casing() {
        // React spells it `tabIndex`; a case-sensitive check missed it and
        // reported every correctly-authored React handler as unreachable.
        assert!(unfocusable_interactive(r#"<div onClick={go} tabIndex={0}>x</div>"#).is_empty());
        assert!(unfocusable_interactive(r#"<div onclick="go()" tabindex="0">x</div>"#).is_empty());
    }

    #[test]
    fn one_element_yields_one_finding_however_many_spellings_match() {
        // `v-on:click` contains `on:click`, so a naive scan reports it twice.
        assert_eq!(unfocusable_interactive(r#"<div v-on:click="go">x</div>"#).len(), 1);
        assert_eq!(unfocusable_interactive(r#"<div on:click={go}>x</div>"#).len(), 1);
        // …and two genuinely distinct elements still yield two.
        assert_eq!(
            unfocusable_interactive("<div onClick={a}>x</div><div onClick={b}>y</div>").len(),
            2
        );
    }

    #[test]
    fn a_closing_tag_is_not_an_element() {
        // `</div>` before a handler must not be mistaken for the owning tag.
        assert!(unfocusable_interactive("</div>\n<button onClick={go}>x</button>").is_empty());
    }

    #[test]
    fn outline_suppression_is_only_a_defect_when_nothing_replaces_it() {
        let reset = "*{outline:none}";
        assert!(suppresses_outline(reset));
        // The common, correct split: cleared in a reset, restored in a theme.
        assert!(focus_indicator_removed(reset, true).is_empty());
        // Nothing anywhere restores it.
        let issues = focus_indicator_removed(reset, false);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].wcag, "2.4.7");
    }

    #[test]
    fn outline_zero_counts_as_suppression() {
        assert!(suppresses_outline("a:hover{outline: 0}"));
        assert!(suppresses_outline("a{ outline : none }"));
        // …but a real outline is not a suppression.
        assert!(!suppresses_outline("a:focus{outline: 2px solid blue}"));
    }

    #[test]
    fn a_focus_style_is_detected_in_either_spelling() {
        assert!(provides_focus_style("button:focus-visible{outline:2px solid}"));
        assert!(provides_focus_style("button:focus{outline:2px solid}"));
        assert!(!provides_focus_style("button:hover{color:red}"));
    }
}
