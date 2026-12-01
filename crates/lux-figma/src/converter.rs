//! Convert between the Figma document model and the Lux scene-graph
//! JSON representation.

use crate::node::{FigmaFill, FigmaNode, FillKind, NodeKind};
use crate::parser::{FigmaDocument, FigmaPage};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Stats produced during a conversion.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConversionStats {
    pub nodes_converted: u32,
    pub components_extracted: u32,
    pub warnings: Vec<String>,
}

/// Convert a Figma document into a Lux scene-graph JSON value.
pub fn figma_to_scene(doc: &FigmaDocument) -> Value {
    let mut stats = ConversionStats::default();
    let pages: Vec<Value> = doc
        .pages
        .iter()
        .map(|p| page_to_scene(p, &mut stats))
        .collect();

    json!({
        "kind": "scene",
        "id": doc.id,
        "name": doc.name,
        "version": doc.version,
        "pages": pages,
        "stats": {
            "nodes_converted": stats.nodes_converted,
            "components_extracted": stats.components_extracted,
            "warnings": stats.warnings,
        }
    })
}

fn page_to_scene(page: &FigmaPage, stats: &mut ConversionStats) -> Value {
    let nodes: Vec<Value> = page.nodes.iter().map(|n| node_to_scene(n, stats)).collect();
    json!({
        "kind": "page",
        "id": page.id,
        "name": page.name,
        "nodes": nodes,
    })
}

fn node_to_scene(node: &FigmaNode, stats: &mut ConversionStats) -> Value {
    stats.nodes_converted += 1;
    if matches!(node.kind, NodeKind::Component | NodeKind::ComponentSet) {
        stats.components_extracted += 1;
    }
    let kind_label = scene_kind(&node.kind);
    let fill = node
        .fills
        .first()
        .and_then(|f| f.color.clone())
        .unwrap_or_default();
    let children: Vec<Value> = node
        .children
        .iter()
        .map(|c| node_to_scene(c, stats))
        .collect();

    if !node.visible {
        stats
            .warnings
            .push(format!("hidden node {} kept in output", node.id));
    }

    json!({
        "kind": kind_label,
        "id": node.id,
        "name": node.name,
        "x": node.x,
        "y": node.y,
        "width": node.width,
        "height": node.height,
        "rotation": node.rotation,
        "opacity": node.opacity,
        "fill": fill,
        "text": node.characters,
        "children": children,
    })
}

fn scene_kind(k: &NodeKind) -> &'static str {
    match k {
        NodeKind::Document => "document",
        NodeKind::Canvas => "canvas",
        NodeKind::Frame => "frame",
        NodeKind::Group => "group",
        NodeKind::Component => "component",
        NodeKind::ComponentSet => "component_set",
        NodeKind::Instance => "instance",
        NodeKind::Text => "text",
        NodeKind::Rectangle => "rect",
        NodeKind::Ellipse => "ellipse",
        NodeKind::Vector => "vector",
        NodeKind::Line => "line",
        NodeKind::RegularPolygon => "polygon",
        NodeKind::Star => "star",
        NodeKind::BooleanOperation => "boolean",
        NodeKind::Slice => "slice",
    }
}

/// Convert a Lux scene-graph JSON value back into a Figma document.
pub fn scene_to_figma(scene: &Value) -> FigmaDocument {
    let id = scene
        .get("id")
        .and_then(|x| x.as_str())
        .unwrap_or("doc")
        .to_string();
    let name = scene
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("Untitled")
        .to_string();
    let version = scene
        .get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("0")
        .to_string();
    let pages: Vec<FigmaPage> = scene
        .get("pages")
        .and_then(|x| x.as_array())
        .map(|arr| arr.iter().map(scene_page_to_figma).collect())
        .unwrap_or_default();

    FigmaDocument {
        id,
        name,
        version,
        pages,
        components: HashMap::new(),
        styles: HashMap::new(),
    }
}

fn scene_page_to_figma(v: &Value) -> FigmaPage {
    FigmaPage {
        id: v
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("0:0")
            .to_string(),
        name: v
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("Page")
            .to_string(),
        nodes: v
            .get("nodes")
            .and_then(|x| x.as_array())
            .map(|arr| arr.iter().map(scene_node_to_figma).collect())
            .unwrap_or_default(),
    }
}

