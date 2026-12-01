//! Color contrast checking — WCAG 2.1 contrast ratio calculations.
//!
//! Computes luminance-based contrast ratios and checks compliance against
//! WCAG AA and AAA thresholds for normal and large text.

use serde::{Deserialize, Serialize};

/// An RGB color.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse a hex color string (e.g. "#ff0000" or "ff0000").
    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.trim_start_matches('#');
        // `len() != 6` byte-counts; reject non-ASCII so byte slicing below
        // never lands inside a UTF-8 boundary.
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Color { r, g, b })
    }

    /// Compute relative luminance per WCAG 2.1.
    pub fn relative_luminance(&self) -> f64 {
        let r = srgb_to_linear(self.r as f64 / 255.0);
        let g = srgb_to_linear(self.g as f64 / 255.0);
        let b = srgb_to_linear(self.b as f64 / 255.0);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// Return hex string representation.
    pub fn to_hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Result of a contrast check between two colors.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContrastResult {
    pub ratio: f64,
    pub passes_aa_normal: bool,
    pub passes_aa_large: bool,
    pub passes_aaa_normal: bool,
    pub passes_aaa_large: bool,
}

/// A contrast issue found in the document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContrastIssue {
    pub element: String,
    pub foreground: String,
    pub background: String,
    pub ratio: f64,
    pub required_ratio: f64,
}

/// Check contrast ratio between foreground and background colors.
pub fn contrast_check(foreground: &Color, background: &Color) -> ContrastResult {
    let l1 = foreground.relative_luminance();
    let l2 = background.relative_luminance();
    let lighter = l1.max(l2);
    let darker = l1.min(l2);
    let ratio = (lighter + 0.05) / (darker + 0.05);

    ContrastResult {
        ratio,
        passes_aa_normal: ratio >= 4.5,
        passes_aa_large: ratio >= 3.0,
        passes_aaa_normal: ratio >= 7.0,
        passes_aaa_large: ratio >= 4.5,
    }
}

/// Suggest an accessible foreground color that meets the target contrast ratio
/// against the given background, by darkening or lightening.
pub fn suggest_accessible_color(target_ratio: f64, background: &Color) -> Color {
    let bg_lum = background.relative_luminance();

    // Try darkening from black upward
    for i in 0..=255u8 {
        let candidate = Color::new(i, i, i);
        let cand_lum = candidate.relative_luminance();
        let lighter = cand_lum.max(bg_lum);
        let darker = cand_lum.min(bg_lum);
        let ratio = (lighter + 0.05) / (darker + 0.05);
        if ratio >= target_ratio {
            return candidate;
        }
    }
    Color::new(0, 0, 0) // fallback to black
}

/// Check all text contrast in HTML (simplified — looks for inline style color/background).
pub fn check_all_text_contrast(html: &str) -> Vec<ContrastIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    // Simple heuristic: find elements with style="color:...;background-color:..."
    let mut pos = 0;
    while let Some(start) = lower[pos..].find("style=\"") {
        let abs = pos + start + 7;
        if let Some(end) = lower[abs..].find('"') {
            let style = &lower[abs..abs + end];
            let fg = extract_color(style, "color:");
            let bg = extract_color(style, "background-color:");
            if let (Some(fg_color), Some(bg_color)) = (fg, bg) {
                let result = contrast_check(&fg_color, &bg_color);
                if !result.passes_aa_normal {
                    issues.push(ContrastIssue {
                        element: format!("inline style at offset {}", abs),
                        foreground: fg_color.to_hex(),
                        background: bg_color.to_hex(),
                        ratio: result.ratio,
                        required_ratio: 4.5,
                    });
                }
            }
        }
        pos = abs + 1;
    }

    issues
}

fn extract_color(style: &str, prefix: &str) -> Option<Color> {
    if let Some(idx) = style.find(prefix) {
        let after = &style[idx + prefix.len()..];
        let color_str: String = after
            .chars()
            .take_while(|c| *c != ';' && *c != '"' && *c != ' ')
            .collect();
        Color::from_hex(color_str.trim())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_passes_all() {
        let result = contrast_check(&Color::new(0, 0, 0), &Color::new(255, 255, 255));
        assert!(result.ratio >= 21.0);
        assert!(result.passes_aa_normal);
        assert!(result.passes_aaa_normal);
    }

    #[test]
    fn white_on_white_fails_all() {
        let result = contrast_check(&Color::new(255, 255, 255), &Color::new(255, 255, 255));
        assert!((result.ratio - 1.0).abs() < 0.01);
        assert!(!result.passes_aa_normal);
        assert!(!result.passes_aa_large);
    }

    #[test]
    fn gray_on_white_aa_large_only() {
        // #767676 on white is ~4.54:1 — passes AA normal, AA large
        let result = contrast_check(&Color::new(0x76, 0x76, 0x76), &Color::new(255, 255, 255));
        assert!(result.ratio >= 4.5);
        assert!(result.passes_aa_normal);
        assert!(result.passes_aa_large);
    }

    #[test]
    fn color_from_hex() {
        let c = Color::from_hex("#ff0000").unwrap();
        assert_eq!(c.r, 255);
        assert_eq!(c.g, 0);
        assert_eq!(c.b, 0);
    }

    #[test]
    fn color_from_hex_no_hash() {
        let c = Color::from_hex("00ff00").unwrap();
        assert_eq!(c.g, 255);
    }

    #[test]
    fn color_from_hex_invalid() {
        assert!(Color::from_hex("xyz").is_none());
    }

    #[test]
    fn suggest_accessible_color_meets_ratio() {
        let bg = Color::new(255, 255, 255);
        let suggested = suggest_accessible_color(4.5, &bg);
        let result = contrast_check(&suggested, &bg);
        assert!(result.ratio >= 4.5);
    }

    #[test]
    fn check_all_text_contrast_finds_issue() {
        let html = r#"<p style="color:#ffffff;background-color:#eeeeee">Low contrast</p>"#;
        let issues = check_all_text_contrast(html);
        assert!(!issues.is_empty());
    }

    // Regression: from_hex used to panic on multi-byte UTF-8 of the right
    // byte length (e.g. "éééééé" is 12 bytes — *not* 6 — but earlier code
    // counted bytes and could land mid-char on near-misses).
    #[test]
    fn from_hex_rejects_non_ascii_without_panic() {
        assert!(Color::from_hex("éééééé").is_none());
        assert!(Color::from_hex("#éééééé").is_none());
        assert!(Color::from_hex("🎨🎨🎨").is_none());
        assert!(Color::from_hex("").is_none());
    }
}
