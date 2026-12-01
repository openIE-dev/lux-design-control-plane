//! # lux-design-verify — the deterministic gate for generated design.
//!
//! ## Why this crate exists
//!
//! Lux already owns two halves that were never joined. [`lux_a11y`] computes
//! real, deterministic facts about generated markup — WCAG contrast ratios,
//! heading order, form labelling, ARIA validity. And [`lux_code_agent::verify`]
//! turns a deterministic fact into a *gate*: run before, run after, keep the
//! change only if the measured signal strictly improved.
//!
//! But the audit was only ever wired into **surfaces** — the API, the CLI, the
//! MCP server, the desktop app. Nine crates depend on `lux-a11y` and every one
//! of them renders a report a human reads. Not one generation crate
//! (`prompt2ui`, `app_gen`, `framework_codegen`) and not the routing crate
//! depend on it. So design output was judged by a *model's* critique
//! ([`prompt2ui::critique`] prompts an LLM and parses its prose) while code
//! output was judged by an executed test suite. One side had a sensor; the
//! other had an opinion.
//!
//! That asymmetry is the state of the art everywhere, not just here. The 2026
//! harness literature names the "behaviour harness" — functional checking of
//! what was actually built — as the least mature of the three harness
//! categories, and observes that no shipping agent harness verifies its own
//! output with anything but another model. Design generation is the extreme
//! case: the industry's entire quality story for it is an LLM judge.
//!
//! This crate closes that. It is a [`Check`] — the same trait a `cargo test`
//! verifier implements — so generated UI rides the identical
//! route→verify→escalate loop that code rides, and a design change is kept for
//! the same reason a code change is: **the measured delta improved**, not
//! because a model said it looked good.
//!
//! ## What is checked, and what is not
//!
//! Every rule here is *computational* in the feedforward/feedback sense: it is
//! deterministic, fast, and has no model in the loop. Taste is not checked, and
//! deliberately so — an inferential critique is a separate instrument, and
//! conflating the two is how "the linter passed" becomes "the design is good".
//!
//! | Rule | Blocking | What it proves |
//! |---|---|---|
//! | [`Rule::Accessibility`] | Critical + Serious only | WCAG facts via [`lux_a11y`] |
//! | [`Rule::TokenResolution`] | yes | Every `var(--x)` resolves to a definition |
//! | [`Rule::ComponentRefs`] | yes | Every `<Foo>` used is imported or defined |
//! | [`Rule::RawColor`] | no (advisory) | Colour literals bypassing the token system |
//!
//! Moderate and minor a11y issues are advisory on purpose. A gate that can
//! never go green is not a gate — it is a permanent red light that teaches the
//! loop to ignore it.
//!
//! ## Scoring
//!
//! One `(file, rule)` pair is one unit, mirroring one test in a suite. That
//! granularity is what makes the delta meaningful: fixing three dangling tokens
//! in one file moves the count, so [`improved`](lux_code_agent::verify::improved)
//! can see partial progress instead of a single all-or-nothing bit.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lux_a11y::audit::{A11yAudit, Severity};

pub mod focus;
pub mod gate;
pub mod overflow;
pub mod refs;
pub mod tokens;

pub use gate::{Check, Verdict, VerifierResult, improved, regressed, verdict};

/// Directory names never worth scanning — build output and dependencies.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    "build",
    ".next",
    ".svelte-kit",
    "vendor",
    "coverage",
];

/// Which deterministic rule produced a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// WCAG facts, delegated to [`lux_a11y`].
    Accessibility,
    /// Every `var(--token)` used has a definition somewhere in the project.
    TokenResolution,
    /// Every capitalised JSX/Vue element is imported or locally defined.
    ComponentRefs,
    /// Colour literals in markup that bypass the design-token system.
    RawColor,
    /// Interactive elements a keyboard cannot reach, and focus indicators
    /// removed with nothing put back.
    FocusOrder,
    /// Constructs that overflow their container horizontally.
    LayoutOverflow,
}

