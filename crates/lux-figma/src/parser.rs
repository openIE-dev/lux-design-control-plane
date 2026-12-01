//! Parse Figma file format JSON into our typed model.

use crate::node::{
    FigmaConstraints, FigmaEffect, FigmaFill, FigmaNode, FigmaStroke, FillKind, NodeKind,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub type Result<T> = std::result::Result<T, String>;

trait ErrCtx<T> {
    fn context(self, msg: &str) -> Result<T>;
}
impl<T, E: std::fmt::Display> ErrCtx<T> for std::result::Result<T, E> {
    fn context(self, msg: &str) -> Result<T> {
        self.map_err(|e| format!("{msg}: {e}"))
    }
}
macro_rules! anyhow {
    ($($arg:tt)*) => { format!($($arg)*) };
}

/// Top-level Figma document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FigmaDocument {
    pub id: String,
    pub name: String,
    pub version: String,
    pub pages: Vec<FigmaPage>,
    pub components: HashMap<String, ComponentMeta>,
    pub styles: HashMap<String, StyleMeta>,
}

/// A single page (canvas) inside a Figma document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FigmaPage {
    pub id: String,
    pub name: String,
    pub nodes: Vec<FigmaNode>,
}

/// Lightweight component metadata stored at the document level.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ComponentMeta {
    pub key: String,
    pub name: String,
    pub description: String,
}

/// Lightweight style metadata stored at the document level.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StyleMeta {
    pub key: String,
    pub name: String,
    pub style_type: String,
}

/// Parse a JSON string in Figma's file format.
pub fn parse_figma_json(json: &str) -> Result<FigmaDocument> {
    let v: Value = serde_json::from_str(json).context("invalid JSON")?;

    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("doc")
        .to_string();
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("Untitled")
        .to_string();
    let version = v
        .get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("0")
        .to_string();

    let document_node = v
        .get("document")
        .ok_or_else(|| anyhow!("missing 'document' field"))?;
    let pages = parse_pages(document_node)?;

    let mut components = HashMap::new();
    if let Some(map) = v.get("components").and_then(|x| x.as_object()) {
        for (k, val) in map {
            let meta = ComponentMeta {
                key: val
                    .get("key")
                    .and_then(|x| x.as_str())
                    .unwrap_or(k)
                    .to_string(),
                name: val
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                description: val
                    .get("description")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            };
            components.insert(k.clone(), meta);
        }
    }

    let mut styles = HashMap::new();
    if let Some(map) = v.get("styles").and_then(|x| x.as_object()) {
        for (k, val) in map {
            let meta = StyleMeta {
                key: val
                    .get("key")
                    .and_then(|x| x.as_str())
                    .unwrap_or(k)
                    .to_string(),
                name: val
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                style_type: val
                    .get("styleType")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            };
            styles.insert(k.clone(), meta);
        }
    }

    Ok(FigmaDocument {
        id,
        name,
        version,
        pages,
        components,
        styles,
    })
}

fn parse_pages(document_node: &Value) -> Result<Vec<FigmaPage>> {
    let mut pages = Vec::new();
    let children = document_node
        .get("children")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    for page_value in children {
        let id = page_value
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("0:0")
            .to_string();
        let name = page_value
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("Page")
            .to_string();
        let mut nodes = Vec::new();
        if let Some(arr) = page_value.get("children").and_then(|x| x.as_array()) {
            for n in arr {
                nodes.push(parse_node(n)?);
            }
        }
        pages.push(FigmaPage { id, name, nodes });
    }
    Ok(pages)
}

