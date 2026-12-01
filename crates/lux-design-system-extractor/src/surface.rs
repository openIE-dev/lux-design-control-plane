//! One surface a later operation can update.
//!
//! The catalog is the kinds this crate will paint: text, button, stack,
//! table, input, and checkbox. An instance cites one of those kinds and token
//! names from a [`ComponentLibrary`](crate::ComponentLibrary). The data model
//! is a separate JSON object. An input cites a name whose value is a string.
//! A checkbox cites a name whose value is a boolean. Unknown kinds and missing
//! tokens are errors. The document has no HTML, iframe, or script field, and
//! [`SurfaceDocument::compile_html`] does not run anything the document wrote.
//!
//! Operations are create, update components, update data, and delete. The
//! second operation patches the surface the first one created, including an
//! input value or a checkbox. The same operations on an empty surface yield
//! the same JSON. A table is text cells, at most 12 columns and 200 rows.

use crate::library::{ComponentLibrary, TokenBinding, component_class, declaration_lines};
use crate::token_document::TokenDocumentError;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const CATALOG: [&str; 6] = ["text", "button", "stack", "table", "input", "checkbox"];
const MAX_COLUMNS: usize = 12;
const MAX_ROWS: usize = 200;

/// Kinds this crate paints. A page tool is not one of these.
pub fn catalog() -> &'static [&'static str] {
    &CATALOG
}

fn err(message: impl Into<String>) -> TokenDocumentError {
    TokenDocumentError(message.into())
}

/// One instance. `kind` is a catalog name. `tokens` cite the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceInstance {
    pub id: String,
    pub kind: String,
    pub component: Option<String>,
    pub variant: Option<String>,
    pub text: Option<String>,
    /// Data-model key for an input or a checkbox.
    pub name: Option<String>,
    pub children: Vec<String>,
    pub columns: Vec<String>,
    pub rows: Option<String>,
    pub tokens: Vec<TokenBinding>,
}

impl SurfaceInstance {
    pub fn new(id: impl Into<String>, kind: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
            component: None,
            variant: None,
            text: None,
            name: None,
            children: Vec::new(),
            columns: Vec::new(),
            rows: None,
            tokens: Vec::new(),
        }
    }
}

/// Catalog, library, instances, and data for one surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceDocument {
    pub id: String,
    pub library: ComponentLibrary,
    pub instances: Vec<SurfaceInstance>,
    pub data: Map<String, Value>,
}

/// The surface later operations patch. Empty after delete.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Surface {
    document: Option<SurfaceDocument>,
}

/// One change to a [`Surface`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurfaceOp {
    Create(SurfaceDocument),
    UpdateComponents {
        id: String,
        instances: Vec<SurfaceInstance>,
    },
    UpdateData {
        id: String,
        data: Map<String, Value>,
    },
    Delete {
        id: String,
    },
}

impl SurfaceDocument {
    pub fn new(
        id: impl Into<String>,
        library: ComponentLibrary,
        instances: Vec<SurfaceInstance>,
        data: Map<String, Value>,
    ) -> Result<Self, TokenDocumentError> {
        let document = Self {
            id: id.into(),
            library,
            instances,
            data: sort_object(data),
        };
        document.check()?;
        Ok(document)
    }

    pub fn to_json(&self) -> String {
        let mut root = Map::new();
        root.insert(
            "catalog".into(),
            Value::Array(
                CATALOG
                    .iter()
                    .map(|kind| Value::String((*kind).into()))
                    .collect(),
            ),
        );
        root.insert("id".into(), Value::String(self.id.clone()));
        root.insert("library".into(), library_value(&self.library));
        root.insert(
            "instances".into(),
            Value::Array(self.instances.iter().map(instance_json).collect()),
        );
        root.insert("data".into(), Value::Object(self.data.clone()));
        let mut json = serde_json::to_string_pretty(&Value::Object(root))
            .expect("surface document is JSON-safe");
        json.push('\n');
        json
    }

