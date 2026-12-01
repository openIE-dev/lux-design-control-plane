//! Core Figma node model.
//!
//! Mirrors the subset of Figma's node hierarchy that is interesting for
//! design-to-scene conversion.

use serde::{Deserialize, Serialize};

/// All node kinds supported by the importer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    Document,
    Canvas,
    Frame,
    Group,
    Component,
    ComponentSet,
    Instance,
    Text,
    Rectangle,
    Ellipse,
    Vector,
    Line,
    RegularPolygon,
    Star,
    BooleanOperation,
    Slice,
}

impl NodeKind {
    /// Returns the wire-format string Figma uses (e.g. "FRAME").
    pub fn as_wire(&self) -> &'static str {
        match self {
            NodeKind::Document => "DOCUMENT",
            NodeKind::Canvas => "CANVAS",
            NodeKind::Frame => "FRAME",
            NodeKind::Group => "GROUP",
            NodeKind::Component => "COMPONENT",
            NodeKind::ComponentSet => "COMPONENT_SET",
            NodeKind::Instance => "INSTANCE",
            NodeKind::Text => "TEXT",
            NodeKind::Rectangle => "RECTANGLE",
            NodeKind::Ellipse => "ELLIPSE",
            NodeKind::Vector => "VECTOR",
            NodeKind::Line => "LINE",
            NodeKind::RegularPolygon => "REGULAR_POLYGON",
            NodeKind::Star => "STAR",
            NodeKind::BooleanOperation => "BOOLEAN_OPERATION",
            NodeKind::Slice => "SLICE",
        }
    }

    pub fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "DOCUMENT" => NodeKind::Document,
            "CANVAS" => NodeKind::Canvas,
            "FRAME" => NodeKind::Frame,
            "GROUP" => NodeKind::Group,
            "COMPONENT" => NodeKind::Component,
            "COMPONENT_SET" => NodeKind::ComponentSet,
            "INSTANCE" => NodeKind::Instance,
            "TEXT" => NodeKind::Text,
            "RECTANGLE" => NodeKind::Rectangle,
            "ELLIPSE" => NodeKind::Ellipse,
            "VECTOR" => NodeKind::Vector,
            "LINE" => NodeKind::Line,
            "REGULAR_POLYGON" => NodeKind::RegularPolygon,
            "STAR" => NodeKind::Star,
            "BOOLEAN_OPERATION" => NodeKind::BooleanOperation,
            "SLICE" => NodeKind::Slice,
            _ => return None,
        })
    }
}

/// A Figma fill (solid color, gradient, image).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FigmaFill {
    pub kind: FillKind,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillKind {
    SolidFill,
    GradientLinear,
    Image,
}

impl FigmaFill {
    pub fn solid(color: impl Into<String>) -> Self {
        Self {
            kind: FillKind::SolidFill,
            color: Some(color.into()),
        }
    }
}

/// Stroke description.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FigmaStroke {
    pub color: String,
    pub weight: f32,
}

/// Effect descriptions (shadows, blurs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FigmaEffect {
    DropShadow {
        offset_x: f32,
        offset_y: f32,
        radius: f32,
        color: String,
    },
    InnerShadow {
        offset_x: f32,
        offset_y: f32,
        radius: f32,
        color: String,
    },
    BackgroundBlur {
        radius: f32,
    },
}

/// Layout constraints for a Figma node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FigmaConstraints {
    pub horizontal: String,
    pub vertical: String,
}

impl Default for FigmaConstraints {
    fn default() -> Self {
        Self {
            horizontal: "LEFT".into(),
            vertical: "TOP".into(),
        }
    }
}

/// A node in a Figma document tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FigmaNode {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub visible: bool,
    pub locked: bool,
    pub children: Vec<FigmaNode>,
    pub fills: Vec<FigmaFill>,
    pub strokes: Vec<FigmaStroke>,
    pub effects: Vec<FigmaEffect>,
    pub constraints: FigmaConstraints,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
    pub opacity: f32,
    #[serde(default)]
    pub characters: Option<String>,
}

impl FigmaNode {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: NodeKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            visible: true,
            locked: false,
            children: Vec::new(),
            fills: Vec::new(),
            strokes: Vec::new(),
            effects: Vec::new(),
            constraints: FigmaConstraints::default(),
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            rotation: 0.0,
            opacity: 1.0,
            characters: None,
        }
    }

    pub fn add_child(&mut self, child: FigmaNode) -> &mut FigmaNode {
        self.children.push(child);
        self.children.last_mut().unwrap()
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(|c| c.count()).sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodekind_wire_roundtrip() {
        for k in [
            NodeKind::Document,
            NodeKind::Canvas,
            NodeKind::Frame,
            NodeKind::Group,
            NodeKind::Component,
            NodeKind::ComponentSet,
            NodeKind::Instance,
            NodeKind::Text,
            NodeKind::Rectangle,
            NodeKind::Ellipse,
            NodeKind::Vector,
            NodeKind::Line,
            NodeKind::RegularPolygon,
            NodeKind::Star,
            NodeKind::BooleanOperation,
            NodeKind::Slice,
        ] {
            let wire = k.as_wire();
            assert_eq!(NodeKind::from_wire(wire), Some(k.clone()));
        }
    }

    #[test]
    fn unknown_wire_returns_none() {
        assert!(NodeKind::from_wire("UFO").is_none());
    }

    #[test]
    fn node_defaults_are_sane() {
        let n = FigmaNode::new("1:1", "Frame", NodeKind::Frame);
        assert!(n.visible);
        assert!(!n.locked);
        assert_eq!(n.opacity, 1.0);
        assert_eq!(n.constraints.horizontal, "LEFT");
    }

    #[test]
    fn add_child_returns_handle() {
        let mut parent = FigmaNode::new("1", "p", NodeKind::Frame);
        let child = FigmaNode::new("2", "c", NodeKind::Rectangle);
        let handle = parent.add_child(child);
        handle.opacity = 0.5;
        assert_eq!(parent.children[0].opacity, 0.5);
    }

    #[test]
    fn count_is_recursive() {
        let mut root = FigmaNode::new("0", "root", NodeKind::Frame);
        let mut c1 = FigmaNode::new("1", "c1", NodeKind::Frame);
        c1.add_child(FigmaNode::new("2", "leaf", NodeKind::Rectangle));
        root.add_child(c1);
        root.add_child(FigmaNode::new("3", "c2", NodeKind::Rectangle));
        assert_eq!(root.count(), 4);
    }

    #[test]
    fn solid_fill_helper_sets_color() {
        let f = FigmaFill::solid("#ff0000");
        assert_eq!(f.kind, FillKind::SolidFill);
        assert_eq!(f.color.as_deref(), Some("#ff0000"));
    }

    #[test]
    fn effect_serialisation_distinguishes_variants() {
        let drop = FigmaEffect::DropShadow {
            offset_x: 1.0,
            offset_y: 2.0,
            radius: 4.0,
            color: "#000".into(),
        };
        let s = serde_json::to_string(&drop).unwrap();
        assert!(s.contains("DropShadow"));
        let blur = FigmaEffect::BackgroundBlur { radius: 8.0 };
        let s2 = serde_json::to_string(&blur).unwrap();
        assert!(s2.contains("BackgroundBlur"));
    }
}