impl Rule {
    /// Stable identifier for logs and audit records.
    pub fn id(self) -> &'static str {
        match self {
            Rule::Accessibility => "a11y",
            Rule::TokenResolution => "token-resolution",
            Rule::ComponentRefs => "component-refs",
            Rule::RawColor => "raw-color",
            Rule::FocusOrder => "focus-order",
            Rule::LayoutOverflow => "layout-overflow",
        }
    }

    /// Can a finding from this rule fail the gate at all?
    ///
    /// [`Rule::RawColor`] never does: a hand-picked colour is sometimes the
    /// right call, and failing on it would make the gate unpassable for
    /// legitimate work. [`Rule::Accessibility`], [`Rule::FocusOrder`] and
    /// [`Rule::LayoutOverflow`] decide *per finding* — severity for the first,
    /// and for the others whether the construct is wrong by construction or
    /// merely a smell.
    pub fn blocking(self) -> bool {
        !matches!(self, Rule::RawColor)
    }
}

/// One deterministic finding, anchored to a file.
#[derive(Debug, Clone)]
pub struct Finding {
    pub rule: Rule,
    /// Path relative to the scanned root.
    pub file: PathBuf,
    /// What is wrong, stated as a fact rather than a suggestion.
    pub message: String,
    /// Whether this finding fails the gate.
    pub blocking: bool,
}

/// The full result of one design verification pass.
#[derive(Debug, Clone, Default)]
pub struct DesignReport {
    pub findings: Vec<Finding>,
    /// `(file, rule)` units that ran clean.
    pub units_passed: u32,
    /// `(file, rule)` units with at least one blocking finding.
    pub units_failed: u32,
    /// How many files were scanned at all.
    pub files_scanned: u32,
}

impl DesignReport {
    /// Findings that fail the gate.
    pub fn blocking(&self) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(|f| f.blocking)
    }

    /// A one-line summary in the shape a test runner would print, so it reads
    /// the same as a shell verifier's tail line in the audit log.
    pub fn summary(&self) -> String {
        let advisory = self.findings.len() - self.blocking().count();
        format!(
            "design check: {} passed; {} failed; {} advisory across {} files",
            self.units_passed,
            self.units_failed,
            advisory,
            self.files_scanned
        )
    }

    /// Render the blocking findings as agent-readable evidence.
    ///
    /// This is the text a failed rung hands to the next one. It carries only
    /// measured facts — never a suggested fix — for the same reason
    /// `lux_code_route::Briefing` does: the moment evidence starts containing
    /// prose, the escalation is being steered by an opinion rather than by
    /// what was observed.
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.summary());
        let mut by_rule: BTreeMap<Rule, Vec<&Finding>> = BTreeMap::new();
        for f in self.blocking() {
            by_rule.entry(f.rule).or_default().push(f);
        }
        for (rule, findings) in by_rule {
            out.push_str(&format!("\n\n[{}]", rule.id()));
            for f in findings.iter().take(20) {
                out.push_str(&format!("\n  {}: {}", f.file.display(), f.message));
            }
            if findings.len() > 20 {
                out.push_str(&format!("\n  … and {} more", findings.len() - 20));
            }
        }
        out
    }
}

/// The deterministic design gate.
///
/// Construct with [`DesignVerifier::default`] and hand it to
/// `lux_code_route::run_routed_verified_with` exactly as you would a
/// `cargo test` [`lux_code_agent::verify::Verifier`].
#[derive(Debug, Clone)]
pub struct DesignVerifier {
    /// Rules to run. Default: all of them.
    pub rules: Vec<Rule>,
    /// Treat advisory findings as blocking too. Default `false`.
    ///
    /// Turning this on is a deliberate tightening for a project that has
    /// committed fully to its token system; it is not the default because a
    /// gate that fails on a legitimate hand-picked colour trains the loop to
    /// route around it.
    pub strict: bool,
}

impl Default for DesignVerifier {
    fn default() -> Self {
        Self {
            rules: vec![
                Rule::Accessibility,
                Rule::TokenResolution,
                Rule::ComponentRefs,
                Rule::RawColor,
                Rule::FocusOrder,
                Rule::LayoutOverflow,
            ],
            strict: false,
        }
    }
}

