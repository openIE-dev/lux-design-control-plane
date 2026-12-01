//! Export a [`FigmaDocument`] back to JSON.
//!
//! The exporter emits a structure compatible with what the parser accepts,
//! so a parse → export → parse cycle is lossless for the supported subset.

use crate::node::{FigmaEffect, FigmaFill, FigmaNode, FillKind};
use crate::parser::FigmaDocument;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Knobs for [`export_figma_json`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOptions {
    pub pretty: bool,
    pub include_components: bool,
    pub include_styles: bool,
    pub embed_images: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            pretty: true,
            include_components: true,
            include_styles: true,
            embed_images: false,
        }
    }
}

/// Serialise a Figma document to JSON.
pub fn export_figma_json(doc: &FigmaDocument, options: &ExportOptions) -> String {
    let pages: Vec<Value> = doc.pages.iter().map(page_to_value).collect();

    let mut top = json!({
        "id": doc.id,
        "name": doc.name,
        "version": doc.version,
        "document": {
            "id": "0:0",
            "name": "Document",
            "type": "DOCUMENT",
            "children": pages,
        }
    });

    if options.include_components {
        let mut map = serde_json::Map::new();
        for (k, c) in &doc.components {
            map.insert(
                k.clone(),
                json!({
                    "key": c.key,
                    "name": c.name,
                    "description": c.description,
                }),
            );
        }
        top.as_object_mut()
            .unwrap()
            .insert("components".into(), Value::Object(map));
    }

    if options.include_styles {
        let mut map = serde_json::Map::new();
        for (k, s) in &doc.styles {
            map.insert(
                k.clone(),
                json!({
                    "key": s.key,
                    "name": s.name,
                    "styleType": s.style_type,
                }),
            );
        }
        top.as_object_mut()
            .unwrap()
            .insert("styles".into(), Value::Object(map));
    }

    if options.embed_images {
        top.as_object_mut()
            .unwrap()
            .insert("images".into(), json!({}));
    }

    if options.pretty {
        serde_json::to_string_pretty(&top).unwrap_or_default()
    } else {
        serde_json::to_string(&top).unwrap_or_default()
    }
}

fn page_to_value(p: &crate::parser::FigmaPage) -> Value {
    json!({
        "id": p.id,
        "name": p.name,
        "type": "CANVAS",
        "children": p.nodes.iter().map(node_to_value).collect::<Vec<_>>(),
    })
}

fn node_to_value(n: &FigmaNode) -> Value {
    let mut v = json!({
        "id": n.id,
        "name": n.name,
        "type": n.kind.as_wire(),
        "visible": n.visible,
        "locked": n.locked,
        "absoluteBoundingBox": {
            "x": n.x,
            "y": n.y,
            "width": n.width,
            "height": n.height,
        },
        "rotation": n.rotation,
        "opacity": n.opacity,
        "constraints": {
            "horizontal": n.constraints.horizontal,
            "vertical": n.constraints.vertical,
        },
        "fills": n.fills.iter().map(fill_to_value).collect::<Vec<_>>(),
        "strokes": n.strokes.iter().map(|s| json!({
            "type": "SOLID",
            "color": hex_to_color(&s.color),
            "weight": s.weight,
        })).collect::<Vec<_>>(),
        "effects": n.effects.iter().map(effect_to_value).collect::<Vec<_>>(),
        "children": n.children.iter().map(node_to_value).collect::<Vec<_>>(),
    });
    if let Some(text) = &n.characters {
        v.as_object_mut()
            .unwrap()
            .insert("characters".into(), Value::String(text.clone()));
    }
    v
}

fn fill_to_value(f: &FigmaFill) -> Value {
    let kind = match f.kind {
        FillKind::SolidFill => "SOLID",
        FillKind::GradientLinear => "GRADIENT_LINEAR",
        FillKind::Image => "IMAGE",
    };
    let color = f
        .color
        .as_deref()
        .map(hex_to_color)
        .unwrap_or_else(|| json!({"r": 0.0, "g": 0.0, "b": 0.0}));
    json!({ "type": kind, "color": color })
}

