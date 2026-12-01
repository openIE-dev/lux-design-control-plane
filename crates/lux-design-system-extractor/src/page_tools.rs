//! Page tool surface for the studio surface.
//!
//! Chrome's WebMCP imperative API (`document.modelContext`) registers a tool
//! with a name, description, and `inputSchema`, then runs it with JSON
//! arguments. This module is that list and that call for Lux. The tools are
//! the ones the surface already trusts. An unknown name is refused. A known
//! name runs a handler in this file and returns JSON. Nothing in the
//! arguments is executed as a script.
//!
//! `toolchange` listeners receive the new list when a tool is added, removed,
//! or its schema changes. Replacing the list with the same tools does not
//! notify. A call can be aborted before the handler runs: the surface is left
//! as it was, and the result is [`PageToolError::Aborted`]. Aborting after
//! the call has returned does not undo the update.
//!
//! The list is same-origin. `getTools({ fromOrigins })` and `exposedTo` are
//! not implemented.
//!
//! The catalog stays [`catalog`](crate::surface::catalog): text, button,
//! stack, table, input, and checkbox.

use crate::library::{ComponentDef, ComponentLibrary, TokenBinding};
use crate::surface::{Surface, SurfaceDocument, catalog};
use crate::token_document::{TokenDocument, TokenDocumentError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const MAX_BUTTON_TEXT: usize = 200;

struct ToolSpec {
    name: &'static str,
    description: &'static str,
    read_only: bool,
    properties: &'static [(&'static str, &'static str)],
    required: &'static [&'static str],
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "list_catalog",
        description: "List the surface catalog this page paints: text, button, stack, table, input, and checkbox.",
        read_only: true,
        properties: &[],
        required: &[],
    },
    ToolSpec {
        name: "read_surface",
        description: "Read the page surface id, instance count, button text, input value, and checkbox.",
        read_only: true,
        properties: &[],
        required: &[],
    },
    ToolSpec {
        name: "set_button_text",
        description: "Set the text of the button on this page surface.",
        read_only: false,
        properties: &[("text", "string")],
        required: &["text"],
    },
    ToolSpec {
        name: "set_input_value",
        description: "Set the string value of the input on this page surface.",
        read_only: false,
        properties: &[("value", "string")],
        required: &["value"],
    },
    ToolSpec {
        name: "set_checkbox",
        description: "Set the checkbox on this page surface.",
        read_only: false,
        properties: &[("value", "boolean")],
        required: &["value"],
    },
];

/// A tool the page publishes. `execute` is not part of this record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublishedTool {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    pub annotations: Value,
}

/// Why a call did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageToolError {
    UnknownTool,
    Refused(String),
    /// The call was aborted before the handler wrote the surface.
    Aborted,
}

type ToolListener = Box<dyn FnMut(&[PublishedTool]) + Send>;

/// Same-origin tool list. Listeners run only when the ordered list changes.
pub struct PageToolWatch {
    tools: Vec<PublishedTool>,
    listeners: Vec<ToolListener>,
}

impl PageToolWatch {
    /// The tools the studio surface already trusts, in name order.
    pub fn trusted() -> Self {
        Self {
            tools: published_tools(),
            listeners: Vec::new(),
        }
    }

    /// A list already loaded from disk. Listeners are empty.
    pub fn from_list(tools: Vec<PublishedTool>) -> Self {
        Self {
            tools,
            listeners: Vec::new(),
        }
    }

    pub fn tools(&self) -> &[PublishedTool] {
        &self.tools
    }

    /// `toolchange`. Subscribing does not emit the current list.
    pub fn on_toolchange(&mut self, listener: impl FnMut(&[PublishedTool]) + Send + 'static) {
        self.listeners.push(Box::new(listener));
    }

    /// Install `next`. Names are ordered. An equal list does not notify.
    /// Returns whether listeners ran.
    pub fn revise(&mut self, next: Vec<PublishedTool>) -> bool {
        let next = canonicalize(next);
        if next == self.tools {
            return false;
        }
        self.tools = next;
        let snapshot = self.tools.clone();
        for listener in &mut self.listeners {
            listener(&snapshot);
        }
        true
    }
}

fn canonicalize(tools: Vec<PublishedTool>) -> Vec<PublishedTool> {
    let mut by_name = BTreeMap::new();
    for tool in tools {
        by_name.insert(tool.name.clone(), tool);
    }
    by_name.into_values().collect()
}