impl DesignVerifier {
    /// Only the accessibility rule — the narrowest useful gate.
    pub fn a11y_only() -> Self {
        Self { rules: vec![Rule::Accessibility], strict: false }
    }

    fn runs(&self, rule: Rule) -> bool {
        self.rules.contains(&rule)
    }

    /// Scan `dir` and produce the full report.
    ///
    /// Never errors on an unreadable file: an individual read failure means
    /// that file contributes nothing, not that the whole gate is unavailable.
    /// A gate that goes down when one file is locked is a gate that gets
    /// switched off.
    pub fn report(&self, dir: &Path) -> DesignReport {
        let sources: Vec<(PathBuf, String)> = collect_files(dir)
            .into_iter()
            .filter_map(|(abs, rel)| std::fs::read_to_string(abs).ok().map(|src| (rel, src)))
            .collect();
        self.report_sources(&sources)
    }

    /// Verify sources held **in memory**, before anything reaches disk.
    ///
    /// This is the form the generators want. `lux_app_gen::generate` composes
    /// an `AppBundle` of `(path, content)` pairs and `lux_prompt2ui` exports a
    /// component as a string; neither has written a file yet, and neither
    /// should have to in order to be checked. Catching an invented component
    /// reference at generation time costs nothing, where catching it after a
    /// write means the bad artifact already exists somewhere.
    ///
    /// `sources` are `(relative path, contents)`. Paths drive rule selection by
    /// extension, so they must carry one.
    pub fn report_sources(&self, sources: &[(PathBuf, String)]) -> DesignReport {
        let mut report =
            DesignReport { files_scanned: sources.len() as u32, ..Default::default() };

        // Token definitions are project-wide: a component may legitimately use
        // a custom property declared in a theme file it never imports, because
        // CSS custom properties cascade. Collecting definitions across every
        // file first is what keeps this rule from firing on correct code.
        let defined: BTreeSet<String> = if self.runs(Rule::TokenResolution) {
            sources.iter().flat_map(|(_, src)| tokens::defined_properties(src)).collect()
        } else {
            BTreeSet::new()
        };

        // Three more project-wide facts, swept for the same reason as the token
        // definitions: each of these constraints is conventionally declared once
        // in a global stylesheet and relied on by every component. Judging a
        // component in isolation would report the correct split — `outline:none`
        // in a reset, `:focus-visible` in a theme — as a defect.
        let focus_style = self.runs(Rule::FocusOrder)
            && sources.iter().any(|(_, src)| focus::provides_focus_style(src));
        let overflow_guard = self.runs(Rule::LayoutOverflow)
            && sources.iter().any(|(_, src)| overflow::guards_overflow_x(src));
        let media_constrained = self.runs(Rule::LayoutOverflow)
            && sources.iter().any(|(_, src)| overflow::constrains_media(src));

        for (rel, src) in sources {
            let src = src.as_str();
            let kind = FileKind::of(rel);

            if self.runs(Rule::Accessibility) && kind.is_markup() {
                self.unit(&mut report, rel, Rule::Accessibility, a11y_findings(src, rel));
            }
            if self.runs(Rule::TokenResolution) {
                let f = tokens::dangling(src, &defined)
                    .into_iter()
                    .map(|name| Finding {
                        rule: Rule::TokenResolution,
                        file: rel.clone(),
                        message: format!("var(--{name}) has no definition in the project"),
                        blocking: true,
                    })
                    .collect();
                self.unit(&mut report, rel, Rule::TokenResolution, f);
            }
            if self.runs(Rule::ComponentRefs) && kind.is_component() {
                let f = refs::unresolved(src)
                    .into_iter()
                    .map(|name| Finding {
                        rule: Rule::ComponentRefs,
                        file: rel.clone(),
                        message: format!("<{name}> is used but never imported or defined"),
                        blocking: true,
                    })
                    .collect();
                self.unit(&mut report, rel, Rule::ComponentRefs, f);
            }
            if self.runs(Rule::RawColor) && (kind.is_markup() || kind.is_component()) {
                let blocking = self.strict;
                let f = tokens::raw_colors(src)
                    .into_iter()
                    .map(|lit| Finding {
                        rule: Rule::RawColor,
                        file: rel.clone(),
                        message: format!("colour literal `{lit}` bypasses the design tokens"),
                        blocking,
                    })
                    .collect();
                self.unit(&mut report, rel, Rule::RawColor, f);
            }
            if self.runs(Rule::FocusOrder) {
                let mut f: Vec<Finding> = Vec::new();
                if kind.is_markup() {
                    f.extend(focus::unfocusable_interactive(src).into_iter().map(|i| Finding {
                        rule: Rule::FocusOrder,
                        file: rel.clone(),
                        message: format!("{} ({}): {}", i.id, i.wcag, i.detail),
                        blocking: i.blocking || self.strict,
                    }));
                }
                f.extend(focus::focus_indicator_removed(src, focus_style).into_iter().map(|i| {
                    Finding {
                        rule: Rule::FocusOrder,
                        file: rel.clone(),
                        message: format!("{} ({}): {}", i.id, i.wcag, i.detail),
                        blocking: i.blocking || self.strict,
                    }
                }));
                self.unit(&mut report, rel, Rule::FocusOrder, f);
            }
            if self.runs(Rule::LayoutOverflow) {
                let mut issues = overflow::viewport_width(src, overflow_guard);
                issues.extend(overflow::fixed_width(src));
                if kind.is_markup() {
                    issues.extend(overflow::unconstrained_media(src, media_constrained));
                }
                let f = issues
                    .into_iter()
                    .map(|i| Finding {
                        rule: Rule::LayoutOverflow,
                        file: rel.clone(),
                        message: format!("{}: {}", i.id, i.detail),
                        blocking: i.blocking || self.strict,
                    })
                    .collect();
                self.unit(&mut report, rel, Rule::LayoutOverflow, f);
            }
        }
        report
    }