    pub fn from_json(json: &str) -> Result<Self, TokenDocumentError> {
        let root: Value = serde_json::from_str(json)
            .map_err(|e| err(format!("surface document is not JSON: {e}")))?;
        let root = require_object(&root, "surface document")?;
        reject_unknown(
            root,
            &["catalog", "id", "library", "instances", "data"],
            "surface document",
        )?;
        read_catalog(
            root.get("catalog")
                .ok_or_else(|| err("catalog is missing"))?,
        )?;
        let id = require_string(root.get("id").ok_or_else(|| err("id is missing"))?, "id")?;
        let library = match root.get("library") {
            None => return Err(err("library is missing")),
            Some(value) => {
                let raw = serde_json::to_string(value)
                    .map_err(|e| err(format!("library is not JSON: {e}")))?;
                ComponentLibrary::from_json(&raw)?
            }
        };
        let instances = match root.get("instances") {
            None => Vec::new(),
            Some(value) => read_instances(value)?,
        };
        let data = match root.get("data") {
            None => Map::new(),
            Some(value) => sort_object(require_object(value, "data")?.clone()),
        };
        Self::new(id, library, instances, data)
    }

    /// HTML for the studio stage. Token citations become the library's CSS
    /// variables. Text is escaped. No script is emitted.
    pub fn compile_html(&self) -> Result<String, TokenDocumentError> {
        self.check()?;
        let css = self.library.compile_css()?;
        if css.contains('<') || css.contains('>') {
            return Err(err("token css is not text"));
        }
        let mut body = String::new();
        let child_ids = child_ids(&self.instances);
        for instance in &self.instances {
            if child_ids.contains(instance.id.as_str()) {
                continue;
            }
            self.write_instance(&mut body, instance, &mut Vec::new())?;
        }
        Ok(format!(
            "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<style>\n{css}\n{RENDER_CSS}\n</style>\n</head>\n<body>\n{body}</body>\n</html>\n"
        ))
    }

    fn check(&self) -> Result<(), TokenDocumentError> {
        require_ident(&self.id, "surface")?;
        let _ = self.library.compile_css()?;
        let mut ids = BTreeSet::new();
        for instance in &self.instances {
            require_ident(&instance.id, "instance")?;
            if !ids.insert(instance.id.clone()) {
                return Err(err(format!("duplicate instance {}", instance.id)));
            }
            if !CATALOG.contains(&instance.kind.as_str()) {
                return Err(err(format!("unknown kind {}", instance.kind)));
            }
            self.check_instance(instance)?;
        }
        let mut names = BTreeSet::new();
        for instance in &self.instances {
            if let Some(name) = &instance.name
                && !names.insert(name.clone()) {
                    return Err(err(format!("duplicate name {name}")));
                }
        }
        self.check_graph()?;
        for instance in &self.instances {
            if instance.kind == "table" {
                self.read_rows(instance)?;
            }
        }
        Ok(())
    }

    fn check_instance(&self, instance: &SurfaceInstance) -> Result<(), TokenDocumentError> {
        self.library.cite(&instance.tokens)?;
        if let Some(component) = &instance.component {
            self.library
                .resolve(component, instance.variant.as_deref())?;
        } else if instance.variant.is_some() {
            return Err(err(format!(
                "instance {} has a variant and no component",
                instance.id
            )));
        }
        match instance.kind.as_str() {
            "text" | "button" => {
                if instance.text.is_none() {
                    return Err(err(format!("instance {} needs text", instance.id)));
                }
                if instance.name.is_some() {
                    return Err(err(format!("kind {} does not take a name", instance.kind)));
                }
                if !instance.children.is_empty() {
                    return Err(err(format!(
                        "kind {} does not take children",
                        instance.kind
                    )));
                }
                if !instance.columns.is_empty() || instance.rows.is_some() {
                    return Err(err(format!("kind {} does not take a table", instance.kind)));
                }
            }
            "input" | "checkbox" => {
                if instance.text.is_some() {
                    return Err(err(format!("kind {} does not take text", instance.kind)));
                }
                if !instance.children.is_empty() {
                    return Err(err(format!(
                        "kind {} does not take children",
                        instance.kind
                    )));
                }
                if !instance.columns.is_empty() || instance.rows.is_some() {
                    return Err(err(format!("kind {} does not take a table", instance.kind)));
                }
                let Some(name) = &instance.name else {
                    return Err(err(format!("instance {} needs a name", instance.id)));
                };
                require_ident(name, "name")?;
                let Some(value) = self.data.get(name) else {
                    return Err(err(format!("missing data {name}")));
                };
                match instance.kind.as_str() {
                    "input" if !value.is_string() => {
                        return Err(err(format!("input {name} is not a string")));
                    }
                    "checkbox" if !value.is_boolean() => {
                        return Err(err(format!("checkbox {name} is not a boolean")));
                    }
                    _ => {}
                }
            }
            "stack" => {
                if instance.text.is_some() {
                    return Err(err("kind stack does not take text"));
                }
                if instance.name.is_some() {
                    return Err(err("kind stack does not take a name"));
                }
                if !instance.columns.is_empty() || instance.rows.is_some() {
                    return Err(err("kind stack does not take a table"));
                }
            }
            "table" => {
                if instance.text.is_some() || !instance.children.is_empty() {
                    return Err(err("kind table does not take text or children"));
                }
                if instance.name.is_some() {
                    return Err(err("kind table does not take a name"));
                }
                if instance.columns.is_empty() || instance.columns.len() > MAX_COLUMNS {
                    return Err(err(format!(
                        "table {} has {} columns",
                        instance.id,
                        instance.columns.len()
                    )));
                }
                if instance.rows.is_none() {
                    return Err(err(format!("table {} needs a data path", instance.id)));
                }
                let mut names = BTreeSet::new();
                for column in &instance.columns {
                    require_ident(column, "column")?;
                    if !names.insert(column.clone()) {
                        return Err(err(format!("duplicate column {column}")));
                    }
                }
            }
            _ => return Err(err(format!("unknown kind {}", instance.kind))),
        }
        for binding in &instance.tokens {
            let _ = declaration_lines(&binding.property, &binding.token)?;
        }
        Ok(())
    }