fn scene_node_to_figma(v: &Value) -> FigmaNode {
    let kind_str = v.get("kind").and_then(|x| x.as_str()).unwrap_or("frame");
    let kind = match kind_str {
        "frame" => NodeKind::Frame,
        "group" => NodeKind::Group,
        "rect" => NodeKind::Rectangle,
        "ellipse" => NodeKind::Ellipse,
        "text" => NodeKind::Text,
        "component" => NodeKind::Component,
        "component_set" => NodeKind::ComponentSet,
        "instance" => NodeKind::Instance,
        "vector" => NodeKind::Vector,
        "line" => NodeKind::Line,
        "polygon" => NodeKind::RegularPolygon,
        "star" => NodeKind::Star,
        "boolean" => NodeKind::BooleanOperation,
        "slice" => NodeKind::Slice,
        "canvas" => NodeKind::Canvas,
        "document" => NodeKind::Document,
        _ => NodeKind::Frame,
    };
    let mut node = FigmaNode::new(
        v.get("id").and_then(|x| x.as_str()).unwrap_or("0:0"),
        v.get("name").and_then(|x| x.as_str()).unwrap_or("Node"),
        kind,
    );
    node.x = v.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    node.y = v.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    node.width = v.get("width").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    node.height = v.get("height").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    node.rotation = v.get("rotation").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    node.opacity = v.get("opacity").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    node.characters = v.get("text").and_then(|x| x.as_str()).map(String::from);
    if let Some(color) = v.get("fill").and_then(|x| x.as_str())
        && !color.is_empty()
    {
        node.fills.push(FigmaFill {
            kind: FillKind::SolidFill,
            color: Some(color.to_string()),
        });
    }
    if let Some(children) = v.get("children").and_then(|x| x.as_array()) {
        for c in children {
            node.children.push(scene_node_to_figma(c));
        }
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{ComponentMeta, StyleMeta};

    fn doc_with_one_frame() -> FigmaDocument {
        let mut frame = FigmaNode::new("1:1", "Hero", NodeKind::Frame);
        frame.width = 1000.0;
        frame.height = 500.0;
        frame.fills.push(FigmaFill::solid("#abcdef"));
        let rect = FigmaNode::new("1:2", "Box", NodeKind::Rectangle);
        frame.children.push(rect);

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
    fn figma_to_scene_top_level_shape() {
        let scene = figma_to_scene(&doc_with_one_frame());
        assert_eq!(scene["kind"], "scene");
        assert_eq!(scene["pages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn figma_to_scene_counts_nodes() {
        let scene = figma_to_scene(&doc_with_one_frame());
        let n = scene["stats"]["nodes_converted"].as_u64().unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn components_are_counted() {
        let mut doc = doc_with_one_frame();
        doc.pages[0]
            .nodes
            .push(FigmaNode::new("1:9", "Btn", NodeKind::Component));
        let scene = figma_to_scene(&doc);
        assert_eq!(scene["stats"]["components_extracted"].as_u64().unwrap(), 1);
    }

    #[test]
    fn fills_propagate_into_scene() {
        let scene = figma_to_scene(&doc_with_one_frame());
        let frame = &scene["pages"][0]["nodes"][0];
        assert_eq!(frame["fill"], "#abcdef");
    }

    #[test]
    fn scene_to_figma_recovers_basic_shape() {
        let scene = figma_to_scene(&doc_with_one_frame());
        let recovered = scene_to_figma(&scene);
        assert_eq!(recovered.pages.len(), 1);
        assert_eq!(recovered.pages[0].nodes.len(), 1);
        assert_eq!(recovered.pages[0].nodes[0].kind, NodeKind::Frame);
        assert_eq!(recovered.pages[0].nodes[0].children.len(), 1);
        assert_eq!(
            recovered.pages[0].nodes[0].children[0].kind,
            NodeKind::Rectangle
        );
    }

    #[test]
    fn scene_to_figma_recovers_fill() {
        let scene = figma_to_scene(&doc_with_one_frame());
        let recovered = scene_to_figma(&scene);
        let frame = &recovered.pages[0].nodes[0];
        assert_eq!(frame.fills[0].color.as_deref(), Some("#abcdef"));
    }

    #[test]
    fn hidden_nodes_emit_warning() {
        let mut doc = doc_with_one_frame();
        doc.pages[0].nodes[0].visible = false;
        let scene = figma_to_scene(&doc);
        let warnings = scene["stats"]["warnings"].as_array().unwrap();
        assert!(!warnings.is_empty());
    }

    #[test]
    fn document_metadata_round_trips() {
        // Ensure unrelated metadata maps don't break round-tripping.
        let mut doc = doc_with_one_frame();
        doc.components.insert(
            "c1".into(),
            ComponentMeta {
                key: "k".into(),
                name: "Btn".into(),
                description: "".into(),
            },
        );
        doc.styles.insert(
            "s1".into(),
            StyleMeta {
                key: "sk".into(),
                name: "Body".into(),
                style_type: "TEXT".into(),
            },
        );
        let scene = figma_to_scene(&doc);
        let recovered = scene_to_figma(&scene);
        assert_eq!(recovered.id, doc.id);
        assert_eq!(recovered.name, doc.name);
        assert_eq!(recovered.version, doc.version);
    }
}
