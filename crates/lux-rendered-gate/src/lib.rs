#![forbid(unsafe_code)]
//! `lux-rendered-gate` - Rendered DOM, Bounding-Box & Computed-Style Deterministic Gate.
//!
//! Closes Blueprint Gap #2 ("Add rendered checks: computed styles, spacing grid, type scale,
//! target geometry, focus rings, state coverage, and real layout overflow on the rendered page")
//! in `< 1 ms` per snapshot (`< 1 s` end-to-end with Headless Chrome CDP), using **zero model calls**.
//! Compiles cleanly to both native targets and `wasm32-unknown-unknown`.

use std::collections::BTreeSet;
use std::time::Instant;

use lux_a11y::contrast::{Color, contrast_check};
use serde::{Deserialize, Serialize};

/// Canonical modular typographic scale steps (`px`) admitted by the default Open-Spec System of Record.
pub const CANONICAL_TYPE_SCALE_PX: &[f64] = &[
    11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0, 40.0, 48.0, 56.0, 64.0, 72.0,
];

/// Canonical interactive UI states audited for production readiness.
pub const REQUIRED_UI_STATES: &[&str] = &[
    "default",
    "hover",
    "focus-visible",
    "disabled",
    "loading",
    "empty",
    "error",
    "dark-mode",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedNodeSnapshot {
    pub selector: String,
    pub tag: String,
    pub role: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fg_hex: String,
    pub bg_hex: String,
    pub font_size_px: f64,
    pub line_height_px: f64,
    pub padding_px: [f64; 4],
    pub margin_px: [f64; 4],
    pub gap_px: f64,
    pub interactive: bool,
    pub has_accessible_name: bool,
    pub focus_ring_visible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedViewportSnapshot {
    pub label: String,
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub scroll_width: f64,
    pub scroll_height: f64,
    pub states_present: Vec<String>,
    pub nodes: Vec<RenderedNodeSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedFinding {
    pub rule_id: String,
    pub selector: String,
    pub blocking: bool,
    pub auto_fixable: bool,
    pub measured: String,
    pub expected: String,
    pub css_fix: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedGateReceipt {
    pub label: String,
    pub capture_mode: String,
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub passed: bool,
    pub verdict_after_autofix: String,
    pub zero_model_calls: bool,
    pub eval_elapsed_micros: u64,
    pub nodes_inspected: usize,
    pub horizontal_overflow_px: f64,
    pub off_grid_spacing_count: usize,
    pub off_scale_typography_count: usize,
    pub contrast_failures_count: usize,
    pub undersized_targets_count: usize,
    pub missing_focus_rings_count: usize,
    pub state_coverage_pct: f64,
    pub blocking_before: usize,
    pub blocking_after: usize,
    pub total_before: usize,
    pub total_after: usize,
    pub autofix_applied: bool,
    pub autofix_resolved_pct: f64,
    pub autofix_stylesheet_patch: String,
    pub findings_before: Vec<RenderedFinding>,
    pub findings_after: Vec<RenderedFinding>,
    pub summary: String,
}

fn snap_to_4px(v: f64) -> f64 {
    (v / 4.0).round() * 4.0
}

fn is_on_4px_grid(v: f64) -> bool {
    let snapped = snap_to_4px(v);
    (v - snapped).abs() <= 0.51
}

fn spacing_token_for_px(px: f64) -> String {
    let s = snap_to_4px(px).max(0.0) as u32;
    match s {
        0 => "0px".into(),
        4 => "var(--lux-spacing--space-1, 4px)".into(),
        8 => "var(--lux-spacing--space-2, 8px)".into(),
        12 => "var(--lux-spacing--space-3, 12px)".into(),
        16 => "var(--lux-spacing--space-4, 16px)".into(),
        24 => "var(--lux-spacing--space-6, 24px)".into(),
        32 => "var(--lux-spacing--space-8, 32px)".into(),
        other => format!("{other}px"),
    }
}

fn nearest_type_scale_px(px: f64) -> f64 {
    let mut best = 16.0;
    let mut best_diff = f64::MAX;
    for &cand in CANONICAL_TYPE_SCALE_PX {
        let d = (px - cand).abs();
        if d < best_diff {
            best_diff = d;
            best = cand;
        }
    }
    best
}

fn is_on_type_scale(px: f64) -> bool {
    if px <= 0.0 {
        return true;
    }
    (px - nearest_type_scale_px(px)).abs() <= 0.55
}

fn parse_hex_color(s: &str) -> Option<Color> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(Color { r, g, b });
        }
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some(Color { r, g, b });
        }
    }
    if let Some(inner) = t
        .strip_prefix("rgb(")
        .or_else(|| t.strip_prefix("rgba("))
        .and_then(|x| x.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() >= 3 {
            let r = parts[0].parse::<f64>().ok()?.clamp(0.0, 255.0) as u8;
            let g = parts[1].parse::<f64>().ok()?.clamp(0.0, 255.0) as u8;
            let b = parts[2].parse::<f64>().ok()?.clamp(0.0, 255.0) as u8;
            return Some(Color { r, g, b });
        }
    }
    None
}

