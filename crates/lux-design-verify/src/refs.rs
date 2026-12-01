//! Component-reference integrity — every `<Foo>` used is imported or defined.
//!
//! This is the design-side equivalent of a compiler catching an undefined
//! symbol, and it matters more for generated UI than for handwritten UI: a
//! model that invents a plausible component name produces a file that *reads*
//! correctly and fails only at render. A deterministic check catches it before
//! the loop ever claims success.
//!
//! Conservative by construction. Ambiguity resolves toward silence, because a
//! rule that fires on correct code is a rule the loop learns to route around.

use std::collections::BTreeSet;

/// Capitalised elements used in `src` that are neither imported nor defined in
/// the same file, in first-use order.
pub fn unresolved(src: &str) -> Vec<String> {
    let resolved = resolved_names(src);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for name in used_components(src) {
        // `<Foo.Bar>` is resolved by whatever provides `Foo`.
        let root = name.split('.').next().unwrap_or(&name).to_string();
        if resolved.contains(&root) {
            continue;
        }
        if seen.insert(root.clone()) {
            out.push(root);
        }
    }
    out
}

/// Every capitalised JSX element opened in `src`.
///
/// Lowercase tags are intrinsic HTML elements and are never reported; `<>` is a
/// fragment and has no name to resolve.
pub fn used_components(src: &str) -> Vec<String> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    for (i, _) in src.match_indices('<') {
        let start = i + 1;
        if start >= bytes.len() || !bytes[start].is_ascii_uppercase() {
            continue;
        }
        // A `<` glued to the end of an identifier opens a TYPE ARGUMENT, not
        // an element: `useRef<HTMLDivElement>`, `Map<string, HTMLElement>`,
        // `React.FC<Props>`. Reading those as JSX reported every generated
        // React, Qwik and Solid component as referencing an undefined
        // `<HTMLDivElement>` — a rule firing on correct code, which is worse
        // than no rule. JSX always opens after a delimiter or whitespace.
        if i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_') {
            continue;
        }
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'.' || bytes[end] == b'_')
        {
            end += 1;
        }
        // Only a real JSX element boundary counts; this rejects prose and
        // comparisons like `if (A < B)` that happen to precede a capital.
        if end < bytes.len() && !matches!(bytes[end], b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/') {
            continue;
        }
        out.push(src[start..end].trim_end_matches('.').to_string());
    }
    out
}

/// Components the framework itself provides without an import.
///
/// Nuxt and Astro auto-import their built-ins, and Vue projects commonly
/// auto-register components from `components/`. Flagging these would report a
/// correct file as broken. Deliberately a short, named list rather than a
/// blanket exemption for `.vue`, so a genuinely invented component in a Vue
/// file is still caught.
const FRAMEWORK_AMBIENT: &[&str] = &[
    // Nuxt
    "NuxtPage", "NuxtLayout", "NuxtLink", "NuxtLoadingIndicator", "NuxtWelcome",
    "NuxtRouteAnnouncer", "NuxtErrorBoundary", "NuxtImg", "NuxtPicture",
    "ClientOnly", "DevOnly", "Teleport", "Transition", "TransitionGroup",
    "KeepAlive", "Suspense", "Component",
    // Vue Router
    "RouterView", "RouterLink",
    // React / framework routing outlets
    "Outlet", "Fragment",
];

/// Names this file can legitimately reference: imports plus local declarations.
fn resolved_names(src: &str) -> BTreeSet<String> {
    let mut names: BTreeSet<String> =
        FRAMEWORK_AMBIENT.iter().map(|s| (*s).to_string()).collect();
    for line in src.lines() {
        let t = line.trim_start();
        if t.starts_with("import ") {
            collect_import(t, &mut names);
        }
        // Local declarations, with or without `export`.
        let d = t.strip_prefix("export ").unwrap_or(t).trim_start();
        for kw in ["const ", "let ", "var ", "function ", "class "] {
            if let Some(rest) = d.strip_prefix(kw)
                && let Some(name) = leading_ident(rest.trim_start()) {
                    names.insert(name);
                }
        }
        // Vue's options API registers components by name in an object literal.
        if t.starts_with("components:") {
            for part in t.trim_start_matches("components:").split([',', '{', '}']) {
                if let Some(name) = leading_ident(part.trim()) {
                    names.insert(name);
                }
            }
        }
    }
    names
}