    /// Record one `(file, rule)` unit and fold its findings into the tally.
    fn unit(&self, report: &mut DesignReport, _rel: &Path, _rule: Rule, findings: Vec<Finding>) {
        if findings.iter().any(|f| f.blocking) {
            report.units_failed += 1;
        } else {
            report.units_passed += 1;
        }
        report.findings.extend(findings);
    }
}

impl Check for DesignVerifier {
    fn describe(&self) -> String {
        let rules: Vec<&str> = self.rules.iter().map(|r| r.id()).collect();
        format!(
            "design-verify [{}]{}",
            rules.join(", "),
            if self.strict { " strict" } else { "" }
        )
    }

    fn run(&self, dir: &Path) -> std::io::Result<VerifierResult> {
        let report = self.report(dir);
        Ok(VerifierResult {
            ok: report.units_failed == 0,
            passed: Some(report.units_passed),
            failed: Some(report.units_failed),
            summary: report.summary(),
        })
    }
}

/// What kind of file this is, which decides the applicable rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    /// Renderable markup — a11y checks apply.
    Markup,
    /// A component source that also renders markup.
    Component,
    /// Stylesheet — contributes token definitions only.
    Style,
}

impl FileKind {
    fn of(path: &Path) -> Self {
        match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "html" | "htm" => FileKind::Markup,
            "jsx" | "tsx" | "vue" | "svelte" => FileKind::Component,
            _ => FileKind::Style,
        }
    }

    /// Vue and Svelte single-file components contain real markup, so they get
    /// the a11y pass as well as the component pass.
    fn is_markup(self) -> bool {
        matches!(self, FileKind::Markup | FileKind::Component)
    }

    fn is_component(self) -> bool {
        matches!(self, FileKind::Component)
    }
}

/// Rules that describe a whole **document** and are meaningless on a fragment.
///
/// A component file composed into a layout does not own the page's `<main>`
/// landmark, its single `<h1>`, its skip link, or its `lang` attribute — the
/// layout does. Judging every fragment against them would hold generated
/// components permanently red for a defect that belongs one level up, and a
/// gate that can never go green is a gate the loop learns to ignore.
///
/// So these fire only where they can actually be satisfied: a real document.
/// The corresponding fix belongs in the layout, where the design gate does
/// still check it.
const DOCUMENT_SCOPED: &[&str] = &[
    "heading-h1-missing",
    "heading-h1-multiple",
    "html-lang-missing",
    "landmark-main-missing",
    "landmark-nav-missing",
    "landmark-footer-missing",
    "focus-skip-link",
];