/// The surface document the floor already paints, used by the page tools.
pub fn trusted_surface_document() -> Result<SurfaceDocument, TokenDocumentError> {
    let tokens = TokenDocument::from_dtcg(
        r##"{"color":{"primary":{"$type":"color","$value":"#112233"},"quiet":{"$type":"color","$value":"#445566"}},"spacing":{"pad":{"$type":"dimension","$value":"8px"}}}"##,
    )?;
    let library = ComponentLibrary {
        tokens,
        components: vec![ComponentDef {
            name: "button".into(),
            bindings: vec![TokenBinding {
                property: "background".into(),
                token: "color.primary".into(),
            }],
            variants: vec![],
        }],
    };
    let mut label = crate::SurfaceInstance::new("label", "text");
    label.text = Some("Surface".into());
    label.tokens = vec![TokenBinding {
        property: "color".into(),
        token: "color.primary".into(),
    }];
    let mut action = crate::SurfaceInstance::new("action", "button");
    action.component = Some("button".into());
    action.text = Some("Open".into());
    action.tokens = vec![TokenBinding {
        property: "background".into(),
        token: "color.primary".into(),
    }];
    let mut grid = crate::SurfaceInstance::new("grid", "table");
    grid.columns = vec!["name".into(), "count".into()];
    grid.rows = Some("/rows".into());
    grid.tokens = vec![TokenBinding {
        property: "color".into(),
        token: "color.primary".into(),
    }];
    let mut field = crate::SurfaceInstance::new("field", "input");
    field.name = Some("query".into());
    let mut mark = crate::SurfaceInstance::new("mark", "checkbox");
    mark.name = Some("ready".into());
    let mut root = crate::SurfaceInstance::new("root", "stack");
    root.children = vec![
        "label".into(),
        "action".into(),
        "field".into(),
        "mark".into(),
        "grid".into(),
    ];
    root.tokens = vec![TokenBinding {
        property: "gap".into(),
        token: "spacing.pad".into(),
    }];
    let mut data = Map::new();
    data.insert(
        "rows".into(),
        Value::Array(
            [("brass", "1"), ("quiet", "2")]
                .into_iter()
                .map(|(name, count)| {
                    let mut row = Map::new();
                    row.insert("count".into(), Value::String(count.into()));
                    row.insert("name".into(), Value::String(name.into()));
                    Value::Object(row)
                })
                .collect(),
        ),
    );
    data.insert("query".into(), Value::String("brass".into()));
    data.insert("ready".into(), Value::Bool(true));
    SurfaceDocument::new(
        "floor",
        library,
        vec![root, label, action, field, mark, grid],
        data,
    )
}

/// Tools in name order, the same order `getTools` uses.
pub fn published_tools() -> Vec<PublishedTool> {
    let mut tools: Vec<PublishedTool> = TOOLS
        .iter()
        .map(|spec| PublishedTool {
            name: spec.name.into(),
            description: spec.description.into(),
            input_schema: input_schema(spec),
            annotations: json!({ "readOnlyHint": spec.read_only }),
        })
        .collect();
    tools.sort_by(|left, right| left.name.cmp(&right.name));
    tools
}

/// Run one trusted tool. `arguments` is JSON. A field named `execute` or
/// `script` is refused and is not called. Arguments that do not match the
/// published input schema are refused before the handler runs.
pub fn call_tool(
    surface: &mut Surface,
    name: &str,
    arguments: &Value,
) -> Result<Value, PageToolError> {
    call_tool_signaled(surface, name, arguments, false)
}

/// Same as [`call_tool`], against the tools this page publishes by default.
/// When `aborted` is set, the handler does not run and the surface is unchanged.
pub fn call_tool_signaled(
    surface: &mut Surface,
    name: &str,
    arguments: &Value,
    aborted: bool,
) -> Result<Value, PageToolError> {
    call_published_tool(surface, &published_tools(), name, arguments, aborted)
}

