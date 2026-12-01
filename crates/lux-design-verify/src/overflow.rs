//! Horizontal overflow — the defects provable without a layout engine.
//!
//! ## The honest boundary
//!
//! Whether a page actually scrolls sideways is a question for a rendering
//! engine, and this crate does not have one. So the rules here are limited to
//! constructs that overflow *by construction*, and everything else is advisory.
//!
//! That split is the point rather than a limitation. A blocking rule with a
//! rendering-shaped guess behind it would fire on correct layouts, and a gate
//! that fires on correct work is a gate that gets switched off — the lesson
//! already paid for once in [`crate::refs`], where TypeScript type arguments
//! were read as JSX and reported every generated component as broken.
//!
//! ## What overflows by construction
//!
//! `width: 100vw` is the one genuinely unambiguous case. On any platform with
//! classic (space-occupying) scrollbars, the viewport width `100vw` reports
//! *includes* the vertical scrollbar gutter, while the containing block excludes
//! it. So a `100vw` element inside a page that scrolls vertically is wider than
//! its container by exactly the scrollbar width, every time. `width: 100%` is
//! almost always what was meant.
//!
//! Even that is only blocking when the project sets no `overflow-x` guard
//! anywhere — full-bleed sections legitimately use `100vw` behind
//! `overflow-x: hidden`, and flagging those would be the false positive this
//! module exists to avoid.
//!
//! Fixed pixel widths and unconstrained media are real smells but genuinely
//! ambiguous — a desktop-only tool may fix its width on purpose — so they
//! inform the report without failing the gate.

/// One overflow defect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverflowIssue {
    /// Stable rule identifier.
    pub id: &'static str,
    /// What is wrong, as a fact.
    pub detail: String,
    /// Does this fail the gate?
    pub blocking: bool,
}

/// The narrowest viewport a responsive layout is expected to serve.
///
/// 360 CSS pixels — narrower than an iPhone SE (375) and matching the common
/// Android floor, so a width above it is genuinely unserveable somewhere real
/// rather than merely unfashionable.
pub const MIN_VIEWPORT_PX: u32 = 360;

/// Does this source guard against horizontal overflow?
///
/// Swept across the whole project before judging any file: the guard is
/// conventionally in a global stylesheet while `100vw` is used in a component.
pub fn guards_overflow_x(src: &str) -> bool {
    let compact: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("overflow-x:hidden")
        || compact.contains("overflow-x:clip")
        || compact.contains("overflow:hidden")
        || compact.contains("overflow:clip")
}

/// Does this source constrain media to its container?
pub fn constrains_media(src: &str) -> bool {
    let compact: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("max-width:100%") || compact.contains("max-w-full")
}

/// `100vw` widths, which exceed their container by the scrollbar width.
pub fn viewport_width(src: &str, project_guards_overflow_x: bool) -> Vec<OverflowIssue> {
    let compact: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    let uses = compact.contains("width:100vw")
        || compact.contains("w-screen")
        || compact.contains("w-[100vw]");
    if !uses {
        return Vec::new();
    }
    vec![OverflowIssue {
        id: "overflow-viewport-width",
        detail: if project_guards_overflow_x {
            "a 100vw width exceeds its container by the scrollbar width; the project's \
             overflow-x guard contains it, but `width: 100%` is what this usually means"
                .into()
        } else {
            "a 100vw width exceeds its container by the scrollbar width and the project \
             sets no overflow-x guard — this scrolls sideways wherever scrollbars take \
             space. `width: 100%` is almost certainly what was meant"
                .into()
        },
        // Guarded, it is a smell; unguarded, it is a horizontal scrollbar.
        blocking: !project_guards_overflow_x,
    }]
}

/// Fixed widths wider than the narrowest supported viewport.
///
/// Advisory: a desktop-only tool may fix its width deliberately, and this
/// cannot tell that apart from an accident without knowing the product.
pub fn fixed_width(src: &str) -> Vec<OverflowIssue> {
    let mut out = Vec::new();
    let mut seen: Vec<u32> = Vec::new();
    for px in declared_widths(src) {
        if px > MIN_VIEWPORT_PX && !seen.contains(&px) {
            seen.push(px);
            out.push(OverflowIssue {
                id: "overflow-fixed-width",
                detail: format!(
                    "a fixed width of {px}px exceeds the {MIN_VIEWPORT_PX}px minimum \
                     viewport and cannot shrink"
                ),
                blocking: false,
            });
        }
    }
    out
}

/// Images with no constraint keeping them inside their container.
///
/// Advisory: the constraint is conventionally a single global rule, and its
/// absence is a smell rather than proof of overflow.
pub fn unconstrained_media(src: &str, project_constrains_media: bool) -> Vec<OverflowIssue> {
    if project_constrains_media || !src.contains("<img") {
        return Vec::new();
    }
    vec![OverflowIssue {
        id: "overflow-unconstrained-media",
        detail: "an image is present and no `max-width: 100%` rule anywhere in the project \
                 keeps images inside their container"
            .into(),
        blocking: false,
    }]
}