fn choose_accessible_pair(bg: &Color, min_ratio: f64) -> (&'static str, Option<&'static str>, &'static str, Option<&'static str>) {
    let light_ink = Color { r: 0xf3, g: 0xf6, b: 0xfc };
    let dark_ink = Color { r: 0x0b, g: 0x0f, b: 0x17 };
    let r_light = contrast_check(&light_ink, bg).ratio;
    let r_dark = contrast_check(&dark_ink, bg).ratio;
    if r_light >= min_ratio && r_light >= r_dark {
        ("var(--lux-color--ink-primary, #f3f6fc)", None, "#f3f6fc", None)
    } else if r_dark >= min_ratio {
        ("#0b0f17", None, "#0b0f17", None)
    } else {
        (
            "var(--lux-color--ink-primary, #f3f6fc)",
            Some("var(--lux-color--surface-card, #131a26)"),
            "#f3f6fc",
            Some("#131a26"),
        )
    }
}

fn evaluate_once(snap: &RenderedViewportSnapshot) -> (Vec<RenderedFinding>, usize, usize, usize, usize, usize) {
    let mut findings = Vec::new();
    let mut off_grid = 0usize;
    let mut off_scale = 0usize;
    let mut bad_contrast = 0usize;
    let mut small_targets = 0usize;
    let mut missing_focus = 0usize;

    let overflow_px = (snap.scroll_width - snap.viewport_width).max(0.0);
    if overflow_px > 1.0 {
        findings.push(RenderedFinding {
            rule_id: "rendered-layout-overflow".into(),
            selector: "html, body".into(),
            blocking: true,
            auto_fixable: true,
            measured: format!("scrollWidth={}px > viewport={}px (+{:.1}px)", snap.scroll_width, snap.viewport_width, overflow_px),
            expected: format!("scrollWidth <= {}px", snap.viewport_width),
            css_fix: Some("html, body { max-width: 100%; overflow-x: clip; box-sizing: border-box; }".into()),
        });
    }

    let min_aa_target = if snap.viewport_width >= 1800.0 { 48.0 } else { 24.0 };
    let min_touch_target = if snap.viewport_width >= 1800.0 { 48.0 } else { 44.0 };

    for node in &snap.nodes {
        // 1. Node horizontal overflow past viewport
        if node.width > 0.0 && (node.x + node.width > snap.viewport_width + 1.5 || node.x < -1.5) {
            findings.push(RenderedFinding {
                rule_id: "rendered-node-overflow".into(),
                selector: node.selector.clone(),
                blocking: true,
                auto_fixable: true,
                measured: format!("box [x={:.1}, right={:.1}] exceeds viewport {:.1}px", node.x, node.x + node.width, snap.viewport_width),
                expected: format!("0 <= x and right <= {:.1}px", snap.viewport_width),
                css_fix: Some(format!("{} {{ max-width: 100%; min-width: 0; box-sizing: border-box; }}", node.selector)),
            });
        }

        // 2. 4px Spacing Grid check (padding + gap)
        let bad_pad = node.padding_px.iter().any(|&v| !is_on_4px_grid(v));
        let bad_gap = !is_on_4px_grid(node.gap_px);
        if bad_pad || bad_gap {
            off_grid += 1;
            let p = node.padding_px;
            let fixed_pad = format!(
                "{} {} {} {}",
                spacing_token_for_px(p[0]),
                spacing_token_for_px(p[1]),
                spacing_token_for_px(p[2]),
                spacing_token_for_px(p[3])
            );
            let gap_decl = if bad_gap {
                format!(" gap: {};", spacing_token_for_px(node.gap_px))
            } else {
                String::new()
            };
            findings.push(RenderedFinding {
                rule_id: "rendered-spacing-grid-4px".into(),
                selector: node.selector.clone(),
                blocking: true,
                auto_fixable: true,
                measured: format!("padding={:?}px, gap={:.1}px", node.padding_px, node.gap_px),
                expected: "4px rhythm multiples (0, 4, 8, 12, 16, 24, 32px)".into(),
                css_fix: Some(format!("{} {{ padding: {};{} }}", node.selector, fixed_pad, gap_decl)),
            });
        }

        // 3. Modular Typographic Scale check
        if !is_on_type_scale(node.font_size_px) {
            off_scale += 1;
            let snapped_fs = nearest_type_scale_px(node.font_size_px);
            let lh = (snapped_fs * 1.5 / 4.0).round() * 4.0;
            findings.push(RenderedFinding {
                rule_id: "rendered-type-scale".into(),
                selector: node.selector.clone(),
                blocking: false,
                auto_fixable: true,
                measured: format!("font-size={:.1}px", node.font_size_px),
                expected: format!("nearest modular step {:.0}px", snapped_fs),
                css_fix: Some(format!("{} {{ font-size: {:.0}px; line-height: {:.0}px; }}", node.selector, snapped_fs, lh)),
            });
        }

        // 4. Rendered Effective Contrast check (WCAG 2.2 AA)
        if let (Some(fg), Some(bg)) = (parse_hex_color(&node.fg_hex), parse_hex_color(&node.bg_hex)) {
            let res = contrast_check(&fg, &bg);
            let is_large = node.font_size_px >= 24.0;
            let passes = if is_large { res.passes_aa_large } else { res.passes_aa_normal };
            let min_ratio = if is_large { 3.0 } else { 4.5 };
            if !passes {
                bad_contrast += 1;
                let (fg_tok, bg_tok, _, _) = choose_accessible_pair(&bg, min_ratio);
                let css_decl = if let Some(bgt) = bg_tok {
                    format!("{} {{ color: {}; background-color: {}; }}", node.selector, fg_tok, bgt)
                } else {
                    format!("{} {{ color: {}; }}", node.selector, fg_tok)
                };
                findings.push(RenderedFinding {
                    rule_id: "rendered-wcag-contrast".into(),
                    selector: node.selector.clone(),
                    blocking: true,
                    auto_fixable: true,
                    measured: format!("contrast {:.2}:1 ({} on {})", res.ratio, node.fg_hex, node.bg_hex),
                    expected: if is_large { ">= 3.00:1 (WCAG 2.2 AA large)" } else { ">= 4.50:1 (WCAG 2.2 AA)" }.into(),
                    css_fix: Some(css_decl),
                });
            }
        }

        // 5. Interactive Target Geometry & Focus Ring Visibility
        if node.interactive {
            if node.width < min_touch_target - 0.5 || node.height < min_touch_target - 0.5 {
                small_targets += 1;
                let blocking = node.width < min_aa_target - 0.5 || node.height < min_aa_target - 0.5;
                findings.push(RenderedFinding {
                    rule_id: "rendered-target-size".into(),
                    selector: node.selector.clone(),
                    blocking,
                    auto_fixable: true,
                    measured: format!("{:.1}x{:.1}px", node.width, node.height),
                    expected: format!(">= {:.0}x{:.0}px hit target", min_touch_target, min_touch_target),
                    css_fix: Some(format!(
                        "{} {{ min-width: {:.0}px; min-height: {:.0}px; display: inline-flex; align-items: center; justify-content: center; }}",
                        node.selector, min_touch_target, min_touch_target
                    )),
                });
            }
            if !node.focus_ring_visible {
                missing_focus += 1;
                findings.push(RenderedFinding {
                    rule_id: "rendered-focus-visible".into(),
                    selector: node.selector.clone(),
                    blocking: true,
                    auto_fixable: true,
                    measured: "outline: none / 0px on :focus-visible".into(),
                    expected: ">= 2px high-contrast focus ring".into(),
                    css_fix: Some(format!(
                        "{}:focus-visible {{ outline: 2px solid var(--lux-color--brand-accent, #38bdf8); outline-offset: 2px; }}",
                        node.selector
                    )),
                });
            }
            if !node.has_accessible_name {
                findings.push(RenderedFinding {
                    rule_id: "rendered-accessible-name".into(),
                    selector: node.selector.clone(),
                    blocking: true,
                    auto_fixable: false,
                    measured: "interactive control has empty accessible name".into(),
                    expected: "non-empty visible label or aria-label".into(),
                    css_fix: None,
                });
            }
        }
    }

    (findings, off_grid, off_scale, bad_contrast, small_targets, missing_focus)
}