    fn check_graph(&self) -> Result<(), TokenDocumentError> {
        let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
        for instance in &self.instances {
            if instance.kind != "stack" {
                continue;
            }
            for child in &instance.children {
                if !self.instances.iter().any(|item| item.id == *child) {
                    return Err(err(format!("unknown instance {child}")));
                }
                if parent
                    .insert(child.as_str(), instance.id.as_str())
                    .is_some()
                {
                    return Err(err(format!("instance {child} has two parents")));
                }
            }
        }
        for instance in &self.instances {
            if instance.kind != "stack" {
                continue;
            }
            let mut seen = BTreeSet::new();
            let mut cursor = instance.id.as_str();
            loop {
                if !seen.insert(cursor) {
                    return Err(err(format!("instance {cursor} is in a cycle")));
                }
                let Some(up) = parent.get(cursor).copied() else {
                    break;
                };
                cursor = up;
            }
        }
        Ok(())
    }

    fn read_rows(
        &self,
        instance: &SurfaceInstance,
    ) -> Result<Vec<Vec<String>>, TokenDocumentError> {
        let path = instance
            .rows
            .as_deref()
            .ok_or_else(|| err(format!("table {} needs a data path", instance.id)))?;
        let value = pointer(&self.data, path)?;
        let rows = value
            .as_array()
            .ok_or_else(|| err(format!("table {} data is not a list", instance.id)))?;
        if rows.len() > MAX_ROWS {
            return Err(err(format!(
                "table {} has {} rows",
                instance.id,
                rows.len()
            )));
        }
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let object = row
                .as_object()
                .ok_or_else(|| err("table cell is not text"))?;
            let mut cells = Vec::with_capacity(instance.columns.len());
            for column in &instance.columns {
                let cell = match object.get(column) {
                    None => String::new(),
                    Some(value) => cell_text(value)?,
                };
                cells.push(cell);
            }
            out.push(cells);
        }
        Ok(out)
    }

    fn write_instance(
        &self,
        out: &mut String,
        instance: &SurfaceInstance,
        stack: &mut Vec<String>,
    ) -> Result<(), TokenDocumentError> {
        if stack.iter().any(|id| id == &instance.id) {
            return Err(err(format!("instance {} is in a cycle", instance.id)));
        }
        stack.push(instance.id.clone());
        let style = style_attr(&instance.kind, &declaration_list(&instance.tokens)?);
        let class = match &instance.component {
            Some(component) => format!(
                " class=\"{}\"",
                escape(&component_class(component, instance.variant.as_deref()))
            ),
            None => String::new(),
        };
        let dom_id = format!("lux-{}", escape(&instance.id));
        let id = format!(" id=\"{dom_id}\"");
        match instance.kind.as_str() {
            "text" => {
                let text = instance.text.as_deref().unwrap_or("");
                out.push_str(&format!("<p{id}{class}{style}>{}</p>\n", escape(text)));
            }
            "button" => {
                let text = instance.text.as_deref().unwrap_or("");
                out.push_str(&format!(
                    "<button type=\"button\"{id}{class}{style}>{}</button>\n",
                    escape(text)
                ));
            }
            "input" => {
                let name = instance.name.as_deref().unwrap_or("");
                let value = self.data.get(name).and_then(Value::as_str).unwrap_or("");
                out.push_str(&format!(
                    "<label for=\"{dom_id}\">{}</label>\n<input type=\"text\"{id} name=\"{}\"{class}{style} value=\"{}\">\n",
                    escape(name),
                    escape(name),
                    escape(value)
                ));
            }
            "checkbox" => {
                let name = instance.name.as_deref().unwrap_or("");
                let checked = self
                    .data
                    .get(name)
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mark = if checked { " checked" } else { "" };
                out.push_str(&format!(
                    "<label for=\"{dom_id}\">{}</label>\n<input type=\"checkbox\"{id} name=\"{}\"{class}{style}{mark}>\n",
                    escape(name),
                    escape(name)
                ));
            }
            "stack" => {
                out.push_str(&format!("<div{id}{class}{style}>\n"));
                for child_id in &instance.children {
                    let Some(child) = self.instances.iter().find(|item| item.id == *child_id)
                    else {
                        return Err(err(format!("unknown instance {child_id}")));
                    };
                    self.write_instance(out, child, stack)?;
                }
                out.push_str("</div>\n");
            }
            "table" => {
                let rows = self.read_rows(instance)?;
                out.push_str(&format!("<table{id}{class}{style}>\n<thead><tr>"));
                for column in &instance.columns {
                    out.push_str(&format!("<th>{}</th>", escape(column)));
                }
                out.push_str("</tr></thead>\n<tbody>\n");
                for row in rows {
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str(&format!("<td>{}</td>", escape(&cell)));
                    }
                    out.push_str("</tr>\n");
                }
                out.push_str("</tbody>\n</table>\n");
            }
            _ => return Err(err(format!("unknown kind {}", instance.kind))),
        }
        stack.pop();
        Ok(())
    }
}