fn effect_to_value(e: &FigmaEffect) -> Value {
    match e {
        FigmaEffect::DropShadow {
            offset_x,
            offset_y,
            radius,
            ..
        } => json!({
            "type": "DROP_SHADOW",
            "radius": radius,
            "offset": {"x": offset_x, "y": offset_y},
        }),
        FigmaEffect::InnerShadow {
            offset_x,
            offset_y,
            radius,
            ..
        } => json!({
            "type": "INNER_SHADOW",
            "radius": radius,
            "offset": {"x": offset_x, "y": offset_y},
        }),
        FigmaEffect::BackgroundBlur { radius } => json!({
            "type": "BACKGROUND_BLUR",
            "radius": radius,
        }),
    }
}

fn hex_to_color(hex: &str) -> Value {
    let s = hex.trim_start_matches('#');
    // `len() != 6` allows 6 *bytes* of non-ASCII (e.g. "éééééé") which would
    // then panic on `&s[0..2]` mid-char. Reject anything non-ASCII too.
    if s.len() != 6 || !s.is_ascii() {
        return json!({ "r": 0.0, "g": 0.0, "b": 0.0 });
    }
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(0) as f64 / 255.0;
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(0) as f64 / 255.0;
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(0) as f64 / 255.0;
    json!({ "r": r, "g": g, "b": b })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{FigmaFill, NodeKind};
    use crate::parser::{ComponentMeta, FigmaPage, StyleMeta, parse_figma_json};
    use std::collections::HashMap;

    fn small_doc() -> FigmaDocument {
        let mut frame = FigmaNode::new("1:1", "Frame", NodeKind::Frame);
        frame.width = 200.0;
        frame.height = 100.0;
        frame.fills.push(FigmaFill::solid("#102030"));
        FigmaDocument {
            id: "doc".into(),
            name: "Test".into(),
            version: "1".into(),
            pages: vec![FigmaPage {
                id: "0:1".into(),
                name: "Page 1".into(),
                nodes: vec![frame],
            }],
            components: HashMap::new(),
            styles: HashMap::new(),
        }
    }

    #[test]
    fn pretty_export_has_newlines() {
        let opts = ExportOptions::default();
        let s = export_figma_json(&small_doc(), &opts);
        assert!(s.contains('\n'));
    }

    #[test]
    fn compact_export_no_newlines() {
        let opts = ExportOptions {
            pretty: false,
            ..ExportOptions::default()
        };
        let s = export_figma_json(&small_doc(), &opts);
        assert!(!s.contains('\n'));
    }

    #[test]
    fn round_trip_via_parser() {
        let s = export_figma_json(&small_doc(), &ExportOptions::default());
        let parsed = parse_figma_json(&s).unwrap();
        assert_eq!(parsed.pages.len(), 1);
        assert_eq!(parsed.pages[0].nodes[0].kind, NodeKind::Frame);
        assert_eq!(
            parsed.pages[0].nodes[0].fills[0].color.as_deref(),
            Some("#102030")
        );
    }

    #[test]
    fn omitting_components_drops_field() {
        let mut doc = small_doc();
        doc.components.insert(
            "c".into(),
            ComponentMeta {
                key: "k".into(),
                name: "n".into(),
                description: "".into(),
            },
        );
        let opts = ExportOptions {
            include_components: false,
            ..ExportOptions::default()
        };
        let s = export_figma_json(&doc, &opts);
        assert!(!s.contains("\"components\""));
    }

    #[test]
    fn including_styles_writes_field() {
        let mut doc = small_doc();
        doc.styles.insert(
            "s".into(),
            StyleMeta {
                key: "k".into(),
                name: "n".into(),
                style_type: "FILL".into(),
            },
        );
        let s = export_figma_json(&doc, &ExportOptions::default());
        assert!(s.contains("\"styles\""));
        assert!(s.contains("\"FILL\""));
    }

    #[test]
    fn embed_images_inserts_block() {
        let opts = ExportOptions {
            embed_images: true,
            ..ExportOptions::default()
        };
        let s = export_figma_json(&small_doc(), &opts);
        assert!(s.contains("\"images\""));
    }

    #[test]
    fn hex_to_color_roundtrips() {
        let v = hex_to_color("#ff8000");
        assert!((v["r"].as_f64().unwrap() - 1.0).abs() < 1e-6);
        assert!((v["b"].as_f64().unwrap() - 0.0).abs() < 1e-6);
    }

    #[test]
    fn invalid_hex_yields_zero_color() {
        let v = hex_to_color("xyz");
        assert_eq!(v["r"].as_f64().unwrap(), 0.0);
    }
}