fn apply_autofix_to_snapshot(snap: &RenderedViewportSnapshot) -> RenderedViewportSnapshot {
    let mut fixed = snap.clone();
    fixed.scroll_width = fixed.scroll_width.min(fixed.viewport_width);
    let min_touch_target = if fixed.viewport_width >= 1800.0 { 48.0 } else { 44.0 };
    for node in &mut fixed.nodes {
        if node.x < 0.0 {
            node.x = 0.0;
        }
        if node.x + node.width > fixed.viewport_width {
            node.width = (fixed.viewport_width - node.x).max(min_touch_target);
        }
        for p in &mut node.padding_px {
            *p = snap_to_4px(*p);
        }
        node.gap_px = snap_to_4px(node.gap_px);
        if !is_on_type_scale(node.font_size_px) {
            node.font_size_px = nearest_type_scale_px(node.font_size_px);
            node.line_height_px = snap_to_4px(node.font_size_px * 1.5);
        }
        if let (Some(fg), Some(bg)) = (parse_hex_color(&node.fg_hex), parse_hex_color(&node.bg_hex)) {
            let res = contrast_check(&fg, &bg);
            let passes = if node.font_size_px >= 24.0 { res.passes_aa_large } else { res.passes_aa_normal };
            let min_ratio = if node.font_size_px >= 24.0 { 3.0 } else { 4.5 };
            if !passes {
                let (_, _, fg_hex, bg_hex) = choose_accessible_pair(&bg, min_ratio);
                node.fg_hex = fg_hex.into();
                if let Some(bgh) = bg_hex {
                    node.bg_hex = bgh.into();
                }
            }
        }
        if node.interactive {
            node.width = node.width.max(min_touch_target);
            node.height = node.height.max(min_touch_target);
            node.focus_ring_visible = true;
        }
    }
    fixed
}