const RENDER_CSS: &str = "body{margin:16px;background:#fff}table{border-collapse:collapse}th,td{border:1px solid #ccc;padding:4px 8px;text-align:left}";

impl Surface {
    pub fn document(&self) -> Option<&SurfaceDocument> {
        self.document.as_ref()
    }

    pub fn apply(&mut self, op: SurfaceOp) -> Result<(), TokenDocumentError> {
        match op {
            SurfaceOp::Create(document) => self.create(document),
            SurfaceOp::UpdateComponents { id, instances } => self.update_components(&id, instances),
            SurfaceOp::UpdateData { id, data } => self.update_data(&id, data),
            SurfaceOp::Delete { id } => self.delete(&id),
        }
    }

    pub fn create(&mut self, document: SurfaceDocument) -> Result<(), TokenDocumentError> {
        document.check()?;
        self.document = Some(document);
        Ok(())
    }

    pub fn update_components(
        &mut self,
        id: &str,
        instances: Vec<SurfaceInstance>,
    ) -> Result<(), TokenDocumentError> {
        let Some(current) = self.document.clone() else {
            return Err(err("missing surface"));
        };
        if current.id != id {
            return Err(err(format!("unknown surface {id}")));
        }
        let mut next = current;
        for instance in instances {
            if let Some(slot) = next
                .instances
                .iter_mut()
                .find(|item| item.id == instance.id)
            {
                *slot = instance;
            } else {
                next.instances.push(instance);
            }
        }
        next.check()?;
        self.document = Some(next);
        Ok(())
    }

    pub fn update_data(
        &mut self,
        id: &str,
        data: Map<String, Value>,
    ) -> Result<(), TokenDocumentError> {
        let Some(current) = self.document.clone() else {
            return Err(err("missing surface"));
        };
        if current.id != id {
            return Err(err(format!("unknown surface {id}")));
        }
        let mut next = current;
        for (key, value) in data {
            next.data.insert(key, value);
        }
        next.data = sort_object(next.data);
        next.check()?;
        self.document = Some(next);
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<(), TokenDocumentError> {
        match &self.document {
            Some(document) if document.id == id => {
                self.document = None;
                Ok(())
            }
            Some(_) => Err(err(format!("unknown surface {id}"))),
            None => Err(err("missing surface")),
        }
    }
}

fn declaration_list(tokens: &[TokenBinding]) -> Result<Vec<String>, TokenDocumentError> {
    let mut lines = Vec::new();
    for binding in tokens {
        lines.extend(declaration_lines(&binding.property, &binding.token)?);
    }
    Ok(lines)
}

fn style_attr(kind: &str, decls: &[String]) -> String {
    let mut parts = Vec::new();
    if kind == "stack" {
        parts.push("display:flex".into());
        parts.push("flex-direction:column".into());
    }
    parts.extend(decls.iter().cloned());
    if parts.is_empty() {
        String::new()
    } else {
        format!(" style=\"{}\"", parts.join("; "))
    }
}

fn child_ids(instances: &[SurfaceInstance]) -> BTreeSet<&str> {
    let mut ids = BTreeSet::new();
    for instance in instances {
        if instance.kind == "stack" {
            for child in &instance.children {
                ids.insert(child.as_str());
            }
        }
    }
    ids
}

fn cell_text(value: &Value) -> Result<String, TokenDocumentError> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number.to_string()),
        Value::Bool(flag) => Ok(if *flag { "true" } else { "false" }.into()),
        _ => Err(err("table cell is not text")),
    }
}

