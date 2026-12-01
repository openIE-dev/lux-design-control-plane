//! Build a coherent design system from extracted tokens.

use crate::token_extractor::ExtractedTokens;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DesignSystem {
    pub palette: HashMap<String, String>,
    pub typography_scale: Vec<f32>,
    pub spacing_scale: Vec<f32>,
    pub radius_scale: Vec<f32>,
    pub shadow_levels: Vec<String>,
    pub primary_font: String,
    pub secondary_font: String,
}

const PALETTE_NAMES: &[&str] = &[
    "primary",
    "secondary",
    "accent",
    "neutral",
    "background",
    "surface",
    "muted",
    "highlight",
    "destructive",
    "success",
    "warning",
    "info",
];

/// Cluster colors by usage frequency and assign role names.
pub fn build_system(tokens: &ExtractedTokens) -> DesignSystem {
    let mut palette = HashMap::new();
    for (idx, color) in tokens.colors.iter().take(PALETTE_NAMES.len()).enumerate() {
        palette.insert(PALETTE_NAMES[idx].to_string(), color.value.clone());
    }

    let mut spacing: Vec<f32> = tokens.spacing.iter().map(|s| s.value_px).collect();
    spacing.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    spacing.dedup_by(|a, b| (*a - *b).abs() < f32::EPSILON);

    let mut radii: Vec<f32> = tokens.radii.iter().map(|r| r.value_px).collect();
    radii.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    radii.dedup_by(|a, b| (*a - *b).abs() < f32::EPSILON);

    let mut typography_scale: Vec<f32> = tokens.typography.iter().map(|t| t.size_px).collect();
    if typography_scale.is_empty() {
        typography_scale = vec![12.0, 14.0, 16.0, 20.0, 24.0, 32.0, 48.0];
    }

    let shadow_levels: Vec<String> = tokens
        .shadows
        .iter()
        .enumerate()
        .map(|(i, s)| {
            format!(
                "{}px {}px {}px {}px {}",
                s.offset_x,
                s.offset_y,
                s.blur,
                s.spread,
                if s.color.is_empty() {
                    "rgba(0,0,0,0.1)"
                } else {
                    s.color.as_str()
                }
            )
            .replace("\n", " ")
                + &format!(" /* level-{i} */")
        })
        .collect();

    let primary_font = tokens
        .typography
        .first()
        .map(|t| t.font_family.clone())
        .unwrap_or_else(|| "system-ui".to_string());
    let secondary_font = tokens
        .typography
        .get(1)
        .map(|t| t.font_family.clone())
        .unwrap_or_else(|| primary_font.clone());

    DesignSystem {
        palette,
        typography_scale,
        spacing_scale: spacing,
        radius_scale: radii,
        shadow_levels,
        primary_font,
        secondary_font,
    }
}