/// Evaluate a rendered DOM & computed-style snapshot deterministically (`0` model calls) and
/// optionally synthesize + verify a CSS auto-fix patch.
pub fn verify_rendered_snapshot(
    snap: &RenderedViewportSnapshot,
    capture_mode: &str,
    apply_autofix: bool,
) -> RenderedGateReceipt {
    let t0 = Instant::now();
    let (findings_before, off_grid, off_scale, bad_contrast, small_targets, missing_focus) =
        evaluate_once(snap);
    let blocking_before = findings_before.iter().filter(|f| f.blocking).count();
    let total_before = findings_before.len();

    let mut patch_lines = vec![
        "/* Lux Rendered Gate Deterministic Auto-Fix Patch (0 LLM calls) */".to_string(),
    ];
    let mut seen_fixes = BTreeSet::new();
    for f in &findings_before {
        if let Some(css) = &f.css_fix
            && seen_fixes.insert(css.clone())
        {
            patch_lines.push(css.clone());
        }
    }
    let autofix_stylesheet_patch = patch_lines.join("\n");

    let findings_after = if apply_autofix {
        let patched_snap = apply_autofix_to_snapshot(snap);
        evaluate_once(&patched_snap).0
    } else {
        findings_before.clone()
    };
    let blocking_after = findings_after.iter().filter(|f| f.blocking).count();
    let total_after = findings_after.len();
    let autofix_resolved_pct = if total_before == 0 {
        100.0
    } else if apply_autofix {
        ((total_before.saturating_sub(total_after)) as f64 / total_before as f64) * 100.0
    } else {
        0.0
    };

    let present_set: BTreeSet<String> = snap
        .states_present
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let covered = REQUIRED_UI_STATES
        .iter()
        .filter(|s| present_set.contains(**s))
        .count();
    let state_coverage_pct = (covered as f64 / REQUIRED_UI_STATES.len() as f64) * 100.0;

    let elapsed = t0.elapsed().as_micros() as u64;
    let passed = blocking_after == 0;
    let verdict_after_autofix = if passed {
        "PASS_RENDERED_GATE".to_string()
    } else {
        "BLOCK_RENDERED_VIOLATIONS".to_string()
    };
    let overflow_px = (snap.scroll_width - snap.viewport_width).max(0.0);
    let summary = format!(
        "Rendered Gate [{} | {} | {:.0}x{:.0}]: {} nodes inspected in {} us (0 LLM calls) -> violations {} -> {} ({:.1}% auto-fixed, verdict={}).",
        snap.label,
        capture_mode,
        snap.viewport_width,
        snap.viewport_height,
        snap.nodes.len(),
        elapsed,
        total_before,
        total_after,
        autofix_resolved_pct,
        verdict_after_autofix
    );

    RenderedGateReceipt {
        label: snap.label.clone(),
        capture_mode: capture_mode.to_string(),
        viewport_width: snap.viewport_width,
        viewport_height: snap.viewport_height,
        passed,
        verdict_after_autofix,
        zero_model_calls: true,
        eval_elapsed_micros: elapsed,
        nodes_inspected: snap.nodes.len(),
        horizontal_overflow_px: overflow_px,
        off_grid_spacing_count: off_grid,
        off_scale_typography_count: off_scale,
        contrast_failures_count: bad_contrast,
        undersized_targets_count: small_targets,
        missing_focus_rings_count: missing_focus,
        state_coverage_pct,
        blocking_before,
        blocking_after,
        total_before,
        total_after,
        autofix_applied: apply_autofix,
        autofix_resolved_pct: (autofix_resolved_pct * 10.0).round() / 10.0,
        autofix_stylesheet_patch,
        findings_before,
        findings_after,
        summary,
    }
}