fn parse_node(v: &Value) -> Result<FigmaNode> {
    let id = v
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("0:0")
        .to_string();
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("Node")
        .to_string();
    let kind_str = v.get("type").and_then(|x| x.as_str()).unwrap_or("FRAME");
    let kind = NodeKind::from_wire(kind_str).unwrap_or(NodeKind::Frame);

    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);
    let locked = v.get("locked").and_then(|x| x.as_bool()).unwrap_or(false);

    let (x, y, width, height) = if let Some(bb) = v.get("absoluteBoundingBox") {
        (
            bb.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            bb.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            bb.get("width").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            bb.get("height").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        )
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };

    let rotation = v.get("rotation").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let opacity = v.get("opacity").and_then(Value::as_f64).unwrap_or(1.0) as f32;

    let mut node = FigmaNode {
        id,
        name,
        kind,
        visible,
        locked,
        children: Vec::new(),
        fills: parse_fills(v),
        strokes: parse_strokes(v),
        effects: parse_effects(v),
        constraints: parse_constraints(v),
        x,
        y,
        width,
        height,
        rotation,
        opacity,
        characters: v
            .get("characters")
            .and_then(|x| x.as_str())
            .map(String::from),
    };

    if let Some(arr) = v.get("children").and_then(|x| x.as_array()) {
        for c in arr {
            node.children.push(parse_node(c)?);
        }
    }

    Ok(node)
}

fn parse_fills(v: &Value) -> Vec<FigmaFill> {
    let arr = match v.get("fills").and_then(|x| x.as_array()) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for f in arr {
        let kind_str = f.get("type").and_then(|x| x.as_str()).unwrap_or("SOLID");
        let kind = match kind_str {
            "SOLID" => FillKind::SolidFill,
            s if s.starts_with("GRADIENT") => FillKind::GradientLinear,
            "IMAGE" => FillKind::Image,
            _ => FillKind::SolidFill,
        };
        let color = f.get("color").map(|c| {
            let r = c.get("r").and_then(Value::as_f64).unwrap_or(0.0);
            let g = c.get("g").and_then(Value::as_f64).unwrap_or(0.0);
            let b = c.get("b").and_then(Value::as_f64).unwrap_or(0.0);
            format!(
                "#{:02x}{:02x}{:02x}",
                (r * 255.0).round() as u8,
                (g * 255.0).round() as u8,
                (b * 255.0).round() as u8
            )
        });
        out.push(FigmaFill { kind, color });
    }
    out
}

fn parse_strokes(v: &Value) -> Vec<FigmaStroke> {
    let arr = match v.get("strokes").and_then(|x| x.as_array()) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let weight = v.get("strokeWeight").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    let mut out = Vec::new();
    for s in arr {
        let color = s
            .get("color")
            .map(|c| {
                let r = c.get("r").and_then(Value::as_f64).unwrap_or(0.0);
                let g = c.get("g").and_then(Value::as_f64).unwrap_or(0.0);
                let b = c.get("b").and_then(Value::as_f64).unwrap_or(0.0);
                format!(
                    "#{:02x}{:02x}{:02x}",
                    (r * 255.0).round() as u8,
                    (g * 255.0).round() as u8,
                    (b * 255.0).round() as u8
                )
            })
            .unwrap_or_else(|| "#000000".into());
        out.push(FigmaStroke { color, weight });
    }
    out
}

