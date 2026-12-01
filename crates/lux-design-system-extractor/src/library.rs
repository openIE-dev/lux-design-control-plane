//! Components, variants, and a library on top of [`TokenDocument`](crate::TokenDocument).
//!
//! A component binds each property to a token name (`color.primary`). It stores
//! that name, not the token's value. A variant remaps one of those names to
//! another token. The remap is one step: a binding that already uses the
//! replacement is left alone.
//!
//! A [`ComponentLibrary`] is the token document plus components in document
//! order. [`ComponentLibrary::to_json`] / [`ComponentLibrary::from_json`] keep
//! that order. [`ComponentLibrary::compile_css`] writes the token CSS, then one
//! rule per component and variant. Those rules cite custom properties
//! (`var(--lux-color--primary)`). [`ComponentLibrary::resolve`] returns the
//! concrete values, which change when the cited token changes. A name that is
//! not in the document is an error.
//!
//! Property slots are `background`, `color`, `border-color` (color tokens),
//! `padding`, `gap` (spacing), `radius`, `shadow`, and `typography`.

use crate::token_document::{TokenDocument, TokenDocumentError, css_ident};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

fn err(message: impl Into<String>) -> TokenDocumentError {
    TokenDocumentError(message.into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenBinding {
    pub property: String,
    pub token: String,
}

/// Remaps every binding that cites `token` onto `replacement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenOverride {
    pub token: String,
    pub replacement: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantDef {
    pub name: String,
    pub overrides: Vec<TokenOverride>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentDef {
    pub name: String,
    pub bindings: Vec<TokenBinding>,
    pub variants: Vec<VariantDef>,
}

/// Token document plus an ordered component list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComponentLibrary {
    pub tokens: TokenDocument,
    pub components: Vec<ComponentDef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProperty {
    pub property: String,
    /// Token name after a variant remap. The component still stores the authored name.
    pub token: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedComponent {
    pub name: String,
    pub variant: Option<String>,
    pub properties: Vec<ResolvedProperty>,
}

#[derive(Debug)]
enum ResolvedValue {
    Text(String),
    Typography {
        family: String,
        weight: u32,
        size: String,
        line_height: String,
    },
}

impl ResolvedValue {
    fn display(&self) -> String {
        match self {
            Self::Text(value) => value.clone(),
            Self::Typography {
                family,
                weight,
                size,
                line_height,
            } => format!(
                "font-family: {family}; font-weight: {weight}; font-size: {size}; line-height: {line_height}"
            ),
        }
    }
}

impl ComponentLibrary {
    /// Pretty JSON. Component order is the vector order. A second write of a
    /// parsed library matches the first.
    pub fn to_json(&self) -> String {
        let mut root = Map::new();
        root.insert("tokens".into(), tokens_to_value(&self.tokens));
        root.insert(
            "components".into(),
            Value::Array(self.components.iter().map(component_json).collect()),
        );
        let mut json = serde_json::to_string_pretty(&Value::Object(root))
            .expect("component library is JSON-safe");
        json.push('\n');
        json
    }

    /// Read library JSON. Token objects use the DTCG reader. References are
    /// checked against the tokens in the same file.
    pub fn from_json(json: &str) -> Result<Self, TokenDocumentError> {
        let root: Value = serde_json::from_str(json)
            .map_err(|e| err(format!("component library is not JSON: {e}")))?;
        let root = require_object(&root, "component library")?;
        reject_unknown(root, &["tokens", "components"], "component library")?;
        let tokens = match root.get("tokens") {
            None => TokenDocument::default(),
            Some(value) => {
                let raw = serde_json::to_string(value)
                    .map_err(|e| err(format!("token document is not JSON: {e}")))?;
                TokenDocument::from_dtcg(&raw)?
            }
        };
        let components = match root.get("components") {
            None => Vec::new(),
            Some(value) => read_components(value)?,
        };
        let library = Self { tokens, components };
        library.check()?;
        Ok(library)
    }

    /// Token custom properties, then one class per component and variant.
    /// Variant classes list every property with the remapped token.
    pub fn compile_css(&self) -> Result<String, TokenDocumentError> {
        self.check()?;
        let mut css = self.tokens.compile_css()?;
        if self.components.is_empty() {
            return Ok(css);
        }
        css.push('\n');
        for component in &self.components {
            css.push_str(&self.rule(&component.name, None)?);
            for variant in &component.variants {
                css.push_str(&self.rule(&component.name, Some(&variant.name))?);
            }
        }
        Ok(css)
    }

    /// Concrete values for `component`, or for one of its variants.
    pub fn resolve(
        &self,
        component: &str,
        variant: Option<&str>,
    ) -> Result<ResolvedComponent, TokenDocumentError> {
        self.check()?;
        self.resolve_checked(component, variant)
    }

    /// Confirm `bindings` cite tokens this library already holds.
    /// An empty list is valid. A missing token is an error.
    pub fn cite(&self, bindings: &[TokenBinding]) -> Result<(), TokenDocumentError> {
        if bindings.is_empty() {
            return Ok(());
        }
        let mut probe = self.clone();
        probe
            .components
            .retain(|component| component.name != "cite");
        probe.components.push(ComponentDef {
            name: "cite".into(),
            bindings: bindings.to_vec(),
            variants: Vec::new(),
        });
        probe.resolve("cite", None).map(|_| ())
    }

    fn rule(&self, component: &str, variant: Option<&str>) -> Result<String, TokenDocumentError> {
        let resolved = self.resolve_checked(component, variant)?;
        let mut lines = Vec::new();
        for property in &resolved.properties {
            let name = reference_name(&property.token)?;
            lines.extend(var_lines(&property.property, name)?);
        }
        Ok(write_rule(&class_name(component, variant), &lines))
    }

    fn resolve_checked(
        &self,
        component_name: &str,
        variant: Option<&str>,
    ) -> Result<ResolvedComponent, TokenDocumentError> {
        let Some(component) = self
            .components
            .iter()
            .find(|item| item.name == component_name)
        else {
            return Err(err(format!("unknown component {component_name}")));
        };
        let variant_def = match variant {
            None => None,
            Some(name) => Some(
                component
                    .variants
                    .iter()
                    .find(|item| item.name == name)
                    .ok_or_else(|| err(format!("unknown variant {name} on {component_name}")))?,
            ),
        };
        let mut properties = Vec::new();
        for binding in &component.bindings {
            let token = effective_token(variant_def, &binding.token).to_string();
            let group = property_group(&binding.property)?;
            let value = lookup(&self.tokens, &token, group, &binding.property)?;
            properties.push(ResolvedProperty {
                property: binding.property.clone(),
                token,
                value: value.display(),
            });
        }
        Ok(ResolvedComponent {
            name: component_name.to_string(),
            variant: variant.map(str::to_string),
            properties,
        })
    }

    fn check(&self) -> Result<(), TokenDocumentError> {
        let mut names = BTreeSet::new();
        for component in &self.components {
            require_ident(&component.name, "component")?;
            if !names.insert(component.name.clone()) {
                return Err(err(format!("duplicate component {}", component.name)));
            }
            self.check_component(component)?;
        }
        Ok(())
    }

    fn check_component(&self, component: &ComponentDef) -> Result<(), TokenDocumentError> {
        let mut properties = BTreeSet::new();
        for binding in &component.bindings {
            if !properties.insert(binding.property.clone()) {
                return Err(err(format!(
                    "duplicate property {} on {}",
                    binding.property, component.name
                )));
            }
            let group = property_group(&binding.property)?;
            let _ = lookup(&self.tokens, &binding.token, group, &binding.property)?;
        }
        let mut variants = BTreeSet::new();
        for variant in &component.variants {
            require_ident(&variant.name, "variant")?;
            if !variants.insert(variant.name.clone()) {
                return Err(err(format!(
                    "duplicate variant {} on {}",
                    variant.name, component.name
                )));
            }
            let mut overridden = BTreeSet::new();
            for over in &variant.overrides {
                if !overridden.insert(over.token.clone()) {
                    return Err(err(format!(
                        "variant {} overrides {} twice",
                        variant.name, over.token
                    )));
                }
                let Some(binding) = component
                    .bindings
                    .iter()
                    .find(|item| item.token == over.token)
                else {
                    return Err(err(format!(
                        "variant {} overrides {}, which {} does not reference",
                        variant.name, over.token, component.name
                    )));
                };
                let group = property_group(&binding.property)?;
                let _ = lookup(&self.tokens, &over.replacement, group, &binding.property)?;
            }
        }
        Ok(())
    }
}

fn effective_token<'a>(variant: Option<&'a VariantDef>, authored: &'a str) -> &'a str {
    let Some(variant) = variant else {
        return authored;
    };
    variant
        .overrides
        .iter()
        .find(|over| over.token == authored)
        .map(|over| over.replacement.as_str())
        .unwrap_or(authored)
}

fn property_group(property: &str) -> Result<&'static str, TokenDocumentError> {
    match property {
        "background" | "color" | "border-color" => Ok("color"),
        "padding" | "gap" => Ok("spacing"),
        "radius" => Ok("radius"),
        "shadow" => Ok("shadow"),
        "typography" => Ok("typography"),
        _ => Err(err(format!("unknown property {property}"))),
    }
}

fn split_reference(raw: &str) -> Result<(&str, &str), TokenDocumentError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(err("missing token"));
    }
    if raw.starts_with('{') {
        return Err(err("token aliases are not resolved"));
    }
    if raw.contains('#') || raw.contains('(') {
        return Err(err(format!("token reference {raw} is a raw value")));
    }
    let Some((group, name)) = raw.split_once('.') else {
        return Err(err(format!("missing token {raw}")));
    };
    if name.is_empty()
        || !matches!(
            group,
            "color" | "typography" | "spacing" | "radius" | "shadow"
        )
    {
        return Err(err(format!("missing token {raw}")));
    }
    Ok((group, name))
}

fn reference_name(reference: &str) -> Result<&str, TokenDocumentError> {
    Ok(split_reference(reference)?.1)
}

fn lookup(
    tokens: &TokenDocument,
    reference: &str,
    expected_group: &str,
    property: &str,
) -> Result<ResolvedValue, TokenDocumentError> {
    let (group, name) = split_reference(reference)?;
    if group != expected_group {
        return Err(err(format!(
            "{property} expects a {expected_group} token, {reference} is {group}"
        )));
    }
    let missing = || err(format!("missing token {reference}"));
    match group {
        "color" => tokens
            .color
            .iter()
            .find(|token| token.name == name)
            .map(|token| ResolvedValue::Text(token.value.clone()))
            .ok_or_else(missing),
        "spacing" => dimension(&tokens.spacing, name, reference),
        "radius" => dimension(&tokens.radius, name, reference),
        "shadow" => tokens
            .shadow
            .iter()
            .find(|token| token.name == name)
            .map(|token| {
                ResolvedValue::Text(format!(
                    "{} {} {} {} {}",
                    token.offset_x, token.offset_y, token.blur, token.spread, token.color
                ))
            })
            .ok_or_else(missing),
        "typography" => tokens
            .typography
            .iter()
            .find(|token| token.name == name)
            .map(|token| ResolvedValue::Typography {
                family: token.font_family.clone(),
                weight: token.font_weight,
                size: token.font_size.clone(),
                line_height: token.line_height.clone(),
            })
            .ok_or_else(missing),
        _ => Err(missing()),
    }
}

fn dimension(
    tokens: &[crate::token_document::DimensionTokenDef],
    name: &str,
    reference: &str,
) -> Result<ResolvedValue, TokenDocumentError> {
    tokens
        .iter()
        .find(|token| token.name == name)
        .map(|token| ResolvedValue::Text(token.value.clone()))
        .ok_or_else(|| err(format!("missing token {reference}")))
}

fn var_lines(slot: &str, token_name: &str) -> Result<Vec<String>, TokenDocumentError> {
    let ident = css_ident(token_name)?;
    let pairs: &[(&str, &str)] = match slot {
        "background" => &[("background-color", "color")],
        "color" => &[("color", "color")],
        "border-color" => &[("border-color", "color")],
        "padding" => &[("padding", "spacing")],
        "gap" => &[("gap", "spacing")],
        "radius" => &[("border-radius", "radius")],
        "shadow" => &[("box-shadow", "shadow")],
        "typography" => &[
            ("font-family", "font-family"),
            ("font-weight", "font-weight"),
            ("font-size", "font-size"),
            ("line-height", "font-line-height"),
        ],
        _ => return Err(err(format!("unknown property {slot}"))),
    };
    Ok(pairs
        .iter()
        .map(|(property, prefix)| format!("{property}: var(--lux-{prefix}--{ident})"))
        .collect())
}

fn class_name(component: &str, variant: Option<&str>) -> String {
    match variant {
        Some(variant) => format!("lux-component--{component}--{variant}"),
        None => format!("lux-component--{component}"),
    }
}

pub(crate) fn component_class(component: &str, variant: Option<&str>) -> String {
    class_name(component, variant)
}

/// CSS declarations that cite `reference` through the custom property for `slot`.
pub(crate) fn declaration_lines(
    slot: &str,
    reference: &str,
) -> Result<Vec<String>, TokenDocumentError> {
    let name = reference_name(reference)?;
    let expected = property_group(slot)?;
    let (group, _) = split_reference(reference)?;
    if group != expected {
        return Err(err(format!(
            "{slot} expects a {expected} token, {reference} is {group}"
        )));
    }
    var_lines(slot, name)
}

fn write_rule(class: &str, lines: &[String]) -> String {
    let mut out = format!(".{class} {{\n");
    for line in lines {
        out.push_str("  ");
        out.push_str(line);
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

fn require_ident(name: &str, kind: &str) -> Result<(), TokenDocumentError> {
    if name.is_empty() {
        return Err(err(format!("{kind} name is empty")));
    }
    if !is_css_ident(name) || name.contains("--") {
        return Err(err(format!("{kind} name {name} is not a css identifier")));
    }
    Ok(())
}

fn is_css_ident(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

fn tokens_to_value(tokens: &TokenDocument) -> Value {
    serde_json::from_str(&tokens.to_dtcg()).expect("token document json")
}

fn component_json(component: &ComponentDef) -> Value {
    let mut map = Map::new();
    map.insert("name".into(), Value::String(component.name.clone()));
    map.insert(
        "bindings".into(),
        Value::Array(component.bindings.iter().map(binding_json).collect()),
    );
    map.insert(
        "variants".into(),
        Value::Array(component.variants.iter().map(variant_json).collect()),
    );
    Value::Object(map)
}

fn binding_json(binding: &TokenBinding) -> Value {
    let mut map = Map::new();
    map.insert("property".into(), Value::String(binding.property.clone()));
    map.insert("token".into(), Value::String(binding.token.clone()));
    Value::Object(map)
}

fn variant_json(variant: &VariantDef) -> Value {
    let mut map = Map::new();
    map.insert("name".into(), Value::String(variant.name.clone()));
    map.insert(
        "overrides".into(),
        Value::Array(variant.overrides.iter().map(override_json).collect()),
    );
    Value::Object(map)
}

fn override_json(over: &TokenOverride) -> Value {
    let mut map = Map::new();
    map.insert("token".into(), Value::String(over.token.clone()));
    map.insert(
        "replacement".into(),
        Value::String(over.replacement.clone()),
    );
    Value::Object(map)
}

fn require_object<'a>(
    value: &'a Value,
    what: &str,
) -> Result<&'a Map<String, Value>, TokenDocumentError> {
    value
        .as_object()
        .ok_or_else(|| err(format!("{what} must be an object")))
}

fn reject_unknown(
    map: &Map<String, Value>,
    allowed: &[&str],
    what: &str,
) -> Result<(), TokenDocumentError> {
    for key in map.keys() {
        if key.starts_with('$') || allowed.contains(&key.as_str()) {
            continue;
        }
        return Err(err(format!("{what} has unknown key {key}")));
    }
    Ok(())
}

fn require_string(
    map: &Map<String, Value>,
    key: &str,
    what: &str,
) -> Result<String, TokenDocumentError> {
    match map.get(key) {
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value.trim().to_string()),
        Some(_) => Err(err(format!("{what} {key} must be a string"))),
        None => Err(err(format!("{what} is missing {key}"))),
    }
}

fn read_components(value: &Value) -> Result<Vec<ComponentDef>, TokenDocumentError> {
    let Some(items) = value.as_array() else {
        return Err(err("components must be an array"));
    };
    items.iter().map(read_component).collect()
}

fn read_component(value: &Value) -> Result<ComponentDef, TokenDocumentError> {
    let map = require_object(value, "component")?;
    reject_unknown(map, &["name", "bindings", "variants"], "component")?;
    let name = require_string(map, "name", "component")?;
    let bindings = match map.get("bindings") {
        None => Vec::new(),
        Some(value) => read_bindings(&name, value)?,
    };
    let variants = match map.get("variants") {
        None => Vec::new(),
        Some(value) => read_variants(&name, value)?,
    };
    Ok(ComponentDef {
        name,
        bindings,
        variants,
    })
}

fn read_bindings(component: &str, value: &Value) -> Result<Vec<TokenBinding>, TokenDocumentError> {
    let Some(items) = value.as_array() else {
        return Err(err(format!("{component} bindings must be an array")));
    };
    items
        .iter()
        .map(|item| read_binding(component, item))
        .collect()
}

fn read_binding(component: &str, value: &Value) -> Result<TokenBinding, TokenDocumentError> {
    let map = require_object(value, &format!("{component} binding"))?;
    reject_unknown(map, &["property", "token"], &format!("{component} binding"))?;
    Ok(TokenBinding {
        property: require_string(map, "property", &format!("{component} binding"))?,
        token: require_string(map, "token", &format!("{component} binding"))?,
    })
}

fn read_variants(component: &str, value: &Value) -> Result<Vec<VariantDef>, TokenDocumentError> {
    let Some(items) = value.as_array() else {
        return Err(err(format!("{component} variants must be an array")));
    };
    items
        .iter()
        .map(|item| read_variant(component, item))
        .collect()
}

fn read_variant(component: &str, value: &Value) -> Result<VariantDef, TokenDocumentError> {
    let map = require_object(value, &format!("{component} variant"))?;
    reject_unknown(map, &["name", "overrides"], &format!("{component} variant"))?;
    let name = require_string(map, "name", &format!("{component} variant"))?;
    let overrides = match map.get("overrides") {
        None => Vec::new(),
        Some(value) => read_overrides(component, &name, value)?,
    };
    Ok(VariantDef { name, overrides })
}

fn read_overrides(
    component: &str,
    variant: &str,
    value: &Value,
) -> Result<Vec<TokenOverride>, TokenDocumentError> {
    let Some(items) = value.as_array() else {
        return Err(err(format!(
            "{component} variant {variant} overrides must be an array"
        )));
    };
    items
        .iter()
        .map(|item| read_override(component, variant, item))
        .collect()
}

fn read_override(
    component: &str,
    variant: &str,
    value: &Value,
) -> Result<TokenOverride, TokenDocumentError> {
    let what = format!("{component} variant {variant}");
    let map = require_object(value, &what)?;
    reject_unknown(map, &["token", "replacement"], &what)?;
    Ok(TokenOverride {
        token: require_string(map, "token", &what)?,
        replacement: require_string(map, "replacement", &what)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn sample_tokens() -> TokenDocument {
        TokenDocument::from_dtcg(
            r##"{
              "color": {
                "primary": { "$type": "color", "$value": "#112233" },
                "danger": { "$type": "color", "$value": "#cc0000" },
                "surface": { "$type": "color", "$value": "#ffffff" }
              },
              "typography": {
                "label": {
                  "$type": "typography",
                  "$value": {
                    "fontFamily": "Inter",
                    "fontWeight": 600,
                    "fontSize": "14px",
                    "lineHeight": 1.5
                  }
                }
              },
              "spacing": {
                "pad": { "$type": "dimension", "$value": "8px" }
              },
              "radius": {
                "control": { "$type": "dimension", "$value": "4px" }
              },
              "shadow": {
                "rest": {
                  "$type": "shadow",
                  "$value": {
                    "offsetX": "0px",
                    "offsetY": "2px",
                    "blur": "8px",
                    "spread": "0px",
                    "color": "#00000022"
                  }
                }
              }
            }"##,
        )
        .expect("sample tokens")
    }

    fn binding(property: &str, token: &str) -> TokenBinding {
        TokenBinding {
            property: property.into(),
            token: token.into(),
        }
    }

    fn sample_library() -> ComponentLibrary {
        ComponentLibrary {
            tokens: sample_tokens(),
            components: vec![
                ComponentDef {
                    name: "card".into(),
                    bindings: vec![
                        binding("background", "color.surface"),
                        binding("shadow", "shadow.rest"),
                    ],
                    variants: vec![],
                },
                ComponentDef {
                    name: "button".into(),
                    bindings: vec![
                        binding("background", "color.primary"),
                        binding("border-color", "color.danger"),
                        binding("color", "color.surface"),
                        binding("padding", "spacing.pad"),
                        binding("radius", "radius.control"),
                        binding("typography", "typography.label"),
                    ],
                    variants: vec![
                        VariantDef {
                            name: "quiet".into(),
                            overrides: vec![TokenOverride {
                                token: "color.primary".into(),
                                replacement: "color.surface".into(),
                            }],
                        },
                        VariantDef {
                            name: "destructive".into(),
                            overrides: vec![
                                TokenOverride {
                                    token: "color.primary".into(),
                                    replacement: "color.danger".into(),
                                },
                                TokenOverride {
                                    token: "color.danger".into(),
                                    replacement: "color.surface".into(),
                                },
                            ],
                        },
                    ],
                },
            ],
        }
    }

    fn property<'a>(resolved: &'a ResolvedComponent, name: &str) -> &'a ResolvedProperty {
        resolved
            .properties
            .iter()
            .find(|item| item.property == name)
            .unwrap_or_else(|| panic!("missing {name}"))
    }

    fn rule<'a>(css: &'a str, class: &str) -> &'a str {
        let marker = format!(".{class} {{");
        let start = css
            .find(&marker)
            .unwrap_or_else(|| panic!("missing {class}"));
        let rest = &css[start..];
        let end = rest
            .find("\n}")
            .unwrap_or_else(|| panic!("unclosed {class}"));
        &rest[..end + 2]
    }

    #[test]
    fn library_json_round_trips_components_in_order() {
        let lib = sample_library();
        let json = lib.to_json();
        let parsed = ComponentLibrary::from_json(&json).expect("library json parses");
        assert_eq!(parsed.components[0].name, "card");
        assert_eq!(parsed.components[1].name, "button");
        assert_eq!(parsed.components[1].variants[0].name, "quiet");
        assert_eq!(parsed.components[1].variants[1].name, "destructive");
        assert_eq!(
            parsed.components[1].variants[1].overrides[0].token,
            "color.primary"
        );
        assert_eq!(
            parsed.components[1].variants[1].overrides[0].replacement,
            "color.danger"
        );
        assert_eq!(
            parsed.components[1].variants[1].overrides[1].token,
            "color.danger"
        );
        assert_eq!(parsed, lib);
        assert_eq!(parsed.to_json(), json);

        let value: Value = serde_json::from_str(&json).expect("library json");
        let components = value.get("components").expect("components").to_string();
        assert!(!components.contains('#'));
        assert!(components.contains("color.primary"));
        assert!(components.contains("shadow.rest"));
    }

    #[test]
    fn resolved_values_follow_the_token_they_name() {
        let mut lib = sample_library();
        let button = lib.resolve("button", None).expect("button resolves");
        assert_eq!(property(&button, "background").token, "color.primary");
        assert_eq!(property(&button, "background").value, "#112233");
        assert_eq!(property(&button, "padding").token, "spacing.pad");
        assert_eq!(property(&button, "padding").value, "8px");
        assert_eq!(property(&button, "radius").value, "4px");
        assert_eq!(
            property(&button, "typography").value,
            "font-family: Inter; font-weight: 600; font-size: 14px; line-height: 1.5"
        );
        let card = lib.resolve("card", None).expect("card resolves");
        assert_eq!(property(&card, "shadow").value, "0px 2px 8px 0px #00000022");

        lib.tokens
            .color
            .iter_mut()
            .find(|token| token.name == "primary")
            .expect("primary")
            .value = "#abcdef".into();
        lib.tokens
            .typography
            .iter_mut()
            .find(|token| token.name == "label")
            .expect("label")
            .font_family = "Source Serif".into();

        let button = lib.resolve("button", None).expect("edited button resolves");
        assert_eq!(property(&button, "background").token, "color.primary");
        assert_eq!(property(&button, "background").value, "#abcdef");
        assert!(
            property(&button, "typography")
                .value
                .contains("Source Serif")
        );
        assert_eq!(
            lib.components[1].bindings[0].token, "color.primary",
            "the component keeps the token name"
        );

        let destructive = lib
            .resolve("button", Some("destructive"))
            .expect("destructive still cites danger");
        assert_eq!(property(&destructive, "background").token, "color.danger");
        assert_eq!(property(&destructive, "background").value, "#cc0000");

        let css = lib.compile_css().expect("edited library compiles");
        assert!(css.contains("--lux-color--primary: #abcdef;"));
        assert!(css.contains("--lux-font-family--label: Source Serif;"));
        assert!(!css.contains("#112233"));
        let base = rule(&css, "lux-component--button");
        assert!(base.contains("background-color: var(--lux-color--primary)"));
        assert!(!base.contains("#abcdef"));
    }

    #[test]
    fn variant_overrides_a_named_token_without_chaining() {
        let lib = sample_library();
        let quiet = lib
            .resolve("button", Some("quiet"))
            .expect("quiet resolves");
        assert_eq!(property(&quiet, "background").token, "color.surface");
        assert_eq!(property(&quiet, "background").value, "#ffffff");
        assert_eq!(property(&quiet, "border-color").token, "color.danger");
        assert_eq!(property(&quiet, "padding").value, "8px");

        let destructive = lib
            .resolve("button", Some("destructive"))
            .expect("destructive resolves");
        assert_eq!(property(&destructive, "background").token, "color.danger");
        assert_eq!(property(&destructive, "background").value, "#cc0000");
        assert_eq!(
            property(&destructive, "border-color").token,
            "color.surface"
        );
        assert_eq!(property(&destructive, "border-color").value, "#ffffff");

        let authored = lib
            .components
            .iter()
            .find(|component| component.name == "button")
            .expect("button");
        assert_eq!(authored.bindings[0].token, "color.primary");
        assert_eq!(authored.bindings[1].token, "color.danger");
    }

    #[test]
    fn compile_css_emits_token_properties_and_component_vars() {
        let lib = sample_library();
        let tokens_only = ComponentLibrary {
            tokens: lib.tokens.clone(),
            components: vec![],
        };
        assert_eq!(
            tokens_only.compile_css().expect("tokens compile"),
            lib.tokens.compile_css().expect("token document compiles")
        );

        let css = lib.compile_css().expect("library compiles");
        assert!(css.contains("--lux-color--primary: #112233;"));
        assert!(css.contains("--lux-spacing--pad: 8px;"));
        assert!(css.contains("--lux-radius--control: 4px;"));
        assert!(css.contains("--lux-shadow--rest: 0px 2px 8px 0px #00000022;"));
        let back = TokenDocument::from_compiled_css(&css).expect("compiled css parses");
        assert_eq!(back, lib.tokens);

        let base = rule(&css, "lux-component--button");
        assert!(base.contains("background-color: var(--lux-color--primary)"));
        assert!(base.contains("padding: var(--lux-spacing--pad)"));
        assert!(base.contains("border-radius: var(--lux-radius--control)"));
        assert!(base.contains("font-family: var(--lux-font-family--label)"));
        assert!(!base.contains("#112233"));

        let card = rule(&css, "lux-component--card");
        assert!(card.contains("box-shadow: var(--lux-shadow--rest)"));

        let destructive = rule(&css, "lux-component--button--destructive");
        assert!(destructive.contains("background-color: var(--lux-color--danger)"));
        assert!(destructive.contains("border-color: var(--lux-color--surface)"));
        assert!(!destructive.contains("var(--lux-color--primary)"));
    }

    #[test]
    fn refuses_missing_raw_and_mistyped_token_references() {
        let missing = r##"{
          "tokens": { "color": { "primary": { "$type": "color", "$value": "#112233" } } },
          "components": [{
            "name": "button",
            "bindings": [{ "property": "background", "token": "color.missing" }]
          }]
        }"##;
        assert!(
            ComponentLibrary::from_json(missing)
                .unwrap_err()
                .0
                .contains("missing token color.missing")
        );

        let mut lib = sample_library();
        lib.components[1].bindings[0].token = "#112233".into();
        assert!(
            lib.resolve("button", None)
                .unwrap_err()
                .0
                .contains("raw value")
        );
        assert!(lib.compile_css().unwrap_err().0.contains("raw value"));

        lib.components[1].bindings[0].token = "{color.primary}".into();
        assert!(
            lib.resolve("button", None)
                .unwrap_err()
                .0
                .contains("aliases")
        );

        lib.components[1].bindings[0].token = "color.primary".into();
        lib.components[1].variants[1].overrides[0].replacement = "color.missing".into();
        assert!(
            lib.resolve("button", Some("destructive"))
                .unwrap_err()
                .0
                .contains("missing token color.missing")
        );

        lib.components[1].variants[1].overrides[0].replacement = "color.danger".into();
        lib.components[1].bindings[3].token = "color.primary".into();
        let message = lib.resolve("button", None).unwrap_err().0;
        assert!(message.contains("padding expects a spacing token"));
        assert!(message.contains("color.primary is color"));
    }

    #[test]
    fn refuses_unknown_components_variants_and_duplicates() {
        let lib = sample_library();
        assert!(
            lib.resolve("missing", None)
                .unwrap_err()
                .0
                .contains("unknown component missing")
        );
        assert!(
            lib.resolve("card", Some("quiet"))
                .unwrap_err()
                .0
                .contains("unknown variant quiet on card")
        );

        let duplicate = r##"{
          "tokens": { "color": { "primary": { "$type": "color", "$value": "#112233" } } },
          "components": [
            { "name": "button", "bindings": [{ "property": "background", "token": "color.primary" }] },
            { "name": "button", "bindings": [{ "property": "color", "token": "color.primary" }] }
          ]
        }"##;
        assert!(
            ComponentLibrary::from_json(duplicate)
                .unwrap_err()
                .0
                .contains("duplicate component button")
        );
    }
}