/// Merge two design systems, preferring `a` for conflicts but unioning all data.
pub fn merge_systems(a: &DesignSystem, b: &DesignSystem) -> DesignSystem {
    let mut palette = b.palette.clone();
    for (k, v) in &a.palette {
        palette.insert(k.clone(), v.clone());
    }

    let mut spacing = a.spacing_scale.clone();
    for v in &b.spacing_scale {
        if !spacing.iter().any(|x| (x - v).abs() < f32::EPSILON) {
            spacing.push(*v);
        }
    }
    spacing.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));

    let mut radius = a.radius_scale.clone();
    for v in &b.radius_scale {
        if !radius.iter().any(|x| (x - v).abs() < f32::EPSILON) {
            radius.push(*v);
        }
    }
    radius.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));

    let mut typography = a.typography_scale.clone();
    for v in &b.typography_scale {
        if !typography.iter().any(|x| (x - v).abs() < f32::EPSILON) {
            typography.push(*v);
        }
    }
    typography.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));

    let mut shadow_levels = a.shadow_levels.clone();
    for s in &b.shadow_levels {
        if !shadow_levels.contains(s) {
            shadow_levels.push(s.clone());
        }
    }

    DesignSystem {
        palette,
        typography_scale: typography,
        spacing_scale: spacing,
        radius_scale: radius,
        shadow_levels,
        primary_font: if a.primary_font.is_empty() {
            b.primary_font.clone()
        } else {
            a.primary_font.clone()
        },
        secondary_font: if a.secondary_font.is_empty() {
            b.secondary_font.clone()
        } else {
            a.secondary_font.clone()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token_extractor::{ColorToken, SpacingToken, TypographyToken};

    fn tokens_with_colors() -> ExtractedTokens {
        ExtractedTokens {
            colors: vec![
                ColorToken {
                    name: "a".into(),
                    value: "#111".into(),
                    usage_count: 50,
                    contexts: vec![],
                },
                ColorToken {
                    name: "b".into(),
                    value: "#fff".into(),
                    usage_count: 40,
                    contexts: vec![],
                },
                ColorToken {
                    name: "c".into(),
                    value: "#f00".into(),
                    usage_count: 5,
                    contexts: vec![],
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn primary_assigned_to_most_used_color() {
        let ds = build_system(&tokens_with_colors());
        assert_eq!(ds.palette.get("primary"), Some(&"#111".to_string()));
        assert_eq!(ds.palette.get("secondary"), Some(&"#fff".to_string()));
    }

    #[test]
    fn typography_default_when_empty() {
        let ds = build_system(&ExtractedTokens::default());
        assert!(!ds.typography_scale.is_empty());
    }

    #[test]
    fn primary_font_uses_first_typography_token() {
        let mut t = ExtractedTokens::default();
        t.typography.push(TypographyToken {
            font_family: "Inter".into(),
            weight: 400,
            size_px: 16.0,
            line_height: 1.5,
            usage_count: 9,
        });
        let ds = build_system(&t);
        assert_eq!(ds.primary_font, "Inter");
    }

    #[test]
    fn spacing_scale_sorted_ascending() {
        let mut t = ExtractedTokens::default();
        for v in [8.0, 4.0, 16.0, 2.0] {
            t.spacing.push(SpacingToken {
                value_px: v,
                usage_count: 1,
                contexts: vec![],
            });
        }
        let ds = build_system(&t);
        assert_eq!(ds.spacing_scale, vec![2.0, 4.0, 8.0, 16.0]);
    }

    #[test]
    fn merge_unions_palettes() {
        let mut a = DesignSystem::default();
        a.palette.insert("primary".into(), "#111".into());
        let mut b = DesignSystem::default();
        b.palette.insert("primary".into(), "#222".into());
        b.palette.insert("accent".into(), "#0f0".into());
        let merged = merge_systems(&a, &b);
        assert_eq!(merged.palette.get("primary"), Some(&"#111".to_string()));
        assert_eq!(merged.palette.get("accent"), Some(&"#0f0".to_string()));
    }

    #[test]
    fn merge_dedups_spacing() {
        let a = DesignSystem {
            spacing_scale: vec![4.0, 8.0],
            ..Default::default()
        };
        let b = DesignSystem {
            spacing_scale: vec![8.0, 12.0],
            ..Default::default()
        };
        let merged = merge_systems(&a, &b);
        assert_eq!(merged.spacing_scale, vec![4.0, 8.0, 12.0]);
    }

    #[test]
    fn fallback_secondary_when_only_one_font() {
        let mut t = ExtractedTokens::default();
        t.typography.push(TypographyToken {
            font_family: "Inter".into(),
            weight: 400,
            size_px: 16.0,
            line_height: 1.5,
            usage_count: 1,
        });
        let ds = build_system(&t);
        assert_eq!(ds.primary_font, "Inter");
        assert_eq!(ds.secondary_font, "Inter");
    }

    #[test]
    fn empty_tokens_produces_default_system() {
        let ds = build_system(&ExtractedTokens::default());
        assert!(ds.palette.is_empty());
        assert!(ds.spacing_scale.is_empty());
    }
}