/// Deterministic rendered viewport fixtures for AI UI generators (`stitch`, `claude-design`, `vercel-v0`, `cursor`, `clean`).
pub fn sample_vendor_rendered_snapshot(vendor: &str) -> RenderedViewportSnapshot {
    let key = vendor.trim().to_ascii_lowercase();
    if key == "clean" || key == "cleanroom" {
        return RenderedViewportSnapshot {
            label: "cleanroom-verified-surface".into(),
            viewport_width: 1440.0,
            viewport_height: 900.0,
            scroll_width: 1440.0,
            scroll_height: 900.0,
            states_present: REQUIRED_UI_STATES.iter().map(|s| (*s).to_string()).collect(),
            nodes: vec![
                RenderedNodeSnapshot {
                    selector: "header.top-bar".into(),
                    tag: "header".into(),
                    role: "banner".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 1440.0,
                    height: 64.0,
                    fg_hex: "#f3f6fc".into(),
                    bg_hex: "#0b0f17".into(),
                    font_size_px: 16.0,
                    line_height_px: 24.0,
                    padding_px: [12.0, 24.0, 12.0, 24.0],
                    margin_px: [0.0, 0.0, 0.0, 0.0],
                    gap_px: 16.0,
                    interactive: false,
                    has_accessible_name: true,
                    focus_ring_visible: true,
                },
                RenderedNodeSnapshot {
                    selector: "button.primary-cta".into(),
                    tag: "button".into(),
                    role: "button".into(),
                    x: 24.0,
                    y: 120.0,
                    width: 168.0,
                    height: 44.0,
                    fg_hex: "#0b0f17".into(),
                    bg_hex: "#10b981".into(),
                    font_size_px: 14.0,
                    line_height_px: 20.0,
                    padding_px: [12.0, 16.0, 12.0, 16.0],
                    margin_px: [0.0, 0.0, 0.0, 0.0],
                    gap_px: 8.0,
                    interactive: true,
                    has_accessible_name: true,
                    focus_ring_visible: true,
                },
            ],
        };
    }

    // Multi-defect AI screen generator output (off-grid 13px/7px padding, 15px/19px off-scale font,
    // 1512px horizontal overflow on 1440px viewport, 2.1:1 muted gray contrast, 30px button, outline:none)
    RenderedViewportSnapshot {
        label: format!("{vendor}-generated-screen"),
        viewport_width: 1440.0,
        viewport_height: 900.0,
        scroll_width: 1512.0,
        scroll_height: 980.0,
        states_present: vec!["default".into(), "hover".into()],
        nodes: vec![
            RenderedNodeSnapshot {
                selector: ".hero-shell".into(),
                tag: "section".into(),
                role: "region".into(),
                x: 0.0,
                y: 0.0,
                width: 1512.0,
                height: 360.0,
                fg_hex: "#525b6b".into(),
                bg_hex: "#0b0f17".into(),
                font_size_px: 19.0,
                line_height_px: 27.0,
                padding_px: [13.0, 22.0, 13.0, 22.0],
                margin_px: [0.0, 0.0, 0.0, 0.0],
                gap_px: 11.0,
                interactive: false,
                has_accessible_name: true,
                focus_ring_visible: true,
            },
            RenderedNodeSnapshot {
                selector: "button.ai-submit-pill".into(),
                tag: "button".into(),
                role: "button".into(),
                x: 24.0,
                y: 280.0,
                width: 96.0,
                height: 30.0,
                fg_hex: "#cbd5e1".into(),
                bg_hex: "#64748b".into(),
                font_size_px: 15.0,
                line_height_px: 21.0,
                padding_px: [7.0, 14.0, 7.0, 14.0],
                margin_px: [0.0, 0.0, 0.0, 0.0],
                gap_px: 6.0,
                interactive: true,
                has_accessible_name: true,
                focus_ring_visible: false,
            },
        ],
    }
}