/// Rules a document can only satisfy once its composed content is present.
///
/// A *shell* — a root layout with a `{children}` slot — is a document by
/// structure but not by content: its headings arrive from whatever page is
/// composed into it, and the audit cannot see through the slot.
///
/// The distinction matters because the two halves have opposite correct fixes.
/// `<main>` and `lang` genuinely belong to the shell and it is checked for
/// them. An `<h1>` does not — adding one to the layout would put a duplicate
/// heading on every page in the app, which is a worse defect than the one it
/// silenced.
const CONTENT_DEPENDENT: &[&str] = &[
    "heading-h1-missing",
    "heading-h1-multiple",
    "heading-skip-level",
    "landmark-nav-missing",
    "landmark-footer-missing",
];

/// Does this source define a whole document rather than a fragment?
fn is_document(src: &str) -> bool {
    src.contains("<html") || src.contains("<!DOCTYPE") || src.contains("<!doctype")
}

/// Is this a layout shell whose content is composed in elsewhere?
///
/// Every framework spells its slot differently, and a spelling this misses is a
/// shell judged as a complete document — which is how SvelteKit's `app.html`
/// and TanStack's `__root.tsx` were first reported as missing an `<h1>` they
/// can never legitimately own.
fn is_shell(src: &str) -> bool {
    const SLOTS: &[&str] = &[
        "{children}",        // React, Next.js, Remix
        "<slot",             // Vue, Svelte, Astro, web components
        "%sveltekit.body%",  // SvelteKit app.html
        "<Outlet",           // TanStack Start, React Router, Solid
        "<RouterView",       // Vue Router
        "<NuxtPage",         // Nuxt
        "{@render",          // Svelte 5 snippets
        "<!--app-html-->",   // Vite SSR template
        "<%- body %>",       // Express/EJS style
    ];
    if SLOTS.iter().any(|slot| src.contains(slot)) {
        return true;
    }
    // A client-side mount point is the third shell shape: an *empty* element
    // with an id, filled by JavaScript at runtime — `<main id="lux-root">`,
    // `<div id="root">`, `<div id="app">`. Its headings never appear in the
    // HTML source, so judging the source for them is judging the wrong file.
    has_empty_mount(src)
}

/// Does `src` contain an element that is empty apart from its `id`?
///
/// Matched structurally (`id="…"` immediately followed by a closing tag) rather
/// than against a list of known ids, so an app that names its mount anything at
/// all is still recognised.
fn has_empty_mount(src: &str) -> bool {
    src.match_indices("id=").any(|(i, _)| {
        let rest = &src[i..];
        let Some(close) = rest.find('>') else { return false };
        rest[close + 1..].trim_start().starts_with("</")
    })
}

/// Run the a11y audit and keep only what should fail a gate.
///
/// `Critical` and `Serious` block; `Moderate` and `Minor` are recorded as
/// advisory so they still reach the report without making the gate unpassable.
/// Document-scoped rules are dropped on fragments ([`DOCUMENT_SCOPED`]), and
/// content-dependent rules are dropped on layout shells ([`CONTENT_DEPENDENT`]).
fn a11y_findings(src: &str, rel: &Path) -> Vec<Finding> {
    let document = is_document(src);
    let shell = is_shell(src);
    A11yAudit::audit_html(src)
        .issues
        .into_iter()
        .filter(|i| document || !DOCUMENT_SCOPED.contains(&i.rule_id.as_str()))
        .filter(|i| !shell || !CONTENT_DEPENDENT.contains(&i.rule_id.as_str()))
        .map(|i| Finding {
            rule: Rule::Accessibility,
            file: rel.to_path_buf(),
            message: format!("{} ({}): {}", i.rule_id, i.wcag_criterion, i.message),
            blocking: matches!(i.severity, Severity::Critical | Severity::Serious),
        })
        .collect()
}