fn parse_effects(v: &Value) -> Vec<FigmaEffect> {
    let arr = match v.get("effects").and_then(|x| x.as_array()) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for e in arr {
        let t = e.get("type").and_then(|x| x.as_str()).unwrap_or("");
        let radius = e.get("radius").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let offset_x = e
            .get("offset")
            .and_then(|o| o.get("x"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let offset_y = e
            .get("offset")
            .and_then(|o| o.get("y"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let color = "#000000".to_string();
        match t {
            "DROP_SHADOW" => out.push(FigmaEffect::DropShadow {
                offset_x,
                offset_y,
                radius,
                color,
            }),
            "INNER_SHADOW" => out.push(FigmaEffect::InnerShadow {
                offset_x,
                offset_y,
                radius,
                color,
            }),
            "BACKGROUND_BLUR" | "LAYER_BLUR" => out.push(FigmaEffect::BackgroundBlur { radius }),
            _ => {}
        }
    }
    out
}

fn parse_constraints(v: &Value) -> FigmaConstraints {
    if let Some(c) = v.get("constraints") {
        FigmaConstraints {
            horizontal: c
                .get("horizontal")
                .and_then(|x| x.as_str())
                .unwrap_or("LEFT")
                .to_string(),
            vertical: c
                .get("vertical")
                .and_then(|x| x.as_str())
                .unwrap_or("TOP")
                .to_string(),
        }
    } else {
        FigmaConstraints::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_doc() -> &'static str {
        r#"{
            "id": "abc",
            "name": "My File",
            "version": "1234",
            "document": {
                "id": "0:0",
                "name": "Document",
                "type": "DOCUMENT",
                "children": [
                    {
                        "id": "0:1",
                        "name": "Page 1",
                        "type": "CANVAS",
                        "children": [
                            {
                                "id": "1:1",
                                "name": "Frame",
                                "type": "FRAME",
                                "absoluteBoundingBox": { "x": 10, "y": 20, "width": 300, "height": 400 },
                                "fills": [
                                    { "type": "SOLID", "color": { "r": 1.0, "g": 0.0, "b": 0.0 } }
                                ],
                                "children": [
                                    { "id": "1:2", "name": "Box", "type": "RECTANGLE",
                                      "absoluteBoundingBox": { "x": 0, "y": 0, "width": 50, "height": 50 } }
                                ]
                            }
                        ]
                    }
                ]
            }
        }"#
    }

    #[test]
    fn parses_top_level_metadata() {
        let d = parse_figma_json(minimal_doc()).unwrap();
        assert_eq!(d.id, "abc");
        assert_eq!(d.name, "My File");
        assert_eq!(d.version, "1234");
    }

    #[test]
    fn parses_pages_and_nodes() {
        let d = parse_figma_json(minimal_doc()).unwrap();
        assert_eq!(d.pages.len(), 1);
        assert_eq!(d.pages[0].name, "Page 1");
        assert_eq!(d.pages[0].nodes.len(), 1);
        assert_eq!(d.pages[0].nodes[0].kind, NodeKind::Frame);
        assert_eq!(d.pages[0].nodes[0].children.len(), 1);
        assert_eq!(d.pages[0].nodes[0].children[0].kind, NodeKind::Rectangle);
    }

    #[test]
    fn parses_bounding_box() {
        let d = parse_figma_json(minimal_doc()).unwrap();
        let frame = &d.pages[0].nodes[0];
        assert!((frame.x - 10.0).abs() < f32::EPSILON);
        assert!((frame.width - 300.0).abs() < f32::EPSILON);
    }

    #[test]
    fn parses_solid_fill_color() {
        let d = parse_figma_json(minimal_doc()).unwrap();
        let frame = &d.pages[0].nodes[0];
        assert_eq!(frame.fills.len(), 1);
        assert_eq!(frame.fills[0].color.as_deref(), Some("#ff0000"));
    }

    #[test]
    fn invalid_json_errors() {
        assert!(parse_figma_json("not json").is_err());
    }

    #[test]
    fn missing_document_field_errors() {
        let r = parse_figma_json(r#"{"id":"1","name":"x"}"#);
        assert!(r.is_err());
    }

    #[test]
    fn empty_document_yields_no_pages() {
        let json = r#"{"id":"x","name":"y","version":"1","document":{"children":[]}}"#;
        let d = parse_figma_json(json).unwrap();
        assert!(d.pages.is_empty());
    }

    #[test]
    fn components_and_styles_parsed() {
        let json = r#"{
            "id":"x","name":"y","version":"1",
            "document":{"children":[]},
            "components":{"a:1":{"key":"k","name":"Btn","description":"prim"}},
            "styles":{"s:1":{"key":"sk","name":"BodyText","styleType":"TEXT"}}
        }"#;
        let d = parse_figma_json(json).unwrap();
        assert_eq!(d.components.get("a:1").unwrap().name, "Btn");
        assert_eq!(d.styles.get("s:1").unwrap().style_type, "TEXT");
    }
}