fn pointer<'a>(data: &'a Map<String, Value>, path: &str) -> Result<&'a Value, TokenDocumentError> {
    if !path.starts_with('/') || path.len() < 2 {
        return Err(err(format!("data path {path} is not a pointer")));
    }
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    if segments.is_empty() || segments.iter().any(|segment| !is_ident(segment)) {
        return Err(err(format!("data path {path} is not a pointer")));
    }
    let mut value = data
        .get(segments[0])
        .ok_or_else(|| err(format!("missing data {path}")))?;
    for segment in segments.iter().skip(1) {
        let Value::Object(map) = value else {
            return Err(err(format!("missing data {path}")));
        };
        value = map
            .get(*segment)
            .ok_or_else(|| err(format!("missing data {path}")))?;
    }
    Ok(value)
}

fn instance_json(instance: &SurfaceInstance) -> Value {
    let mut map = Map::new();
    map.insert("id".into(), Value::String(instance.id.clone()));
    map.insert("kind".into(), Value::String(instance.kind.clone()));
    if let Some(component) = &instance.component {
        map.insert("component".into(), Value::String(component.clone()));
    }
    if let Some(variant) = &instance.variant {
        map.insert("variant".into(), Value::String(variant.clone()));
    }
    if let Some(text) = &instance.text {
        map.insert("text".into(), Value::String(text.clone()));
    }
    if let Some(name) = &instance.name {
        map.insert("name".into(), Value::String(name.clone()));
    }
    if !instance.children.is_empty() {
        map.insert(
            "children".into(),
            Value::Array(
                instance
                    .children
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
    }
    if !instance.columns.is_empty() {
        map.insert(
            "columns".into(),
            Value::Array(
                instance
                    .columns
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
    }
    if let Some(rows) = &instance.rows {
        map.insert("rows".into(), Value::String(rows.clone()));
    }
    if !instance.tokens.is_empty() {
        map.insert(
            "tokens".into(),
            Value::Array(instance.tokens.iter().map(binding_json).collect()),
        );
    }
    Value::Object(map)
}

fn binding_json(binding: &TokenBinding) -> Value {
    let mut map = Map::new();
    map.insert("property".into(), Value::String(binding.property.clone()));
    map.insert("token".into(), Value::String(binding.token.clone()));
    Value::Object(map)
}

fn library_value(library: &ComponentLibrary) -> Value {
    serde_json::from_str(library.to_json().trim()).expect("component library is JSON")
}

fn read_catalog(value: &Value) -> Result<(), TokenDocumentError> {
    let list = value
        .as_array()
        .ok_or_else(|| err("catalog is not a list"))?;
    let mut names = Vec::new();
    for item in list {
        let name = item
            .as_str()
            .ok_or_else(|| err("catalog kind is not text"))?;
        if !CATALOG.contains(&name) {
            return Err(err(format!("unknown kind {name}")));
        }
        names.push(name);
    }
    if names != CATALOG {
        return Err(err(
            "catalog must be text, button, stack, table, input, and checkbox",
        ));
    }
    Ok(())
}

fn read_instances(value: &Value) -> Result<Vec<SurfaceInstance>, TokenDocumentError> {
    let list = value
        .as_array()
        .ok_or_else(|| err("instances are not a list"))?;
    list.iter().map(read_instance).collect()
}

fn read_instance(value: &Value) -> Result<SurfaceInstance, TokenDocumentError> {
    let map = require_object(value, "instance")?;
    reject_unknown(
        map,
        &[
            "id",
            "kind",
            "component",
            "variant",
            "text",
            "name",
            "children",
            "columns",
            "rows",
            "tokens",
        ],
        "instance",
    )?;
    let id = require_string(
        map.get("id").ok_or_else(|| err("instance id is missing"))?,
        "instance id",
    )?;
    let kind = require_string(
        map.get("kind")
            .ok_or_else(|| err("instance kind is missing"))?,
        "instance kind",
    )?;
    let mut instance = SurfaceInstance::new(id, kind);
    if let Some(component) = map.get("component") {
        instance.component = Some(require_string(component, "component")?);
    }
    if let Some(variant) = map.get("variant") {
        instance.variant = Some(require_string(variant, "variant")?);
    }
    if let Some(text) = map.get("text") {
        instance.text = Some(require_string(text, "text")?);
    }
    if let Some(name) = map.get("name") {
        instance.name = Some(require_string(name, "name")?);
    }
    if let Some(children) = map.get("children") {
        instance.children = read_strings(children, "children")?;
    }
    if let Some(columns) = map.get("columns") {
        instance.columns = read_strings(columns, "columns")?;
    }
    if let Some(rows) = map.get("rows") {
        instance.rows = Some(require_string(rows, "rows")?);
    }
    if let Some(tokens) = map.get("tokens") {
        instance.tokens = read_tokens(tokens)?;
    }
    Ok(instance)
}

fn read_tokens(value: &Value) -> Result<Vec<TokenBinding>, TokenDocumentError> {
    let list = value
        .as_array()
        .ok_or_else(|| err("tokens are not a list"))?;
    list.iter()
        .map(|item| {
            let map = require_object(item, "token")?;
            reject_unknown(map, &["property", "token"], "token")?;
            Ok(TokenBinding {
                property: require_string(
                    map.get("property")
                        .ok_or_else(|| err("token property is missing"))?,
                    "token property",
                )?,
                token: require_string(
                    map.get("token")
                        .ok_or_else(|| err("token name is missing"))?,
                    "token name",
                )?,
            })
        })
        .collect()
}

fn read_strings(value: &Value, label: &str) -> Result<Vec<String>, TokenDocumentError> {
    let list = value
        .as_array()
        .ok_or_else(|| err(format!("{label} are not a list")))?;
    list.iter()
        .map(|item| require_string(item, label))
        .collect()
}

fn sort_object(map: Map<String, Value>) -> Map<String, Value> {
    let mut pairs: Vec<_> = map.into_iter().collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Map::new();
    for (key, value) in pairs {
        out.insert(key, sort_value(value));
    }
    out
}

fn sort_value(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(sort_object(map)),
        Value::Array(items) => Value::Array(items.into_iter().map(sort_value).collect()),
        other => other,
    }
}

fn require_object<'a>(
    value: &'a Value,
    label: &str,
) -> Result<&'a Map<String, Value>, TokenDocumentError> {
    value
        .as_object()
        .ok_or_else(|| err(format!("{label} is not an object")))
}

fn require_string(value: &Value, label: &str) -> Result<String, TokenDocumentError> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| err(format!("{label} is not text")))
}