/// Run one tool from `tools`. The arguments are checked against that tool's
/// `inputSchema` before any handler. A mismatch leaves the surface as it was.
/// This does not revise the tool list, so it does not emit `toolchange`.
pub fn call_published_tool(
    surface: &mut Surface,
    tools: &[PublishedTool],
    name: &str,
    arguments: &Value,
    aborted: bool,
) -> Result<Value, PageToolError> {
    if aborted {
        return Err(PageToolError::Aborted);
    }
    let Some(tool) = tools.iter().find(|tool| tool.name == name) else {
        return Err(PageToolError::UnknownTool);
    };
    let arguments = accept_schema(&tool.input_schema, arguments)?;
    match name {
        "list_catalog" => Ok(json!({
            "catalog": catalog().to_vec(),
        })),
        "read_surface" => Ok(read_surface(surface)),
        "set_button_text" => set_button_text(surface, arguments.get("text")),
        "set_input_value" => set_input_value(surface, arguments.get("value")),
        "set_checkbox" => set_checkbox(surface, arguments.get("value")),
        _ => Err(PageToolError::UnknownTool),
    }
}

fn input_schema(spec: &ToolSpec) -> Value {
    let mut properties = Map::new();
    for (name, kind) in spec.properties {
        properties.insert((*name).into(), json!({ "type": kind }));
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": spec.required,
        "additionalProperties": false,
    })
}

fn accept_schema(schema: &Value, arguments: &Value) -> Result<Map<String, Value>, PageToolError> {
    let Value::Object(map) = arguments else {
        return Err(PageToolError::Refused("arguments are not an object".into()));
    };
    if map.contains_key("execute") || map.contains_key("script") {
        return Err(PageToolError::Refused(
            "script is not a tool argument".into(),
        ));
    }
    let Some(schema) = schema.as_object() else {
        return Err(PageToolError::Refused("input schema is refused".into()));
    };
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return Err(PageToolError::Refused("input schema is refused".into()));
    }
    let properties = schema.get("properties").and_then(Value::as_object);
    let allow_extra = schema
        .get("additionalProperties")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !allow_extra {
        for key in map.keys() {
            let known = properties.is_some_and(|fields| fields.contains_key(key));
            if !known {
                return Err(PageToolError::Refused(format!("unknown argument {key}")));
            }
        }
    }
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for item in required {
            let Some(name) = item.as_str() else {
                continue;
            };
            if !map.contains_key(name) {
                return Err(PageToolError::Refused(format!("missing {name}")));
            }
        }
    }
    if let Some(properties) = properties {
        for (name, spec) in properties {
            let Some(value) = map.get(name) else {
                continue;
            };
            let Some(kind) = spec.get("type").and_then(Value::as_str) else {
                continue;
            };
            if !value_matches(kind, value) {
                return Err(PageToolError::Refused(format!("{name} is not a {kind}")));
            }
        }
    }
    Ok(map.clone())
}

fn value_matches(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "null" => value.is_null(),
        _ => false,
    }
}

fn read_surface(surface: &Surface) -> Value {
    let Some(document) = surface.document() else {
        return json!({ "present": false });
    };
    json!({
        "present": true,
        "id": document.id,
        "instances": document.instances.len(),
        "button": button_text(document),
        "input": input_value(document),
        "checkbox": checkbox_value(document),
        "catalog": catalog().to_vec(),
    })
}

fn bound_value<'a>(document: &'a SurfaceDocument, kind: &str) -> Option<&'a Value> {
    let name = document
        .instances
        .iter()
        .find(|item| item.kind == kind)?
        .name
        .as_deref()?;
    document.data.get(name)
}

fn input_value(document: &SurfaceDocument) -> Option<&str> {
    bound_value(document, "input").and_then(Value::as_str)
}

fn checkbox_value(document: &SurfaceDocument) -> Option<bool> {
    bound_value(document, "checkbox").and_then(Value::as_bool)
}

fn button_text(document: &SurfaceDocument) -> Option<&str> {
    document
        .instances
        .iter()
        .find(|item| item.id == "action" && item.kind == "button")
        .and_then(|item| item.text.as_deref())
}

fn set_button_text(surface: &mut Surface, text: Option<&Value>) -> Result<Value, PageToolError> {
    let Some(text) = text.and_then(Value::as_str) else {
        return Err(PageToolError::Refused("text is not a string".into()));
    };
    if text.is_empty() || text.chars().count() > MAX_BUTTON_TEXT {
        return Err(PageToolError::Refused("text length is refused".into()));
    }
    let Some(document) = surface.document() else {
        return Err(PageToolError::Refused("missing surface".into()));
    };
    let Some(mut action) = document
        .instances
        .iter()
        .find(|item| item.id == "action" && item.kind == "button")
        .cloned()
    else {
        return Err(PageToolError::Refused("missing button".into()));
    };
    let id = document.id.clone();
    action.text = Some(text.into());
    surface
        .update_components(&id, vec![action])
        .map_err(|err| PageToolError::Refused(err.to_string()))?;
    Ok(json!({
        "id": "action",
        "kind": "button",
        "text": text,
    }))
}

