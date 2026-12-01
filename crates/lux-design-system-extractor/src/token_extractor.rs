//! Extract and aggregate design tokens from scan results.

use crate::scanner::{
    ScanResult, extract_color_strings, extract_font_families, extract_spacing_values,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorToken {
    pub name: String,
    pub value: String,
    pub usage_count: u32,
    pub contexts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypographyToken {
    pub font_family: String,
    pub weight: u32,
    pub size_px: f32,
    pub line_height: f32,
    pub usage_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpacingToken {
    pub value_px: f32,
    pub usage_count: u32,
    pub contexts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadiusToken {
    pub value_px: f32,
    pub usage_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShadowToken {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: String,
    pub usage_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExtractedTokens {
    pub colors: Vec<ColorToken>,
    pub typography: Vec<TypographyToken>,
    pub spacing: Vec<SpacingToken>,
    pub radii: Vec<RadiusToken>,
    pub shadows: Vec<ShadowToken>,
}

impl ExtractedTokens {
    pub fn total(&self) -> usize {
        self.colors.len()
            + self.typography.len()
            + self.spacing.len()
            + self.radii.len()
            + self.shadows.len()
    }
}

/// Aggregate tokens across many scanned files. Deduplicates by value, increments usage count, and
/// preserves a list of file contexts where each token appeared.
pub fn extract_from_files(scan_results: &[ScanResult]) -> ExtractedTokens {
    let mut color_map: HashMap<String, ColorToken> = HashMap::new();
    let mut font_map: HashMap<String, TypographyToken> = HashMap::new();
    let mut space_map: HashMap<u32, SpacingToken> = HashMap::new();
    let mut radius_map: HashMap<u32, RadiusToken> = HashMap::new();
    let mut shadow_map: HashMap<String, ShadowToken> = HashMap::new();

    for result in scan_results {
        let content = &result.content;
        for c in extract_color_strings(content) {
            let entry = color_map.entry(c.clone()).or_insert(ColorToken {
                name: derive_name_from_color(&c),
                value: c.clone(),
                usage_count: 0,
                contexts: Vec::new(),
            });
            entry.usage_count += 1;
            if !entry.contexts.contains(&result.file_path) {
                entry.contexts.push(result.file_path.clone());
            }
        }
        for f in extract_font_families(content) {
            let key = f.trim().to_string();
            let entry = font_map.entry(key.clone()).or_insert(TypographyToken {
                font_family: key.clone(),
                weight: 400,
                size_px: 16.0,
                line_height: 1.5,
                usage_count: 0,
            });
            entry.usage_count += 1;
        }
        for s in extract_spacing_values(content) {
            let key = (s * 100.0) as u32;
            let entry = space_map.entry(key).or_insert(SpacingToken {
                value_px: s,
                usage_count: 0,
                contexts: Vec::new(),
            });
            entry.usage_count += 1;
            if !entry.contexts.contains(&result.file_path) {
                entry.contexts.push(result.file_path.clone());
            }
            // values <=24px frequently appear as radii too; gather for radii deduce
            if s <= 32.0 && content.contains("border-radius") {
                let r = radius_map.entry(key).or_insert(RadiusToken {
                    value_px: s,
                    usage_count: 0,
                });
                r.usage_count += 1;
            }
        }
        for shadow in extract_shadow_definitions(content) {
            let key = format!(
                "{}_{}_{}_{}_{}",
                shadow.offset_x, shadow.offset_y, shadow.blur, shadow.spread, shadow.color
            );
            let entry = shadow_map.entry(key).or_insert(shadow.clone());
            entry.usage_count += 1;
        }
    }

    let mut colors: Vec<_> = color_map.into_values().collect();
    colors.sort_by_key(|c| std::cmp::Reverse(c.usage_count));
    let mut typography: Vec<_> = font_map.into_values().collect();
    typography.sort_by_key(|t| std::cmp::Reverse(t.usage_count));
    let mut spacing: Vec<_> = space_map.into_values().collect();
    spacing.sort_by(|a, b| {
        a.value_px
            .partial_cmp(&b.value_px)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut radii: Vec<_> = radius_map.into_values().collect();
    radii.sort_by(|a, b| {
        a.value_px
            .partial_cmp(&b.value_px)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut shadows: Vec<_> = shadow_map.into_values().collect();
    shadows.sort_by_key(|s| std::cmp::Reverse(s.usage_count));

    ExtractedTokens {
        colors,
        typography,
        spacing,
        radii,
        shadows,
    }
}

fn derive_name_from_color(value: &str) -> String {
    if let Some(rest) = value.strip_prefix('#') {
        format!("color-{}", rest.to_lowercase())
    } else {
        value.replace([' ', '(', ')', ','], "_").to_lowercase()
    }
}

/// Crude `box-shadow: x y blur spread color` extractor.
pub fn extract_shadow_definitions(content: &str) -> Vec<ShadowToken> {
    let mut out = Vec::new();
    for line in content.lines() {
        let lower = line.to_lowercase();
        let Some(idx) = lower.find("box-shadow") else {
            continue;
        };
        let Some(colon) = line[idx..].find(':') else {
            continue;
        };
        let value = line[idx + colon + 1..].trim().trim_end_matches(';').trim();
        let mut nums = Vec::new();
        let mut color = String::new();
        for tok in value.split_whitespace() {
            if tok.starts_with('#') || tok.starts_with("rgb") || tok.starts_with("hsl") {
                color = tok.trim_end_matches(',').to_string();
            } else if let Ok(n) = tok.trim_end_matches("px").parse::<f32>() {
                nums.push(n);
            }
        }
        if nums.len() >= 2 {
            let offset_x = nums[0];
            let offset_y = nums[1];
            let blur = nums.get(2).copied().unwrap_or(0.0);
            let spread = nums.get(3).copied().unwrap_or(0.0);
            out.push(ShadowToken {
                offset_x,
                offset_y,
                blur,
                spread,
                color,
                usage_count: 1,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::{CodebaseScanner, FileType};

    fn mk(path: &str, content: &str) -> ScanResult {
        let s = CodebaseScanner::new(vec![]);
        s.scan_blob(path, content)
    }

    #[test]
    fn aggregates_colors_by_value() {
        let r1 = mk("a.css", ".a{color:#fff;} .b{color:#fff;}");
        let r2 = mk("b.css", ".c{color:#fff;}");
        let t = extract_from_files(&[r1, r2]);
        let white = t.colors.iter().find(|c| c.value == "#fff").unwrap();
        assert_eq!(white.usage_count, 3);
        assert_eq!(white.contexts.len(), 2);
    }

    #[test]
    fn extracts_typography_tokens() {
        let r = mk("a.css", "h1{font-family:'Inter';} p{font-family:'Inter';}");
        let t = extract_from_files(&[r]);
        assert!(!t.typography.is_empty());
    }

    #[test]
    fn aggregates_spacing_values() {
        let r = mk("a.css", "p{padding:16px;} .x{margin:16px;} .y{margin:8px;}");
        let t = extract_from_files(&[r]);
        let v16 = t.spacing.iter().find(|s| s.value_px == 16.0).unwrap();
        assert_eq!(v16.usage_count, 2);
    }

    #[test]
    fn extracted_tokens_total_counts() {
        let mut t = ExtractedTokens::default();
        t.colors.push(ColorToken {
            name: "a".into(),
            value: "#fff".into(),
            usage_count: 1,
            contexts: vec![],
        });
        t.spacing.push(SpacingToken {
            value_px: 8.0,
            usage_count: 1,
            contexts: vec![],
        });
        assert_eq!(t.total(), 2);
    }

    #[test]
    fn shadow_extraction() {
        let r = mk("a.css", ".x{box-shadow: 0px 2px 4px 0px #00000022;}");
        let t = extract_from_files(&[r]);
        assert!(!t.shadows.is_empty());
        let s = &t.shadows[0];
        assert_eq!(s.offset_y, 2.0);
        assert_eq!(s.blur, 4.0);
    }

    #[test]
    fn radii_inferred_from_border_radius() {
        let r = mk("a.css", ".x{border-radius:8px;}");
        let t = extract_from_files(&[r]);
        assert!(!t.radii.is_empty());
    }

    #[test]
    fn derive_name_from_hex() {
        assert_eq!(derive_name_from_color("#ABCDEF"), "color-abcdef");
    }

    #[test]
    fn scan_result_carries_file_type() {
        let r = mk("foo.tsx", "");
        assert_eq!(r.file_type, FileType::Tsx);
    }
}