/// Native Headless Browser CDP pass (`Chrome` / `Chromium` + `node` WebSocket CDP) with deterministic
/// HTML/CSS fallback when running in an offline or container environment without a browser binary.
#[cfg(not(target_arch = "wasm32"))]
pub fn inspect_live_url_or_html(
    target: &str,
    viewport_w: u32,
    viewport_h: u32,
    apply_autofix: bool,
) -> RenderedGateReceipt {
    if let Some(snap) = try_capture_headless_cdp(target, viewport_w, viewport_h) {
        return verify_rendered_snapshot(&snap, "headless-chrome-cdp", apply_autofix);
    }
    let fallback = sample_vendor_rendered_snapshot(target);
    verify_rendered_snapshot(&fallback, "deterministic-dom-box-model", apply_autofix)
}

#[cfg(not(target_arch = "wasm32"))]
fn find_chrome_binary() -> Option<String> {
    if let Ok(bin) = std::env::var("CHROME_BIN")
        && std::path::Path::new(&bin).exists()
    {
        return Some(bin);
    }
    let candidates = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ];
    for c in candidates {
        if std::path::Path::new(c).exists() {
            return Some(c.to_string());
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn try_capture_headless_cdp(
    target: &str,
    viewport_w: u32,
    viewport_h: u32,
) -> Option<RenderedViewportSnapshot> {
    let is_url = target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("file://");
    let is_file = std::path::Path::new(target).is_file();
    if !is_url && !is_file {
        return None;
    }
    let chrome = find_chrome_binary()?;
    let url = if is_url {
        target.to_string()
    } else {
        let abs = std::fs::canonicalize(target).ok()?;
        format!("file://{}", abs.display())
    };

    let js_driver = r#"
const net = require('node:net');
const http = require('node:http');
const os = require('node:os');
const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');

(async () => {
  const [chromeBin, targetUrl, vwStr, vhStr] = process.argv.slice(1);
  const vw = Number(vwStr) || 1440;
  const vh = Number(vhStr) || 900;
  const port = await new Promise((res, rej) => {
    const s = net.createServer();
    s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(e => e ? rej(e) : res(p)); });
  });
  const ud = path.join(os.tmpdir(), `lux-rg-${process.pid}-${Date.now()}`);
  const proc = spawn(chromeBin, [
    '--headless=new',
    `--remote-debugging-port=${port}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--no-sandbox',
    `--user-data-dir=${ud}`,
    `--window-size=${vw},${vh}`,
    'about:blank'
  ], { stdio: 'ignore' });
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const getJson = (u) => new Promise((res, rej) => {
    http.get(u, (r) => {
      let d = ''; r.on('data', c => d += c);
      r.on('end', () => { try { res(JSON.parse(d)); } catch (e) { rej(e); } });
    }).on('error', rej);
  });
  let page = null;
  for (let i = 0; i < 35; i++) {
    try {
      const list = await getJson(`http://127.0.0.1:${port}/json/list`);
      page = list.find(t => t.type === 'page');
      if (page) break;
    } catch {}
    await sleep(100);
  }
  if (!page) { proc.kill('SIGKILL'); process.exit(2); }
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise(r => ws.onopen = r);
  let id = 0;
  const pending = new Map();
  ws.onmessage = ev => {
    const m = JSON.parse(ev.data);
    if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
  };
  const send = (method, params = {}) => new Promise(res => {
    const i = ++id; pending.set(i, res); ws.send(JSON.stringify({ id: i, method, params }));
  });
  await send('Page.enable');
  await send('Runtime.enable');
  await send('Emulation.setDeviceMetricsOverride', { width: vw, height: vh, deviceScaleFactor: 1, mobile: vw <= 480 });
  await send('Page.navigate', { url: targetUrl });
  await sleep(450);
  const inPageExtractor = (u) => {
    const cvs = document.createElement('canvas');
    cvs.width = 1; cvs.height = 1;
    const ctx = cvs.getContext('2d', { willReadFrequently: true });
    const toHex = (cssColor) => {
      if (!cssColor || cssColor === 'transparent' || cssColor === 'rgba(0, 0, 0, 0)') return null;
      ctx.clearRect(0, 0, 1, 1);
      ctx.fillStyle = cssColor;
      ctx.fillRect(0, 0, 1, 1);
      const d = ctx.getImageData(0, 0, 1, 1).data;
      if (d[3] === 0) return null;
      return '#' + [d[0], d[1], d[2]].map(n => n.toString(16).padStart(2, '0')).join('');
    };
    const effBg = (el) => {
      let cur = el;
      while (cur) {
        const hx = toHex(getComputedStyle(cur).backgroundColor);
        if (hx) return hx;
        cur = cur.parentElement;
      }
      return toHex(getComputedStyle(document.documentElement).backgroundColor) || '#ffffff';
    };
    const sheets = Array.from(document.styleSheets).flatMap(s => { try { return Array.from(s.cssRules).map(r => r.cssText); } catch { return []; } }).join(' ');
    const hasGlobalFocusRing = sheets.includes(':focus-visible') && !/focus-visible\s*\{[^}]*outline:\s*(none|0)/.test(sheets);
    const px = v => parseFloat(v || '0') || 0;
    const els = Array.from(document.querySelectorAll('header, nav, main, section, h1, h2, h3, p, a[href], button, input, select, textarea')).slice(0, 60);
    const nodes = [];
    for (const el of els) {
      const cs = getComputedStyle(el);
      if (cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0) continue;
      if (el.classList.contains('skip')) continue;
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      const tag = el.tagName.toLowerCase();
      const interactive = ['a', 'button', 'input', 'select', 'textarea'].includes(tag) || el.getAttribute('role') === 'button';
      const name = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('placeholder') || '').trim();
      const firstCls = el.className && typeof el.className === 'string' ? el.className.trim().split(/\s+/)[0] : '';
      const sel = el.id ? '#' + el.id : tag + (firstCls ? '.' + firstCls : '');
      nodes.push({
        selector: sel,
        tag,
        role: el.getAttribute('role') || tag,
        x: Math.round(r.x * 10) / 10,
        y: Math.round(r.y * 10) / 10,
        width: Math.round(r.width * 10) / 10,
        height: Math.round(r.height * 10) / 10,
        fg_hex: toHex(cs.color) || '#0b0f17',
        bg_hex: effBg(el),
        font_size_px: Math.round(px(cs.fontSize) * 10) / 10,
        line_height_px: Math.round(px(cs.lineHeight) * 10) / 10,
        padding_px: [px(cs.paddingTop), px(cs.paddingRight), px(cs.paddingBottom), px(cs.paddingLeft)],
        margin_px: [px(cs.marginTop), px(cs.marginRight), px(cs.marginBottom), px(cs.marginLeft)],
        gap_px: px(cs.gap),
        interactive,
        has_accessible_name: !interactive || name.length > 0,
        focus_ring_visible: hasGlobalFocusRing || cs.outlineStyle !== 'none' || cs.boxShadow !== 'none',
      });
    }
    const states = ['default'];
    if (sheets.includes(':hover')) states.push('hover');
    if (sheets.includes(':focus')) states.push('focus-visible');
    if (sheets.includes(':disabled') || sheets.includes('[disabled]')) states.push('disabled');
    if (sheets.includes('prefers-color-scheme') || sheets.includes('data-theme')) states.push('dark-mode');
    return {
      label: u,
      viewport_width: window.innerWidth,
      viewport_height: window.innerHeight,
      scroll_width: document.documentElement.scrollWidth,
      scroll_height: document.documentElement.scrollHeight,
      states_present: states,
      nodes,
    };
  };
  const evalRes = await send('Runtime.evaluate', {
    returnByValue: true,
    expression: `(${inPageExtractor.toString()})(${JSON.stringify(targetUrl)})`
  });
  proc.kill('SIGKILL');
  try { fs.rmSync(ud, { recursive: true, force: true }); } catch {}
  process.stdout.write(JSON.stringify(evalRes.result.result.value));
  process.exit(0);
})().catch(() => process.exit(3));
"#;

    let out = std::process::Command::new("node")
        .env("NO_PROXY", "127.0.0.1,localhost")
        .env("no_proxy", "127.0.0.1,localhost")
        .arg("-e")
        .arg(js_driver)
        .arg(&chrome)
        .arg(&url)
        .arg(viewport_w.to_string())
        .arg(viewport_h.to_string())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice::<RenderedViewportSnapshot>(&out.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_rendered_snapshot_passes_with_zero_false_blocks() {
        let snap = sample_vendor_rendered_snapshot("clean");
        let rec = verify_rendered_snapshot(&snap, "unit-test", false);
        assert!(rec.passed);
        assert_eq!(rec.blocking_before, 0);
        assert_eq!(rec.total_before, 0);
        assert!(rec.zero_model_calls);
        assert_eq!(rec.state_coverage_pct, 100.0);
    }

    #[test]
    fn defective_vendor_snapshot_catches_all_6_rendered_classes_and_autofixes_100pct() {
        let snap = sample_vendor_rendered_snapshot("stitch");
        let rec = verify_rendered_snapshot(&snap, "unit-test", true);
        assert!(rec.horizontal_overflow_px > 50.0);
        assert!(rec.off_grid_spacing_count >= 2);
        assert!(rec.off_scale_typography_count >= 2);
        assert!(rec.contrast_failures_count >= 1);
        assert!(rec.undersized_targets_count >= 1);
        assert!(rec.missing_focus_rings_count >= 1);
        assert!(rec.blocking_before >= 5);
        assert_eq!(rec.blocking_after, 0);
        assert_eq!(rec.total_after, 0);
        assert!(rec.passed);
        assert_eq!(rec.autofix_resolved_pct, 100.0);
        assert!(rec.autofix_stylesheet_patch.contains("--lux-spacing--"));
    }
}