/// Every fixed pixel width declared in `src`, in CSS or Tailwind arbitrary form.
///
/// `max-width` is excluded: it *is* the constraint, so reading it as a fixed
/// width would flag the fix as the defect.
fn declared_widths(src: &str) -> Vec<u32> {
    let compact: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = Vec::new();
    for prop in ["width:", "min-width:"] {
        let mut from = 0;
        while let Some(rel) = compact[from..].find(prop) {
            let at = from + rel;
            from = at + prop.len();
            // `max-width:` and `min-width:` both end in `width:`; only skip the
            // one that is genuinely a constraint.
            if prop == "width:" && compact[..at].ends_with("max-") {
                continue;
            }
            if prop == "width:" && compact[..at].ends_with("min-") {
                continue; // counted by its own pass
            }
            if let Some(px) = leading_px(&compact[from..]) {
                out.push(px);
            }
        }
    }
    // Tailwind arbitrary widths: `w-[420px]`.
    let mut from = 0;
    while let Some(rel) = compact[from..].find("w-[") {
        let at = from + rel + 3;
        from = at;
        if let Some(px) = leading_px(&compact[at..]) {
            out.push(px);
        }
    }
    out
}

/// A leading integer followed by `px`, if that is what `s` starts with.
fn leading_px(s: &str) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || !s[digits.len()..].starts_with("px") {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unguarded_viewport_width_blocks() {
        let issues = viewport_width(".hero{width:100vw}", false);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].blocking, "unguarded 100vw is a horizontal scrollbar");
        assert!(issues[0].detail.contains("width: 100%"), "names what was probably meant");
    }

    #[test]
    fn guarded_viewport_width_is_only_a_smell() {
        // Full-bleed sections legitimately use 100vw behind an overflow guard.
        let issues = viewport_width(".hero{width:100vw}", true);
        assert_eq!(issues.len(), 1);
        assert!(!issues[0].blocking, "a guarded full-bleed section is a real pattern");
    }

    #[test]
    fn the_guard_is_recognised_in_its_usual_spellings() {
        for css in [
            "body{overflow-x:hidden}",
            "body { overflow-x : clip }",
            "html{overflow:hidden}",
        ] {
            assert!(guards_overflow_x(css), "missed guard: {css}");
        }
        assert!(!guards_overflow_x("body{overflow-y:auto}"));
    }

    #[test]
    fn tailwind_full_screen_width_counts() {
        assert_eq!(viewport_width(r#"<div class="w-screen">"#, false).len(), 1);
        assert_eq!(viewport_width(r#"<div class="w-[100vw]">"#, false).len(), 1);
    }

    #[test]
    fn fixed_widths_above_the_minimum_viewport_are_advisory() {
        let issues = fixed_width(".panel{width:420px}");
        assert_eq!(issues.len(), 1);
        assert!(!issues[0].blocking, "a desktop-only tool may fix its width on purpose");
        assert!(issues[0].detail.contains("420px"));
    }

    #[test]
    fn a_max_width_is_the_fix_and_must_not_be_read_as_the_defect() {
        assert!(fixed_width(".panel{max-width:420px}").is_empty());
    }

    #[test]
    fn min_width_is_counted_because_it_cannot_shrink() {
        assert_eq!(fixed_width(".panel{min-width:800px}").len(), 1);
    }

    #[test]
    fn widths_within_the_minimum_viewport_are_fine() {
        assert!(fixed_width(".chip{width:320px}").is_empty());
        assert!(fixed_width(".chip{width:360px}").is_empty(), "exactly the floor still fits");
    }

    #[test]
    fn tailwind_arbitrary_widths_are_read() {
        assert_eq!(fixed_width(r#"<div class="w-[420px]">"#).len(), 1);
        assert!(fixed_width(r#"<div class="w-[320px]">"#).is_empty());
    }

    #[test]
    fn each_distinct_width_is_reported_once() {
        assert_eq!(fixed_width(".a{width:420px}.b{width:420px}.c{width:900px}").len(), 2);
    }

    #[test]
    fn media_is_only_flagged_when_nothing_constrains_it() {
        let markup = r#"<img src="/a.png" alt="a" />"#;
        assert!(unconstrained_media(markup, true).is_empty(), "a global rule covers it");
        assert_eq!(unconstrained_media(markup, false).len(), 1);
        // No image, nothing to constrain.
        assert!(unconstrained_media("<p>text</p>", false).is_empty());
    }

    #[test]
    fn media_constraint_is_recognised_in_css_and_tailwind() {
        assert!(constrains_media("img{max-width:100%}"));
        assert!(constrains_media(r#"<img class="max-w-full" />"#));
        assert!(!constrains_media("img{width:100%}"));
    }
}