/// Pull every binding out of one `import` line.
///
/// Handles the three shapes that matter: default (`import X from`), named
/// (`import { X, Y as Z }`), and namespace (`import * as X`).
fn collect_import(line: &str, names: &mut BTreeSet<String>) {
    let body = line.trim_start_matches("import ");
    let body = body.split(" from ").next().unwrap_or(body);

    if let Some(rest) = body.trim().strip_prefix("* as ") {
        if let Some(name) = leading_ident(rest.trim()) {
            names.insert(name);
        }
        return;
    }
    // A default binding sits before any brace.
    if let Some(head) = body.split('{').next()
        && let Some(name) = leading_ident(head.trim().trim_end_matches(',').trim()) {
            names.insert(name);
        }
    // Named bindings inside the braces; `X as Z` binds `Z`.
    if let Some(open) = body.find('{') {
        let inner = &body[open + 1..];
        let inner = inner.split('}').next().unwrap_or(inner);
        for part in inner.split(',') {
            let part = part.trim();
            let bound = part.rsplit(" as ").next().unwrap_or(part);
            if let Some(name) = leading_ident(bound.trim()) {
                names.insert(name);
            }
        }
    }
}

/// The identifier at the start of `s`, if it starts with one.
fn leading_ident(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_' || bytes[0] == b'$')
    {
        return None;
    }
    let mut end = 0;
    while end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'$')
    {
        end += 1;
    }
    Some(s[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intrinsic_elements_are_never_reported() {
        assert!(unresolved("export const A = () => <div><span/></div>;").is_empty());
    }

    #[test]
    fn fragments_have_no_name_to_resolve() {
        assert!(unresolved("export const A = () => <><b/></>;").is_empty());
    }

    #[test]
    fn an_invented_component_is_caught() {
        let src = "import { Button } from './button';\nexport const P = () => <><Button/><Mystery/></>;";
        assert_eq!(unresolved(src), vec!["Mystery"]);
    }

    #[test]
    fn resolves_all_three_import_shapes() {
        assert!(unresolved("import Default from 'x';\nconst A = () => <Default/>;").is_empty());
        assert!(unresolved("import { Named } from 'x';\nconst A = () => <Named/>;").is_empty());
        assert!(unresolved("import * as NS from 'x';\nconst A = () => <NS.Thing/>;").is_empty());
    }

    #[test]
    fn a_renamed_import_binds_the_new_name() {
        let src = "import { Old as New } from 'x';\nconst A = () => <New/>;";
        assert!(unresolved(src).is_empty());
        // …and the original name is no longer in scope.
        let src = "import { Old as New } from 'x';\nconst A = () => <Old/>;";
        assert_eq!(unresolved(src), vec!["Old"]);
    }

    #[test]
    fn a_default_and_named_import_on_one_line_both_bind() {
        let src = "import React, { useState } from 'react';\nconst A = () => <React.Fragment/>;";
        assert!(unresolved(src).is_empty());
    }

    #[test]
    fn locally_declared_components_resolve() {
        for decl in [
            "const Card = () => <i/>;",
            "function Card() { return <i/>; }",
            "class Card {}",
            "export const Card = () => <i/>;",
        ] {
            let src = format!("{decl}\nconst P = () => <Card/>;");
            assert!(unresolved(&src).is_empty(), "should resolve: {decl}");
        }
    }

    #[test]
    fn vue_options_api_registration_resolves() {
        let src = "components: { Card, Panel }\nconst P = () => <Card/>;";
        assert!(unresolved(src).is_empty());
    }

    #[test]
    fn typescript_generics_are_not_jsx() {
        // THE FALSE POSITIVE THAT MATTERED: every generated React, Qwik and
        // Solid component uses a typed ref, and reading the type argument as an
        // element reported all of them as broken.
        assert!(unresolved("const ref = useRef<HTMLDivElement | null>(null);").is_empty());
        assert!(unresolved("const root = useSignal<HTMLDivElement>();").is_empty());
        assert!(unresolved("const m = new Map<string, HTMLElement>();").is_empty());
        assert!(unresolved("const C: React.FC<Props> = () => <div/>;").is_empty());
        // …while a real element in the same file is still caught.
        let src = "const ref = useRef<HTMLDivElement>(null);\nconst P = () => <Ghost/>;";
        assert_eq!(unresolved(src), vec!["Ghost"]);
    }

    #[test]
    fn framework_provided_components_need_no_import() {
        // Nuxt auto-imports its built-ins; flagging them reports correct code.
        assert!(unresolved("<template><NuxtPage /></template>").is_empty());
        assert!(unresolved("const A = () => <Outlet/>;").is_empty());
        // The exemption is a named list, not a blanket pass for the file type.
        assert_eq!(unresolved("<template><MadeUpThing /></template>"), vec!["MadeUpThing"]);
    }

    #[test]
    fn a_comparison_is_not_a_jsx_element() {
        // `A < B` must not read as an unresolved `<B>`.
        assert!(unresolved("const ok = A < Bound && x;").is_empty());
    }

    #[test]
    fn each_unresolved_name_is_reported_once() {
        let src = "const P = () => <><Ghost/><Ghost/></>;";
        assert_eq!(unresolved(src), vec!["Ghost"]);
    }

    #[test]
    fn closing_tags_are_not_counted_separately() {
        let src = "const P = () => <Ghost>x</Ghost>;";
        assert_eq!(unresolved(src), vec!["Ghost"]);
    }
}