fn set_input_value(surface: &mut Surface, value: Option<&Value>) -> Result<Value, PageToolError> {
    let Some(text) = value.and_then(Value::as_str) else {
        return Err(PageToolError::Refused("value is not a string".into()));
    };
    set_bound(surface, "input", Value::String(text.into()))
}

fn set_checkbox(surface: &mut Surface, value: Option<&Value>) -> Result<Value, PageToolError> {
    let Some(flag) = value.and_then(Value::as_bool) else {
        return Err(PageToolError::Refused("value is not a boolean".into()));
    };
    set_bound(surface, "checkbox", Value::Bool(flag))
}

fn set_bound(surface: &mut Surface, kind: &str, value: Value) -> Result<Value, PageToolError> {
    let Some(document) = surface.document() else {
        return Err(PageToolError::Refused("missing surface".into()));
    };
    let Some(instance) = document.instances.iter().find(|item| item.kind == kind) else {
        return Err(PageToolError::Refused(format!("missing {kind}")));
    };
    let Some(name) = instance.name.clone() else {
        return Err(PageToolError::Refused(format!("missing {kind}")));
    };
    let surface_id = document.id.clone();
    let instance_id = instance.id.clone();
    let mut data = Map::new();
    data.insert(name.clone(), value.clone());
    surface
        .update_data(&surface_id, data)
        .map_err(|err| PageToolError::Refused(err.to_string()))?;
    Ok(json!({
        "id": instance_id,
        "kind": kind,
        "name": name,
        "value": value,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_surface() -> Surface {
        let mut surface = Surface::default();
        surface
            .create(trusted_surface_document().expect("trusted surface"))
            .expect("create");
        surface
    }

    #[test]
    fn the_page_publishes_the_trusted_tools_in_name_order() {
        let tools = published_tools();
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "list_catalog",
                "read_surface",
                "set_button_text",
                "set_checkbox",
                "set_input_value"
            ]
        );
        for tool in &tools {
            assert!(!tool.description.is_empty());
            assert_eq!(tool.input_schema["type"], "object");
            assert!(tool.input_schema.get("execute").is_none());
            assert!(tool.annotations.get("readOnlyHint").is_some());
        }
        let catalog_tool = tools
            .iter()
            .find(|tool| tool.name == "list_catalog")
            .unwrap();
        assert_eq!(catalog_tool.annotations["readOnlyHint"], true);
        assert_eq!(
            catalog().to_vec(),
            vec!["text", "button", "stack", "table", "input", "checkbox"]
        );
    }

    #[test]
    fn a_known_tool_returns_json_and_an_unknown_tool_is_refused() {
        let mut surface = open_surface();
        let listed = call_tool(&mut surface, "list_catalog", &json!({})).unwrap();
        assert_eq!(listed["catalog"].as_array().unwrap().len(), 6);
        assert_eq!(listed["catalog"][0], "text");
        assert_eq!(listed["catalog"][1], "button");
        assert_eq!(listed["catalog"][2], "stack");
        assert_eq!(listed["catalog"][3], "table");
        assert_eq!(listed["catalog"][4], "input");
        assert_eq!(listed["catalog"][5], "checkbox");

        let read = call_tool(&mut surface, "read_surface", &json!({})).unwrap();
        assert_eq!(read["present"], true);
        assert_eq!(read["id"], "floor");
        assert_eq!(read["instances"], 6);
        assert_eq!(read["button"], "Open");
        assert_eq!(read["input"], "brass");
        assert_eq!(read["checkbox"], true);

        let error = call_tool(&mut surface, "eval", &json!({"script": "alert(1)"})).unwrap_err();
        assert_eq!(error, PageToolError::UnknownTool);
        assert_eq!(
            call_tool(&mut surface, "read_surface", &json!({})).unwrap()["button"],
            "Open"
        );
    }

    #[test]
    fn set_button_text_patches_the_surface_and_does_not_run_a_script() {
        let mut surface = open_surface();
        let script = "<script>alert(1)</script>";
        let refused = call_tool(
            &mut surface,
            "set_button_text",
            &json!({"text": "Open", "execute": script}),
        )
        .unwrap_err();
        assert_eq!(
            refused,
            PageToolError::Refused("script is not a tool argument".into())
        );
        assert_eq!(
            call_tool(&mut surface, "read_surface", &json!({})).unwrap()["button"],
            "Open"
        );

        let patched = call_tool(&mut surface, "set_button_text", &json!({"text": script})).unwrap();
        assert_eq!(patched["kind"], "button");
        assert_eq!(patched["text"], script);
        assert_eq!(
            call_tool(&mut surface, "read_surface", &json!({})).unwrap()["button"],
            script
        );
        let html = surface.document().unwrap().compile_html().unwrap();
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<iframe"), "{html}");

        let again =
            call_tool(&mut surface, "set_button_text", &json!({"text": "Patched"})).unwrap();
        assert_eq!(again["text"], "Patched");
        let html = surface.document().unwrap().compile_html().unwrap();
        assert!(html.contains(">Patched</button>"), "{html}");
        assert!(html.contains("<td>brass</td>"), "{html}");
    }

    #[test]
    fn a_string_argument_and_a_missing_surface_are_refused() {
        let mut surface = open_surface();
        let error = call_tool(&mut surface, "list_catalog", &json!("alert(1)")).unwrap_err();
        assert_eq!(
            error,
            PageToolError::Refused("arguments are not an object".into())
        );
        let mut empty = Surface::default();
        let error = call_tool(&mut empty, "set_button_text", &json!({"text": "Open"})).unwrap_err();
        assert_eq!(error, PageToolError::Refused("missing surface".into()));
    }

    #[test]
    fn toolchange_notifies_in_name_order_and_skips_an_unchanged_list() {
        let mut watch = PageToolWatch::trusted();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = std::sync::Arc::clone(&seen);
        watch.on_toolchange(move |tools| {
            record
                .lock()
                .expect("toolchange record")
                .push(tools.to_vec());
        });
        assert!(seen.lock().expect("seen").is_empty());

        let mut next = watch.tools().to_vec();
        next.push(PublishedTool {
            name: "alpha_note".into(),
            description: "A same-origin note.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "required": [],
                "additionalProperties": false,
            }),
            annotations: json!({ "readOnlyHint": true }),
        });
        assert!(watch.revise(next));
        let events = seen.lock().expect("seen").clone();
        assert_eq!(events.len(), 1);
        let names: Vec<&str> = events[0].iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "alpha_note",
                "list_catalog",
                "read_surface",
                "set_button_text",
                "set_checkbox",
                "set_input_value"
            ]
        );

        let reversed: Vec<PublishedTool> = watch.tools().iter().rev().cloned().collect();
        assert!(!watch.revise(reversed));
        assert_eq!(seen.lock().expect("seen").len(), 1);

        let mut changed = watch.tools().to_vec();
        let note = changed
            .iter_mut()
            .find(|tool| tool.name == "alpha_note")
            .expect("alpha_note");
        note.input_schema["properties"] = json!({ "mark": { "type": "string" } });
        note.input_schema["required"] = json!(["mark"]);
        assert!(watch.revise(changed));
        let events = seen.lock().expect("seen").clone();
        assert_eq!(events.len(), 2);
        let schema = &events[1]
            .iter()
            .find(|tool| tool.name == "alpha_note")
            .expect("alpha_note")
            .input_schema;
        assert_eq!(schema["required"], json!(["mark"]));
        let names: Vec<&str> = events[1].iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "alpha_note",
                "list_catalog",
                "read_surface",
                "set_button_text",
                "set_checkbox",
                "set_input_value"
            ]
        );

        let remaining: Vec<PublishedTool> = watch
            .tools()
            .iter()
            .filter(|tool| tool.name != "alpha_note")
            .cloned()
            .collect();
        assert!(watch.revise(remaining));
        let events = seen.lock().expect("seen").clone();
        assert_eq!(events.len(), 3);
        let names: Vec<&str> = events[2].iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "list_catalog",
                "read_surface",
                "set_button_text",
                "set_checkbox",
                "set_input_value"
            ]
        );
    }

    #[test]
    fn a_schema_mismatch_does_not_run_or_notify() {
        let mut surface = open_surface();
        let mut watch = PageToolWatch::trusted();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(0u32));
        let record = std::sync::Arc::clone(&seen);
        watch.on_toolchange(move |_| {
            *record.lock().expect("toolchange record") += 1;
        });

        let missing = call_published_tool(
            &mut surface,
            watch.tools(),
            "set_button_text",
            &json!({}),
            false,
        )
        .unwrap_err();
        assert_eq!(missing, PageToolError::Refused("missing text".into()));
        let wrong = call_published_tool(
            &mut surface,
            watch.tools(),
            "set_button_text",
            &json!({"text": 1}),
            false,
        )
        .unwrap_err();
        assert_eq!(wrong, PageToolError::Refused("text is not a string".into()));
        let extra = call_published_tool(
            &mut surface,
            watch.tools(),
            "read_surface",
            &json!({"text": "Open"}),
            false,
        )
        .unwrap_err();
        assert_eq!(
            extra,
            PageToolError::Refused("unknown argument text".into())
        );
        assert_eq!(
            call_published_tool(
                &mut surface,
                watch.tools(),
                "read_surface",
                &json!({}),
                false
            )
            .unwrap()["button"],
            "Open"
        );
        let listed = call_published_tool(
            &mut surface,
            watch.tools(),
            "list_catalog",
            &json!({}),
            false,
        )
        .unwrap();
        assert_eq!(listed["catalog"].as_array().unwrap().len(), 6);
        assert!(
            listed["catalog"]
                .as_array()
                .unwrap()
                .iter()
                .any(|kind| kind == "input")
        );
        assert!(
            listed["catalog"]
                .as_array()
                .unwrap()
                .iter()
                .any(|kind| kind == "checkbox")
        );

        let bad_input = call_published_tool(
            &mut surface,
            watch.tools(),
            "set_input_value",
            &json!({"value": 1}),
            false,
        )
        .unwrap_err();
        assert_eq!(
            bad_input,
            PageToolError::Refused("value is not a string".into())
        );
        let bad_box = call_published_tool(
            &mut surface,
            watch.tools(),
            "set_checkbox",
            &json!({"value": "yes"}),
            false,
        )
        .unwrap_err();
        assert_eq!(
            bad_box,
            PageToolError::Refused("value is not a boolean".into())
        );
        let held = call_published_tool(
            &mut surface,
            watch.tools(),
            "read_surface",
            &json!({}),
            false,
        )
        .unwrap();
        assert_eq!(held["input"], "brass");
        assert_eq!(held["checkbox"], true);
        assert_eq!(held["button"], "Open");
        assert_eq!(*seen.lock().expect("seen"), 0);

        let patched_input = call_published_tool(
            &mut surface,
            watch.tools(),
            "set_input_value",
            &json!({"value": "quiet"}),
            false,
        )
        .unwrap();
        assert_eq!(patched_input["value"], "quiet");
        assert_eq!(patched_input["kind"], "input");
        let patched_box = call_published_tool(
            &mut surface,
            watch.tools(),
            "set_checkbox",
            &json!({"value": false}),
            false,
        )
        .unwrap();
        assert_eq!(patched_box["value"], false);
        assert_eq!(patched_box["kind"], "checkbox");
        let html = surface.document().unwrap().compile_html().unwrap();
        assert!(html.contains("value=\"quiet\""), "{html}");
        assert!(html.contains("type=\"checkbox\""), "{html}");
        assert!(!html.contains(" checked"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert_eq!(*seen.lock().expect("seen"), 0);

        let patched = call_published_tool(
            &mut surface,
            watch.tools(),
            "set_button_text",
            &json!({"text": "Kept"}),
            false,
        )
        .unwrap();
        assert_eq!(patched["text"], "Kept");
        assert_eq!(*seen.lock().expect("seen"), 0);
    }

    #[test]
    fn an_abort_before_the_handler_skips_the_surface_update() {
        let mut surface = open_surface();
        let aborted = call_tool_signaled(
            &mut surface,
            "set_button_text",
            &json!({"text": "Nope"}),
            true,
        )
        .unwrap_err();
        assert_eq!(aborted, PageToolError::Aborted);
        assert_eq!(
            call_tool(&mut surface, "read_surface", &json!({})).unwrap()["button"],
            "Open"
        );

        let applied = call_tool_signaled(
            &mut surface,
            "set_button_text",
            &json!({"text": "Kept"}),
            false,
        )
        .unwrap();
        assert_eq!(applied["text"], "Kept");
        let late = call_tool_signaled(
            &mut surface,
            "set_button_text",
            &json!({"text": "Later"}),
            true,
        )
        .unwrap_err();
        assert_eq!(late, PageToolError::Aborted);
        assert_eq!(
            call_tool(&mut surface, "read_surface", &json!({})).unwrap()["button"],
            "Kept"
        );
    }
}