/// Walk `dir`, returning `(absolute, relative)` for every design-relevant file.
fn collect_files(dir: &Path) -> Vec<(PathBuf, PathBuf)> {
    const EXTS: &[&str] =
        &["html", "htm", "jsx", "tsx", "vue", "svelte", "css", "scss"];
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path.is_dir() {
                if !SKIP_DIRS.contains(&name.as_ref()) && !name.starts_with('.') {
                    stack.push(path);
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTS.contains(&e))
            {
                let rel = path.strip_prefix(dir).unwrap_or(&path).to_path_buf();
                out.push((path, rel));
            }
        }
    }
    // Deterministic order: the report, and therefore the audit log, must not
    // depend on filesystem iteration order.
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, body: &str) {
        let p = dir.join(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(p, body).unwrap();
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .join(format!("lux-design-verify-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn dangling_token_fails_the_gate() {
        let d = tmp("dangling");
        write(&d, "theme.css", ":root { --brand: #1a1a2e; }");
        write(&d, "card.jsx", "export const Card = () => <div style={{color:'var(--nope)'}} />;");
        let v = DesignVerifier { rules: vec![Rule::TokenResolution], strict: false };
        let res = v.run(&d).unwrap();
        assert!(!res.ok, "a dangling token must fail the gate");
        assert_eq!(res.failed, Some(1));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn token_defined_in_another_file_resolves() {
        // CSS custom properties cascade, so a component may use a token it
        // never imports. Checking per-file would fire on correct code.
        let d = tmp("cascade");
        write(&d, "theme.css", ":root { --brand: #1a1a2e; }");
        write(&d, "card.jsx", "export const Card = () => <div style={{color:'var(--brand)'}} />;");
        let v = DesignVerifier { rules: vec![Rule::TokenResolution], strict: false };
        assert!(v.run(&d).unwrap().ok);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn unresolved_component_fails_the_gate() {
        let d = tmp("refs");
        write(
            &d,
            "page.jsx",
            "import { Button } from './button';\nexport const P = () => <><Button/><Mystery/></>;",
        );
        let v = DesignVerifier { rules: vec![Rule::ComponentRefs], strict: false };
        let res = v.run(&d).unwrap();
        assert!(!res.ok);
        assert!(v.report(&d).findings.iter().any(|f| f.message.contains("Mystery")));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn raw_colour_is_advisory_by_default_and_blocking_under_strict() {
        let d = tmp("rawcolor");
        write(&d, "hero.jsx", "export const H = () => <div style={{color:'#ff0000'}} />;");
        let lenient = DesignVerifier { rules: vec![Rule::RawColor], strict: false };
        assert!(lenient.run(&d).unwrap().ok, "advisory must not fail the gate");
        assert_eq!(lenient.report(&d).findings.len(), 1, "but is still reported");

        let strict = DesignVerifier { rules: vec![Rule::RawColor], strict: true };
        assert!(!strict.run(&d).unwrap().ok);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_delta_is_what_the_loop_judges() {
        // The whole point of being a `Check`: the route loop's honest verdict
        // functions work on design exactly as they do on a test suite.
        use crate::gate::{Verdict, verdict};
        let d = tmp("delta");
        write(&d, "theme.css", ":root { --brand: #1a1a2e; }");
        write(&d, "a.jsx", "export const A = () => <i style={{color:'var(--gone)'}} />;");
        write(&d, "b.jsx", "export const B = () => <i style={{color:'var(--also-gone)'}} />;");
        let v = DesignVerifier { rules: vec![Rule::TokenResolution], strict: false };
        let before = v.run(&d).unwrap();
        assert_eq!(before.failed, Some(2));

        // Fix one of the two.
        write(&d, "a.jsx", "export const A = () => <i style={{color:'var(--brand)'}} />;");
        let after = v.run(&d).unwrap();
        assert_eq!(after.failed, Some(1));
        assert_eq!(verdict(&before, &after), Verdict::Improved, "partial progress is visible");

        // And going backwards is a regression, never dressed up as success.
        assert_eq!(verdict(&after, &before), Verdict::Regressed);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn build_output_is_not_scanned() {
        let d = tmp("skip");
        write(&d, "node_modules/pkg/x.jsx", "<Broken/>");
        write(&d, "dist/out.jsx", "<AlsoBroken/>");
        write(&d, "src/ok.jsx", "export const O = () => <div/>;");
        let v = DesignVerifier::default();
        assert_eq!(v.report(&d).files_scanned, 1, "only src/ok.jsx is design source");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn document_rules_do_not_fire_on_a_fragment() {
        // A page fragment does not own the document's <main> or <h1>; judging it
        // against them would hold every generated component permanently red.
        let d = tmp("fragment-scope");
        write(&d, "page.jsx", "export const P = () => <section><p>hi</p></section>;");
        let v = DesignVerifier::a11y_only();
        let report = v.report(&d);
        assert!(
            !report.findings.iter().any(|f| f.message.contains("landmark-main-missing")),
            "fragment was judged against a document rule: {:?}",
            report.findings.iter().map(|f| &f.message).collect::<Vec<_>>()
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn document_rules_do_fire_on_a_real_document() {
        let d = tmp("document-scope");
        write(&d, "index.html", "<html lang=\"en\"><body><h1>Hi</h1><p>x</p></body></html>");
        let v = DesignVerifier::a11y_only();
        let report = v.report(&d);
        assert!(
            report.findings.iter().any(|f| f.message.contains("landmark-main-missing")),
            "a real document with no <main> should be flagged"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_shell_is_checked_for_structure_but_not_for_composed_content() {
        // The layout owns <main> and lang; its <h1> arrives through the slot.
        // Requiring one here would put a duplicate heading on every page.
        let d = tmp("shell-scope");
        write(
            &d,
            "layout.html",
            "<html lang=\"en\"><body><main>{children}</main></body></html>",
        );
        let v = DesignVerifier::a11y_only();
        let report = v.report(&d);
        assert!(
            !report.findings.iter().any(|f| f.message.contains("heading-h1-missing")),
            "a shell must not be required to supply content it composes in"
        );
        assert_eq!(report.units_failed, 0, "{}", report.render());

        // But a shell that genuinely lacks <main> is still caught.
        write(&d, "layout.html", "<html lang=\"en\"><body>{children}</body></html>");
        assert!(
            v.report(&d).findings.iter().any(|f| f.message.contains("landmark-main-missing")),
            "structure the shell does own is still its responsibility"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn an_empty_mount_point_is_a_shell() {
        // The vanilla-TS entry point: `<main id="lux-root"></main>` is filled by
        // main.ts at runtime, so its headings are never in the HTML source.
        let d = tmp("mount-shell");
        write(
            &d,
            "index.html",
            "<html lang=\"en\"><body><main id=\"lux-root\"></main><script src=\"/m.js\"></script></body></html>",
        );
        let v = DesignVerifier::a11y_only();
        let report = v.report(&d);
        assert!(
            !report.findings.iter().any(|f| f.message.contains("heading-h1-missing")),
            "a runtime mount point must not be judged for content it never holds"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn describe_names_the_rules_it_will_run() {
        assert_eq!(DesignVerifier::a11y_only().describe(), "design-verify [a11y]");
        let strict = DesignVerifier { rules: vec![Rule::RawColor], strict: true };
        assert_eq!(strict.describe(), "design-verify [raw-color] strict");
    }

    #[test]
    fn evidence_carries_facts_not_advice() {
        let d = tmp("evidence");
        write(&d, "a.jsx", "export const A = () => <i style={{color:'var(--gone)'}} />;");
        let v = DesignVerifier { rules: vec![Rule::TokenResolution], strict: false };
        let rendered = v.report(&d).render();
        assert!(rendered.contains("token-resolution"));
        assert!(rendered.contains("var(--gone) has no definition"));
        // No prose verbs that would make this a suggestion rather than a fact.
        assert!(!rendered.to_lowercase().contains("you should"));
        std::fs::remove_dir_all(&d).ok();
    }
}