fn reject_unknown(
    map: &Map<String, Value>,
    allowed: &[&str],
    label: &str,
) -> Result<(), TokenDocumentError> {
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(err(format!("{label} has unknown field {key}")));
        }
    }
    Ok(())
}

fn require_ident(name: &str, label: &str) -> Result<(), TokenDocumentError> {
    if !is_ident(name) || name.contains("--") {
        return Err(err(format!("{label} name {name} is not a css identifier")));
    }
    Ok(())
}

fn is_ident(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ComponentDef, ComponentLibrary, TokenBinding, TokenDocument};

    fn library() -> ComponentLibrary {
        let tokens = TokenDocument::from_dtcg(
            r##"{"color":{"primary":{"$type":"color","$value":"#112233"},"quiet":{"$type":"color","$value":"#445566"}},"spacing":{"pad":{"$type":"dimension","$value":"8px"}}}"##,
        )
        .expect("tokens");
        ComponentLibrary {
            tokens,
            components: vec![ComponentDef {
                name: "button".into(),
                bindings: vec![TokenBinding {
                    property: "background".into(),
                    token: "color.primary".into(),
                }],
                variants: vec![],
            }],
        }
    }

    fn binding(property: &str, token: &str) -> TokenBinding {
        TokenBinding {
            property: property.into(),
            token: token.into(),
        }
    }

    fn rows(items: &[(&str, &str)]) -> Map<String, Value> {
        let mut data = Map::new();
        data.insert(
            "rows".into(),
            Value::Array(
                items
                    .iter()
                    .map(|(name, count)| {
                        let mut row = Map::new();
                        row.insert("count".into(), Value::String((*count).into()));
                        row.insert("name".into(), Value::String((*name).into()));
                        Value::Object(row)
                    })
                    .collect(),
            ),
        );
        data
    }

    fn sample() -> SurfaceDocument {
        let mut label = SurfaceInstance::new("label", "text");
        label.text = Some("Surface".into());
        label.tokens = vec![binding("color", "color.primary")];
        let mut action = SurfaceInstance::new("action", "button");
        action.component = Some("button".into());
        action.text = Some("Open".into());
        action.tokens = vec![binding("background", "color.primary")];
        let mut grid = SurfaceInstance::new("grid", "table");
        grid.columns = vec!["name".into(), "count".into()];
        grid.rows = Some("/rows".into());
        grid.tokens = vec![binding("color", "color.primary")];
        let mut field = SurfaceInstance::new("field", "input");
        field.name = Some("query".into());
        let mut mark = SurfaceInstance::new("mark", "checkbox");
        mark.name = Some("ready".into());
        let mut root = SurfaceInstance::new("root", "stack");
        root.children = vec![
            "label".into(),
            "action".into(),
            "field".into(),
            "mark".into(),
            "grid".into(),
        ];
        root.tokens = vec![binding("gap", "spacing.pad")];
        let mut data = rows(&[("brass", "1"), ("quiet", "2")]);
        data.insert("query".into(), Value::String("brass".into()));
        data.insert("ready".into(), Value::Bool(true));
        SurfaceDocument::new(
            "floor",
            library(),
            vec![root, label, action, field, mark, grid],
            data,
        )
        .expect("sample surface")
    }

    fn patched_rows() -> Map<String, Value> {
        rows(&[("brass", "4"), ("quiet", "1"), ("pad", "8")])
    }

    fn run(ops: Vec<SurfaceOp>) -> String {
        let mut surface = Surface::default();
        for op in ops {
            surface.apply(op).expect("op");
        }
        surface.document().expect("document").to_json()
    }

    #[test]
    fn the_same_operations_yield_the_same_document() {
        let ops = || {
            vec![
                SurfaceOp::Create(sample()),
                SurfaceOp::UpdateData {
                    id: "floor".into(),
                    data: patched_rows(),
                },
            ]
        };
        let first = run(ops());
        let second = run(ops());
        assert_eq!(first, second);
        let parsed = SurfaceDocument::from_json(&first).expect("round trip");
        assert_eq!(parsed.to_json(), first);
        let mut surface = Surface::default();
        surface.apply(SurfaceOp::Create(sample())).unwrap();
        let before = surface.document().unwrap().clone();
        surface
            .apply(SurfaceOp::UpdateData {
                id: "floor".into(),
                data: patched_rows(),
            })
            .unwrap();
        let after = surface.document().unwrap();
        assert_eq!(after.instances.len(), before.instances.len());
        assert_eq!(after.id, before.id);
        assert_ne!(after.data, before.data);
        let html = after.compile_html().unwrap();
        assert_eq!(html, after.compile_html().unwrap());
        assert!(html.contains("var(--lux-color--primary)"), "{html}");
        assert!(html.contains("var(--lux-spacing--pad)"), "{html}");
        assert!(html.contains("<td>brass</td>"), "{html}");
        assert!(html.contains("<td>4</td>"), "{html}");
        assert!(html.contains("type=\"text\""), "{html}");
        assert!(html.contains("value=\"brass\""), "{html}");
        assert!(html.contains("type=\"checkbox\""), "{html}");
        assert!(html.contains(" checked"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<iframe"), "{html}");
    }

    #[test]
    fn a_second_data_update_patches_the_input_and_the_checkbox() {
        let mut surface = Surface::default();
        surface.apply(SurfaceOp::Create(sample())).unwrap();
        let before = surface.document().unwrap().clone();
        let mut wrong = Map::new();
        wrong.insert("query".into(), Value::from(1));
        let error = surface
            .update_data("floor", wrong)
            .expect_err("input number");
        assert!(
            error.to_string().contains("input query is not a string"),
            "{error}"
        );
        assert_eq!(surface.document().unwrap(), &before);

        let mut wrong_box = Map::new();
        wrong_box.insert("ready".into(), Value::String("yes".into()));
        let error = surface
            .update_data("floor", wrong_box)
            .expect_err("checkbox string");
        assert!(
            error
                .to_string()
                .contains("checkbox ready is not a boolean"),
            "{error}"
        );
        assert_eq!(surface.document().unwrap(), &before);

        let mut data = Map::new();
        data.insert("query".into(), Value::String("quiet".into()));
        data.insert("ready".into(), Value::Bool(false));
        surface
            .apply(SurfaceOp::UpdateData {
                id: "floor".into(),
                data,
            })
            .unwrap();
        let html = surface.document().unwrap().compile_html().unwrap();
        assert!(html.contains("value=\"quiet\""), "{html}");
        assert!(!html.contains(" checked"), "{html}");
        assert!(html.contains(">Open</button>"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<iframe"), "{html}");

        let mut marked = SurfaceInstance::new("field", "input");
        marked.name = Some("query".into());
        let mut data = Map::new();
        data.insert(
            "query".into(),
            Value::String("<iframe src=\"x\"></iframe><script>alert(1)</script>".into()),
        );
        data.insert("ready".into(), Value::Bool(true));
        let document = SurfaceDocument::new("floor", library(), vec![marked], data).unwrap();
        let html = document.compile_html().unwrap();
        assert!(html.contains("&lt;iframe"), "{html}");
        assert!(html.contains("&lt;script"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<iframe"), "{html}");
    }

    #[test]
    fn a_second_component_update_patches_the_same_surface() {
        let mut surface = Surface::default();
        surface.apply(SurfaceOp::Create(sample())).unwrap();
        let mut action = surface
            .document()
            .unwrap()
            .instances
            .iter()
            .find(|item| item.id == "action")
            .unwrap()
            .clone();
        action.text = Some("Patched".into());
        surface
            .apply(SurfaceOp::UpdateComponents {
                id: "floor".into(),
                instances: vec![action],
            })
            .unwrap();
        let html = surface.document().unwrap().compile_html().unwrap();
        assert!(html.contains(">Patched</button>"), "{html}");
        assert!(html.contains("<td>brass</td>"), "{html}");
        surface.delete("floor").unwrap();
        assert!(surface.document().is_none());
    }

    #[test]
    fn unknown_kinds_and_missing_tokens_are_errors() {
        let mut bad = sample();
        bad.instances[0].kind = "iframe".into();
        let error = SurfaceDocument::new(bad.id, bad.library, bad.instances, bad.data)
            .expect_err("iframe kind");
        assert!(error.to_string().contains("unknown kind iframe"), "{error}");

        let mut script = SurfaceInstance::new("body", "script");
        script.text = Some("alert(1)".into());
        let error = SurfaceDocument::new("floor", library(), vec![script], Map::new())
            .expect_err("script kind");
        assert!(error.to_string().contains("unknown kind script"), "{error}");

        let mut html_kind = SurfaceInstance::new("body", "html");
        html_kind.text = Some("<b>raw</b>".into());
        let error = SurfaceDocument::new("floor", library(), vec![html_kind], Map::new())
            .expect_err("html kind");
        assert!(error.to_string().contains("unknown kind html"), "{error}");

        let mut text = SurfaceInstance::new("label", "text");
        text.text = Some("<iframe src=\"x\"></iframe>".into());
        text.tokens = vec![binding("color", "color.missing")];
        let error = SurfaceDocument::new("floor", library(), vec![text], Map::new())
            .expect_err("missing token");
        assert!(
            error.to_string().contains("missing token color.missing"),
            "{error}"
        );

        let mut marked = SurfaceInstance::new("label", "text");
        marked.text = Some("<iframe src=\"x\"></iframe><script>alert(1)</script>".into());
        marked.tokens = vec![binding("color", "color.primary")];
        let document = SurfaceDocument::new("floor", library(), vec![marked], Map::new()).unwrap();
        let html = document.compile_html().unwrap();
        assert!(html.contains("&lt;iframe"), "{html}");
        assert!(html.contains("&lt;script"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("<iframe"), "{html}");
    }

    #[test]
    fn a_table_is_bounded_text() {
        let mut wide = SurfaceInstance::new("grid", "table");
        wide.columns = (0..13).map(|index| format!("c{index}")).collect();
        wide.rows = Some("/rows".into());
        let error = SurfaceDocument::new("floor", library(), vec![wide], rows(&[("a", "1")]))
            .expect_err("wide table");
        assert!(error.to_string().contains("13 columns"), "{error}");

        let mut grid = SurfaceInstance::new("grid", "table");
        grid.columns = vec!["name".into()];
        grid.rows = Some("/rows".into());
        let mut data = Map::new();
        data.insert(
            "rows".into(),
            Value::Array(
                (0..201)
                    .map(|index| {
                        let mut row = Map::new();
                        row.insert("name".into(), Value::String(index.to_string()));
                        Value::Object(row)
                    })
                    .collect(),
            ),
        );
        let error = SurfaceDocument::new("floor", library(), vec![grid], data)
            .expect_err("tall table");
        assert!(error.to_string().contains("201 rows"), "{error}");
    }
}
