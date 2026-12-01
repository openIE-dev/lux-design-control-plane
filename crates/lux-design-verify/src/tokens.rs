//! Design-token integrity — definitions, usages, and literals that escape them.
//!
//! Hand-scanned rather than regex-driven, matching the house preference for
//! dependency-light checks. The scanners are deliberately conservative: a
//! design gate that fires on correct code gets switched off, and a gate that is
//! off is worth less than no gate at all. Where a construct is ambiguous, these
//! functions stay silent.

use std::collections::BTreeSet;

/// Every custom property **defined** in `src` — the `--name` of a `--name:`
/// declaration, without the leading dashes.
///
/// A `--name` appearing inside `var(--name)` is a *usage*, not a definition,
/// and is excluded; without that exclusion every usage would define itself and
/// the dangling check could never fire.
pub fn defined_properties(src: &str) -> Vec<String> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    for (i, _) in src.match_indices("--") {
        if inside_var_call(src, i) {
            continue;
        }
        let start = i + 2;
        let end = ident_end(bytes, start);
        if end == start {
            continue;
        }
        // A definition is `--name` followed (after optional space) by a colon.
        let mut j = end;
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b':' {
            out.push(src[start..end].to_string());
        }
    }
    out
}

/// Every custom property **used** via `var(--name)` in `src`.
pub fn used_properties(src: &str) -> Vec<String> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    for (i, _) in src.match_indices("var(") {
        let mut j = i + 4;
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        if !src[j..].starts_with("--") {
            continue;
        }
        let start = j + 2;
        let end = ident_end(bytes, start);
        if end > start {
            out.push(src[start..end].to_string());
        }
    }
    out
}

/// Properties used in `src` that no file in the project defines.
///
/// `var(--x, fallback)` still counts as dangling: a fallback makes the page
/// render, but a token that resolves only to its fallback is a hole in the
/// design system, which is exactly what this rule exists to find.
pub fn dangling(src: &str, defined: &BTreeSet<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    used_properties(src)
        .into_iter()
        .filter(|name| !defined.contains(name))
        .filter(|name| seen.insert(name.clone()))
        .collect()
}

/// Colour literals that bypass the token system.
///
/// Only literals in *authored* positions are reported. A hex inside a
/// `--token:` definition is the token system working, not a bypass, so it is
/// skipped — otherwise every theme file would be the worst offender in the
/// report.
pub fn raw_colors(src: &str) -> Vec<String> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, _) in src.match_indices('#') {
        let start = i + 1;
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
            end += 1;
        }
        let len = end - start;
        if !matches!(len, 3 | 4 | 6 | 8) {
            continue;
        }
        // A longer run of hex digits is an id or a hash, not a colour.
        if end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            continue;
        }
        if defines_a_token(src, i) {
            continue;
        }
        let lit = &src[i..end];
        if seen.insert(lit.to_string()) {
            out.push(lit.to_string());
        }
    }
    out
}

/// Is the `--` at `idx` inside the parentheses of a `var(` call?
///
/// Scans backwards over the small window a `var(` prefix can occupy rather
/// than tracking paren depth across the file — enough to separate a usage from
/// a definition, and it cannot run long on pathological input.
fn inside_var_call(src: &str, idx: usize) -> bool {
    let window = idx.saturating_sub(8);
    src[window..idx].trim_end().ends_with("var(")
}

/// Does the line containing byte `idx` declare a custom property?
fn defines_a_token(src: &str, idx: usize) -> bool {
    let line_start = src[..idx].rfind('\n').map_or(0, |n| n + 1);
    src[line_start..idx].contains("--")
}

/// End of the `[A-Za-z0-9_-]` run starting at `start`.
fn ident_end(bytes: &[u8], start: usize) -> usize {
    let mut end = start;
    while end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-' || bytes[end] == b'_')
    {
        end += 1;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn finds_definitions_and_ignores_usages() {
        let css = ":root { --brand: #1a1a2e; --ink: var(--brand); }";
        let defs = defined_properties(css);
        assert_eq!(defs, vec!["brand", "ink"], "var(--brand) is a usage, not a definition");
    }

    #[test]
    fn a_usage_does_not_define_itself() {
        // Without the var( exclusion this file would look self-consistent and
        // the dangling rule could never fire.
        let src = "color: var(--ghost);";
        assert!(defined_properties(src).is_empty());
        assert_eq!(used_properties(src), vec!["ghost"]);
    }

    #[test]
    fn dangling_is_the_set_difference() {
        let src = "a{color:var(--brand)} b{color:var(--ghost)}";
        assert_eq!(dangling(src, &set(&["brand"])), vec!["ghost"]);
        assert!(dangling(src, &set(&["brand", "ghost"])).is_empty());
    }

    #[test]
    fn a_fallback_does_not_excuse_a_missing_token() {
        let src = "color: var(--ghost, #fff);";
        assert_eq!(dangling(src, &BTreeSet::new()), vec!["ghost"]);
    }

    #[test]
    fn each_dangling_token_is_reported_once() {
        let src = "a{color:var(--ghost)} b{color:var(--ghost)}";
        assert_eq!(dangling(src, &BTreeSet::new()).len(), 1);
    }

    #[test]
    fn hex_in_a_token_definition_is_the_system_working() {
        assert!(raw_colors(":root { --brand: #1a1a2e; }").is_empty());
        assert_eq!(raw_colors("<div style={{color:'#ff0000'}} />"), vec!["#ff0000"]);
    }

    #[test]
    fn recognises_every_valid_hex_length_and_rejects_ids() {
        assert_eq!(raw_colors("a{color:#abc}").len(), 1, "3-digit");
        assert_eq!(raw_colors("a{color:#abcd}").len(), 1, "4-digit with alpha");
        assert_eq!(raw_colors("a{color:#aabbcc}").len(), 1, "6-digit");
        assert_eq!(raw_colors("a{color:#aabbccdd}").len(), 1, "8-digit with alpha");
        // Not colours: an anchor, and a hex run of the wrong length.
        assert!(raw_colors("<a href='#section'>x</a>").is_empty());
        assert!(raw_colors("id: #abcde").is_empty());
    }

    #[test]
    fn handles_whitespace_in_var_calls() {
        assert_eq!(used_properties("color: var( --spaced )"), vec!["spaced"]);
    }
}
