//! Editable design-token document.
//!
//! [`extract_from_files`](crate::token_extractor::extract_from_files) aggregates
//! strings out of scanned source. This module is the document those values
//! become: W3C DTCG JSON (`$type` / `$value`) for color, typography, spacing,
//! radius, and shadow. [`TokenDocument::compile_css`] writes CSS custom
//! properties, and [`TokenDocument::from_compiled_css`] reads that CSS back.
//!
//! Group names are `color`, `typography`, `spacing`, `radius`, and `shadow`.
//! Spacing and radius tokens use `$type: dimension`. A `$description` or any
//! other `$` key is ignored on read. Token aliases (`{path}`) are refused.
//! Nested groups flatten to dotted names (`brand.primary`).

use crate::token_extractor::{ExtractedTokens, ShadowToken};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenDocumentError(pub String);

impl fmt::Display for TokenDocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TokenDocumentError {}

fn err(message: impl Into<String>) -> TokenDocumentError {
    TokenDocumentError(message.into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorTokenDef {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypographyTokenDef {
    pub name: String,
    pub font_family: String,
    pub font_weight: u32,
    pub font_size: String,
    pub line_height: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DimensionTokenDef {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowTokenDef {
    pub name: String,
    pub offset_x: String,
    pub offset_y: String,
    pub blur: String,
    pub spread: String,
    pub color: String,
}

/// The editable token document. Order inside each group is the document order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TokenDocument {
    pub color: Vec<ColorTokenDef>,
    pub typography: Vec<TypographyTokenDef>,
    pub spacing: Vec<DimensionTokenDef>,
    pub radius: Vec<DimensionTokenDef>,
    pub shadow: Vec<ShadowTokenDef>,
}

impl TokenDocument {
    /// Build a document from aggregated scan tokens.
    ///
    /// Names are stable slugs. Ties in usage count break by value, so the
    /// file does not depend on `HashMap` iteration order.
    pub fn from_extracted(tokens: &ExtractedTokens) -> Self {
        let mut colors: Vec<_> = tokens.colors.iter().collect();
        colors.sort_by(|a, b| {
            b.usage_count
                .cmp(&a.usage_count)
                .then_with(|| a.value.cmp(&b.value))
                .then_with(|| a.name.cmp(&b.name))
        });
        let mut used = BTreeSet::new();
        let color = colors
            .into_iter()
            .map(|c| ColorTokenDef {
                name: unique_slug(&mut used, &c.name),
                value: c.value.clone(),
            })
            .collect();

        let mut fonts: Vec<_> = tokens.typography.iter().collect();
        fonts.sort_by(|a, b| {
            b.usage_count.cmp(&a.usage_count).then_with(|| {
                a.font_family
                    .cmp(&b.font_family)
                    .then_with(|| a.size_px.total_cmp(&b.size_px))
            })
        });
        used.clear();
        let typography = fonts
            .into_iter()
            .map(|t| {
                let font_family = declaration_value(&t.font_family);
                TypographyTokenDef {
                    name: unique_slug(&mut used, &font_family),
                    font_family,
                    font_weight: t.weight,
                    font_size: format_px(t.size_px as f64),
                    line_height: format_number(t.line_height as f64),
                }
            })
            .collect();

        let mut spaces: Vec<_> = tokens.spacing.iter().collect();
        spaces.sort_by(|a, b| a.value_px.total_cmp(&b.value_px));
        used.clear();
        let spacing = spaces
            .into_iter()
            .map(|s| DimensionTokenDef {
                name: unique_slug(
                    &mut used,
                    &format!("space-{}", format_number(s.value_px as f64)),
                ),
                value: format_px(s.value_px as f64),
            })
            .collect();

        let mut radii: Vec<_> = tokens.radii.iter().collect();
        radii.sort_by(|a, b| a.value_px.total_cmp(&b.value_px));
        used.clear();
        let radius = radii
            .into_iter()
            .map(|r| DimensionTokenDef {
                name: unique_slug(
                    &mut used,
                    &format!("radius-{}", format_number(r.value_px as f64)),
                ),
                value: format_px(r.value_px as f64),
            })
            .collect();

        let mut shadows: Vec<&ShadowToken> = tokens.shadows.iter().collect();
        shadows.sort_by(|a, b| {
            b.usage_count.cmp(&a.usage_count).then_with(|| {
                a.offset_x
                    .total_cmp(&b.offset_x)
                    .then_with(|| a.offset_y.total_cmp(&b.offset_y))
                    .then_with(|| a.blur.total_cmp(&b.blur))
                    .then_with(|| a.spread.total_cmp(&b.spread))
                    .then_with(|| a.color.cmp(&b.color))
            })
        });
        used.clear();
        let shadow = shadows
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let color = declaration_value(&s.color);
                let color = if color.is_empty() {
                    "transparent".to_string()
                } else {
                    color
                };
                ShadowTokenDef {
                    name: unique_slug(&mut used, &format!("shadow-{}", i + 1)),
                    offset_x: format_px(s.offset_x as f64),
                    offset_y: format_px(s.offset_y as f64),
                    blur: format_px(s.blur as f64),
                    spread: format_px(s.spread as f64),
                    color,
                }
            })
            .collect();

        Self {
            color,
            typography,
            spacing,
            radius,
            shadow,
        }
        .canonical()
    }

    /// Pretty DTCG JSON. Empty groups are omitted. A second write of a parsed
    /// document matches the first.
    pub fn to_dtcg(&self) -> String {
        let mut root = Map::new();
        if !self.color.is_empty() {
            let mut group = Map::new();
            for token in &self.color {
                group.insert(
                    token.name.clone(),
                    json_token("color", Value::String(token.value.clone())),
                );
            }
            root.insert("color".into(), Value::Object(group));
        }
        if !self.typography.is_empty() {
            let mut group = Map::new();
            for token in &self.typography {
                let mut value = Map::new();
                value.insert(
                    "fontFamily".into(),
                    Value::String(token.font_family.clone()),
                );
                value.insert("fontWeight".into(), Value::from(token.font_weight));
                value.insert("fontSize".into(), Value::String(token.font_size.clone()));
                value.insert("lineHeight".into(), line_height_json(&token.line_height));
                group.insert(
                    token.name.clone(),
                    json_token("typography", Value::Object(value)),
                );
            }
            root.insert("typography".into(), Value::Object(group));
        }
        insert_dimensions(&mut root, "spacing", &self.spacing);
        insert_dimensions(&mut root, "radius", &self.radius);
        if !self.shadow.is_empty() {
            let mut group = Map::new();
            for token in &self.shadow {
                let mut value = Map::new();
                value.insert("offsetX".into(), Value::String(token.offset_x.clone()));
                value.insert("offsetY".into(), Value::String(token.offset_y.clone()));
                value.insert("blur".into(), Value::String(token.blur.clone()));
                value.insert("spread".into(), Value::String(token.spread.clone()));
                value.insert("color".into(), Value::String(token.color.clone()));
                group.insert(
                    token.name.clone(),
                    json_token("shadow", Value::Object(value)),
                );
            }
            root.insert("shadow".into(), Value::Object(group));
        }
        let mut json = serde_json::to_string_pretty(&Value::Object(root))
            .expect("token document is JSON-safe");
        json.push('\n');
        json
    }

    /// Read DTCG JSON. Unknown groups and `$description` are ignored.
    pub fn from_dtcg(json: &str) -> Result<Self, TokenDocumentError> {
        let root: Value = serde_json::from_str(json)
            .map_err(|e| err(format!("token document is not JSON: {e}")))?;
        let Some(root) = root.as_object() else {
            return Err(err("token document must be a JSON object"));
        };

        let color = read_group(root, "color", "color")?
            .into_iter()
            .map(|(name, token)| {
                let value = token
                    .get("$value")
                    .ok_or_else(|| err(format!("color.{name} is missing $value")))?;
                Ok(ColorTokenDef {
                    name,
                    value: parse_color(value)?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;

        let typography = read_group(root, "typography", "typography")?
            .into_iter()
            .map(|(name, token)| parse_typography(&name, token))
            .collect::<Result<Vec<_>, _>>()?;

        let spacing = read_dimensions(root, "spacing")?;
        let radius = read_dimensions(root, "radius")?;

        let shadow = read_group(root, "shadow", "shadow")?
            .into_iter()
            .map(|(name, token)| parse_shadow(&name, token))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            color,
            typography,
            spacing,
            radius,
            shadow,
        }
        .canonical())
    }

    /// CSS custom properties plus concrete rules the source scanner can see
    /// (`color`, `font-family`, `padding`, `border-radius`, `box-shadow`).
    pub fn compile_css(&self) -> Result<String, TokenDocumentError> {
        let mut css = String::from(":root {\n");
        let mut classes = String::new();
        for token in &self.color {
            let name = css_ident(&token.name)?;
            reject_unsafe(&token.value, &format!("color.{name}"))?;
            css.push_str(&format!("  --lux-color--{name}: {};\n", token.value));
            classes.push_str(&format!(
                ".lux-color--{name} {{\n  color: {};\n}}\n",
                token.value
            ));
        }
        for token in &self.typography {
            let name = css_ident(&token.name)?;
            reject_unsafe(&token.font_family, &format!("typography.{name}"))?;
            reject_unsafe(&token.font_size, &format!("typography.{name}"))?;
            reject_unsafe(&token.line_height, &format!("typography.{name}"))?;
            css.push_str(&format!(
                "  --lux-font-family--{name}: {};\n  --lux-font-weight--{name}: {};\n  --lux-font-size--{name}: {};\n  --lux-font-line-height--{name}: {};\n",
                token.font_family, token.font_weight, token.font_size, token.line_height
            ));
            classes.push_str(&format!(
                ".lux-type--{name} {{\n  font-family: {};\n  font-weight: {};\n  font-size: {};\n  line-height: {};\n}}\n",
                token.font_family, token.font_weight, token.font_size, token.line_height
            ));
        }
        for token in &self.spacing {
            let name = css_ident(&token.name)?;
            reject_unsafe(&token.value, &format!("spacing.{name}"))?;
            css.push_str(&format!("  --lux-spacing--{name}: {};\n", token.value));
            classes.push_str(&format!(
                ".lux-space--{name} {{\n  padding: {};\n}}\n",
                token.value
            ));
        }
        for token in &self.radius {
            let name = css_ident(&token.name)?;
            reject_unsafe(&token.value, &format!("radius.{name}"))?;
            css.push_str(&format!("  --lux-radius--{name}: {};\n", token.value));
            classes.push_str(&format!(
                ".lux-radius--{name} {{\n  border-radius: {};\n}}\n",
                token.value
            ));
        }
        for token in &self.shadow {
            let name = css_ident(&token.name)?;
            let value = format!(
                "{} {} {} {} {}",
                token.offset_x, token.offset_y, token.blur, token.spread, token.color
            );
            reject_unsafe(&value, &format!("shadow.{name}"))?;
            css.push_str(&format!("  --lux-shadow--{name}: {value};\n"));
            classes.push_str(&format!(
                ".lux-shadow--{name} {{\n  box-shadow: {value};\n}}\n"
            ));
        }
        css.push_str("}\n");
        if !classes.is_empty() {
            css.push('\n');
            css.push_str(&classes);
        }
        Ok(css)
    }

    /// Inverse of [`TokenDocument::compile_css`]. Names come back as the CSS
    /// identifiers (slugs). Design values match the document that was compiled
    /// when those names were already slugs.
    pub fn from_compiled_css(css: &str) -> Result<Self, TokenDocumentError> {
        let mut color = Vec::new();
        let mut type_parts: Vec<(String, TypeParts)> = Vec::new();
        let mut spacing = Vec::new();
        let mut radius = Vec::new();
        let mut shadow = Vec::new();

        for (prop, value) in custom_properties(css)? {
            if let Some(name) = prop.strip_prefix("--lux-color--") {
                push_unique_name(&color, name, &prop)?;
                color.push(ColorTokenDef {
                    name: name.to_string(),
                    value: value.clone(),
                });
            } else if let Some(name) = prop.strip_prefix("--lux-font-family--") {
                type_part(&mut type_parts, name)?.family = Some(value);
            } else if let Some(name) = prop.strip_prefix("--lux-font-weight--") {
                type_part(&mut type_parts, name)?.weight = Some(parse_weight_str(&value)?);
            } else if let Some(name) = prop.strip_prefix("--lux-font-size--") {
                type_part(&mut type_parts, name)?.size = Some(canonical_dimension(&value)?);
            } else if let Some(name) = prop.strip_prefix("--lux-font-line-height--") {
                type_part(&mut type_parts, name)?.line_height =
                    Some(canonical_line_height_str(&value)?);
            } else if let Some(name) = prop.strip_prefix("--lux-spacing--") {
                push_unique_name(&spacing, name, &prop)?;
                spacing.push(DimensionTokenDef {
                    name: name.to_string(),
                    value: canonical_dimension(&value)?,
                });
            } else if let Some(name) = prop.strip_prefix("--lux-radius--") {
                push_unique_name(&radius, name, &prop)?;
                radius.push(DimensionTokenDef {
                    name: name.to_string(),
                    value: canonical_dimension(&value)?,
                });
            } else if let Some(name) = prop.strip_prefix("--lux-shadow--") {
                push_unique_name(&shadow, name, &prop)?;
                let (offset_x, offset_y, blur, spread, color) = parse_shadow_css(&value)?;
                shadow.push(ShadowTokenDef {
                    name: name.to_string(),
                    offset_x,
                    offset_y,
                    blur,
                    spread,
                    color,
                });
            } else if prop.starts_with("--lux-") {
                return Err(err(format!("unknown token property {prop}")));
            }
        }

        let typography = type_parts
            .into_iter()
            .map(|(name, parts)| {
                Ok(TypographyTokenDef {
                    font_family: parts
                        .family
                        .ok_or_else(|| err(format!("typography.{name} is missing font-family")))?,
                    font_weight: parts
                        .weight
                        .ok_or_else(|| err(format!("typography.{name} is missing font-weight")))?,
                    font_size: parts
                        .size
                        .ok_or_else(|| err(format!("typography.{name} is missing font-size")))?,
                    line_height: parts
                        .line_height
                        .ok_or_else(|| err(format!("typography.{name} is missing line-height")))?,
                    name,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            color,
            typography,
            spacing,
            radius,
            shadow,
        }
        .canonical())
    }

    /// `serde_json` object keys are ordered by name. Sort design values so a
    /// document built from a scan, from JSON, and from compiled CSS compares
    /// equal without depending on that map.
    fn canonical(mut self) -> Self {
        self.color.sort_by(|a, b| a.name.cmp(&b.name));
        self.typography.sort_by(|a, b| a.name.cmp(&b.name));
        self.spacing.sort_by(|a, b| {
            dimension_rank(&a.value)
                .cmp(&dimension_rank(&b.value))
                .then(a.name.cmp(&b.name))
        });
        self.radius.sort_by(|a, b| {
            dimension_rank(&a.value)
                .cmp(&dimension_rank(&b.value))
                .then(a.name.cmp(&b.name))
        });
        self.shadow.sort_by(|a, b| a.name.cmp(&b.name));
        self
    }
}

#[derive(Default)]
struct TypeParts {
    family: Option<String>,
    weight: Option<u32>,
    size: Option<String>,
    line_height: Option<String>,
}

fn type_part<'a>(
    parts: &'a mut Vec<(String, TypeParts)>,
    name: &str,
) -> Result<&'a mut TypeParts, TokenDocumentError> {
    if name.is_empty() || !is_css_ident(name) {
        return Err(err(format!("invalid typography token name {name}")));
    }
    if let Some(index) = parts.iter().position(|(n, _)| n == name) {
        return Ok(&mut parts[index].1);
    }
    parts.push((name.to_string(), TypeParts::default()));
    Ok(&mut parts.last_mut().expect("just pushed").1)
}

fn push_unique_name<T>(existing: &[T], name: &str, prop: &str) -> Result<(), TokenDocumentError>
where
    T: Named,
{
    if name.is_empty() || !is_css_ident(name) {
        return Err(err(format!("invalid token name in {prop}")));
    }
    if existing.iter().any(|item| item.token_name() == name) {
        return Err(err(format!("duplicate token property {prop}")));
    }
    Ok(())
}

trait Named {
    fn token_name(&self) -> &str;
}

impl Named for ColorTokenDef {
    fn token_name(&self) -> &str {
        &self.name
    }
}

impl Named for DimensionTokenDef {
    fn token_name(&self) -> &str {
        &self.name
    }
}

impl Named for ShadowTokenDef {
    fn token_name(&self) -> &str {
        &self.name
    }
}

fn json_token(ty: &str, value: Value) -> Value {
    let mut token = Map::new();
    token.insert("$type".into(), Value::String(ty.to_string()));
    token.insert("$value".into(), value);
    Value::Object(token)
}

fn line_height_json(line_height: &str) -> Value {
    if line_height.ends_with("px") {
        Value::String(line_height.to_string())
    } else if let Ok(n) = line_height.parse::<f64>() {
        serde_json::Number::from_f64(n)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(line_height.to_string()))
    } else {
        Value::String(line_height.to_string())
    }
}

fn insert_dimensions(
    root: &mut Map<String, Value>,
    group_name: &str,
    tokens: &[DimensionTokenDef],
) {
    if tokens.is_empty() {
        return;
    }
    let mut group = Map::new();
    for token in tokens {
        group.insert(
            token.name.clone(),
            json_token("dimension", Value::String(token.value.clone())),
        );
    }
    root.insert(group_name.to_string(), Value::Object(group));
}

fn read_dimensions(
    root: &Map<String, Value>,
    group_name: &str,
) -> Result<Vec<DimensionTokenDef>, TokenDocumentError> {
    read_group(root, group_name, "dimension")?
        .into_iter()
        .map(|(name, token)| {
            let value = token
                .get("$value")
                .ok_or_else(|| err(format!("{group_name}.{name} is missing $value")))?;
            Ok(DimensionTokenDef {
                name,
                value: parse_dimension_value(value)?,
            })
        })
        .collect()
}

fn read_group<'a>(
    root: &'a Map<String, Value>,
    group_name: &str,
    expected: &str,
) -> Result<Vec<(String, &'a Value)>, TokenDocumentError> {
    let Some(node) = root.get(group_name) else {
        return Ok(Vec::new());
    };
    let Some(map) = node.as_object() else {
        return Err(err(format!("{group_name} must be an object")));
    };
    let mut found = Vec::new();
    walk_group(map, "", None, expected, &mut found)?;
    Ok(found)
}

fn walk_group<'a>(
    node: &'a Map<String, Value>,
    prefix: &str,
    inherited_type: Option<&str>,
    expected: &str,
    found: &mut Vec<(String, &'a Value)>,
) -> Result<(), TokenDocumentError> {
    let group_type = node.get("$type").and_then(Value::as_str).or(inherited_type);
    for (key, value) in node {
        if key.starts_with('$') {
            continue;
        }
        let name = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let Some(obj) = value.as_object() else {
            return Err(err(format!("token {name} must be an object")));
        };
        if obj.contains_key("$value") {
            let ty = obj
                .get("$type")
                .and_then(Value::as_str)
                .or(group_type)
                .ok_or_else(|| err(format!("token {name} is missing $type")))?;
            if ty != expected {
                return Err(err(format!(
                    "token {name} has $type {ty}, expected {expected}"
                )));
            }
            if found.iter().any(|(existing, _)| existing == &name) {
                return Err(err(format!("duplicate token {name}")));
            }
            found.push((name, value));
        } else {
            walk_group(obj, &name, group_type, expected, found)?;
        }
    }
    Ok(())
}

fn parse_color(value: &Value) -> Result<String, TokenDocumentError> {
    match value {
        Value::String(raw) => {
            let raw = raw.trim();
            if raw.is_empty() {
                Err(err("color is empty"))
            } else if raw.starts_with('{') {
                Err(err("token aliases are not resolved"))
            } else {
                Ok(raw.to_string())
            }
        }
        Value::Object(map) => {
            let Some(hex) = map.get("hex").and_then(Value::as_str) else {
                return Err(err("color object must include hex"));
            };
            let hex = hex.trim();
            if hex.is_empty() {
                Err(err("color hex is empty"))
            } else {
                Ok(hex.to_string())
            }
        }
        _ => Err(err("color $value must be a string or an object with hex")),
    }
}

fn parse_typography(name: &str, token: &Value) -> Result<TypographyTokenDef, TokenDocumentError> {
    let value = token
        .get("$value")
        .ok_or_else(|| err(format!("typography.{name} is missing $value")))?;
    let Some(obj) = value.as_object() else {
        return Err(err(format!("typography.{name} $value must be an object")));
    };
    let family = obj
        .get("fontFamily")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| err(format!("typography.{name} is missing fontFamily")))?;
    if family.starts_with('{') {
        return Err(err("token aliases are not resolved"));
    }
    let weight = obj
        .get("fontWeight")
        .ok_or_else(|| err(format!("typography.{name} is missing fontWeight")))?;
    let size = obj
        .get("fontSize")
        .ok_or_else(|| err(format!("typography.{name} is missing fontSize")))?;
    let line_height = obj
        .get("lineHeight")
        .ok_or_else(|| err(format!("typography.{name} is missing lineHeight")))?;
    Ok(TypographyTokenDef {
        name: name.to_string(),
        font_family: family.to_string(),
        font_weight: parse_weight_value(weight)?,
        font_size: parse_dimension_value(size)?,
        line_height: parse_line_height_value(line_height)?,
    })
}

fn parse_shadow(name: &str, token: &Value) -> Result<ShadowTokenDef, TokenDocumentError> {
    let value = token
        .get("$value")
        .ok_or_else(|| err(format!("shadow.{name} is missing $value")))?;
    if value.is_array() {
        return Err(err(format!(
            "shadow.{name} lists more than one shadow; keep one shadow per token"
        )));
    }
    let Some(obj) = value.as_object() else {
        return Err(err(format!("shadow.{name} $value must be an object")));
    };
    let color = match obj.get("color") {
        Some(Value::String(raw)) => {
            let raw = raw.trim();
            if raw.is_empty() {
                return Err(err(format!("shadow.{name} color is empty")));
            }
            if raw.starts_with('{') {
                return Err(err("token aliases are not resolved"));
            }
            raw.to_string()
        }
        Some(other) => parse_color(other)?,
        None => return Err(err(format!("shadow.{name} is missing color"))),
    };
    Ok(ShadowTokenDef {
        name: name.to_string(),
        offset_x: shadow_dim(obj, name, "offsetX")?,
        offset_y: shadow_dim(obj, name, "offsetY")?,
        blur: shadow_dim(obj, name, "blur")?,
        spread: shadow_dim(obj, name, "spread")?,
        color,
    })
}

fn shadow_dim(
    obj: &Map<String, Value>,
    name: &str,
    field: &str,
) -> Result<String, TokenDocumentError> {
    let Some(value) = obj.get(field) else {
        return Err(err(format!("shadow.{name} is missing {field}")));
    };
    parse_dimension_value(value)
}

fn parse_dimension_value(value: &Value) -> Result<String, TokenDocumentError> {
    match value {
        Value::String(raw) => {
            if raw.trim().starts_with('{') {
                return Err(err("token aliases are not resolved"));
            }
            canonical_dimension(raw)
        }
        Value::Number(n) => {
            let n = n
                .as_f64()
                .ok_or_else(|| err(format!("dimension {n} is not a finite number")))?;
            Ok(format_px(n))
        }
        _ => Err(err("dimension must be a string or a number")),
    }
}

fn parse_line_height_value(value: &Value) -> Result<String, TokenDocumentError> {
    match value {
        Value::Number(n) => {
            let n = n
                .as_f64()
                .ok_or_else(|| err("lineHeight is not a finite number"))?;
            Ok(format_number(n))
        }
        Value::String(raw) => canonical_line_height_str(raw),
        _ => Err(err("lineHeight must be a number or a string")),
    }
}

fn canonical_line_height_str(raw: &str) -> Result<String, TokenDocumentError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(err("lineHeight is empty"));
    }
    if raw.starts_with('{') {
        return Err(err("token aliases are not resolved"));
    }
    let lower = raw.to_ascii_lowercase();
    if lower.ends_with("px") || lower.ends_with("rem") {
        return canonical_dimension(raw);
    }
    let n: f64 = raw
        .parse()
        .map_err(|_| err(format!("lineHeight {raw} is not a number")))?;
    if !n.is_finite() {
        return Err(err("lineHeight is not finite"));
    }
    Ok(format_number(n))
}

fn canonical_dimension(raw: &str) -> Result<String, TokenDocumentError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(err("dimension is empty"));
    }
    let (sign, rest) = if let Some(rest) = raw.strip_prefix('-') {
        (-1.0, rest.trim_start())
    } else {
        (1.0, raw)
    };
    let lower = rest.to_ascii_lowercase();
    let (num, unit) = if let Some(n) = lower.strip_suffix("px") {
        (n.trim(), "px")
    } else if let Some(n) = lower.strip_suffix("rem") {
        (n.trim(), "rem")
    } else {
        (lower.as_str(), "px")
    };
    if num.is_empty() {
        return Err(err(format!("dimension {raw} has no number")));
    }
    let n: f64 = num
        .parse()
        .map_err(|_| err(format!("dimension {raw} is not a number")))?;
    if !n.is_finite() {
        return Err(err(format!("dimension {raw} is not finite")));
    }
    let px = if unit == "rem" { n * 16.0 } else { n };
    Ok(format_px(sign * px))
}

fn parse_weight_value(value: &Value) -> Result<u32, TokenDocumentError> {
    match value {
        Value::Number(n) => {
            let n = n
                .as_f64()
                .ok_or_else(|| err("fontWeight is not a finite number"))?;
            weight_from_f64(n)
        }
        Value::String(raw) => parse_weight_str(raw),
        _ => Err(err("fontWeight must be a number or a string")),
    }
}

fn parse_weight_str(raw: &str) -> Result<u32, TokenDocumentError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "normal" => Ok(400),
        "bold" => Ok(700),
        other => {
            let n: f64 = other
                .parse()
                .map_err(|_| err(format!("fontWeight {raw} is not a number")))?;
            weight_from_f64(n)
        }
    }
}

fn weight_from_f64(n: f64) -> Result<u32, TokenDocumentError> {
    if !n.is_finite() || n < 1.0 || n > 1000.0 || (n - n.round()).abs() > 1e-6 {
        return Err(err(format!("fontWeight {n} is not a whole weight")));
    }
    Ok(n.round() as u32)
}

fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if (v - v.round()).abs() < 1e-6 {
        return format!("{}", v.round() as i64);
    }
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn format_px(v: f64) -> String {
    format!("{}px", format_number(v))
}

fn dimension_rank(value: &str) -> i64 {
    value
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(|n| (n * 1000.0).round() as i64)
        .unwrap_or(0)
}

/// The scanner keeps everything after `font-family:` through the end of the
/// line, including `}` when the declaration is not last. The token is the
/// declaration value.
fn declaration_value(raw: &str) -> String {
    let cut = raw.find([';', '{', '}']).unwrap_or(raw.len());
    raw[..cut].trim().to_string()
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "token".to_string()
    } else {
        out
    }
}

fn unique_slug(used: &mut BTreeSet<String>, base: &str) -> String {
    let name = slug(base);
    if used.insert(name.clone()) {
        return name;
    }
    let mut i = 2u32;
    loop {
        let candidate = format!("{name}-{i}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        i += 1;
    }
}

fn is_css_ident(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

pub(crate) fn css_ident(name: &str) -> Result<String, TokenDocumentError> {
    let ident = slug(name);
    if !is_css_ident(&ident) {
        return Err(err(format!("token name {name} is not a css identifier")));
    }
    Ok(ident)
}

fn reject_unsafe(value: &str, path: &str) -> Result<(), TokenDocumentError> {
    if value.is_empty() {
        return Err(err(format!("{path} is empty")));
    }
    if value
        .chars()
        .any(|c| matches!(c, ';' | '{' | '}' | '\n' | '\r'))
    {
        return Err(err(format!("{path} contains a character CSS cannot keep")));
    }
    Ok(())
}

fn custom_properties(css: &str) -> Result<Vec<(String, String)>, TokenDocumentError> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(idx) = rest.find("--lux-") {
        // A component rule cites a token with var(--lux-…). That is not a definition.
        if idx >= 4 && rest.as_bytes().get(idx - 4..idx) == Some(b"var(") {
            rest = &rest[idx + 6..];
            continue;
        }
        let after = &rest[idx..];
        let Some(colon) = after.find(':') else {
            return Err(err("token property is missing a colon"));
        };
        let name = after[..colon].trim();
        if name.contains(|c: char| c.is_whitespace() || c == '{' || c == '}') {
            return Err(err(format!("token property {name} is malformed")));
        }
        let value_part = &after[colon + 1..];
        let Some(end) = value_part.find(';') else {
            return Err(err(format!("token property {name} is missing a semicolon")));
        };
        let value = value_part[..end].trim();
        if value.is_empty() {
            return Err(err(format!("token property {name} has an empty value")));
        }
        out.push((name.to_string(), value.to_string()));
        rest = &value_part[end + 1..];
    }
    Ok(out)
}

fn parse_shadow_css(
    value: &str,
) -> Result<(String, String, String, String, String), TokenDocumentError> {
    let mut rest = value.trim();
    let mut dims = Vec::with_capacity(4);
    for _ in 0..4 {
        let (dim, next) = take_dimension(rest)?;
        dims.push(canonical_dimension(&dim)?);
        rest = next.trim_start();
    }
    if rest.is_empty() {
        return Err(err("shadow is missing a color"));
    }
    if rest.starts_with('{') {
        return Err(err("token aliases are not resolved"));
    }
    Ok((
        dims[0].clone(),
        dims[1].clone(),
        dims[2].clone(),
        dims[3].clone(),
        rest.to_string(),
    ))
}

fn take_dimension(raw: &str) -> Result<(String, &str), TokenDocumentError> {
    let raw = raw.trim_start();
    let mut i = 0;
    let bytes = raw.as_bytes();
    if bytes.first() == Some(&b'-') {
        i += 1;
    }
    let start_digits = i;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
        i += 1;
    }
    if i == start_digits {
        return Err(err(format!("shadow length is missing in {raw}")));
    }
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let lower_tail = raw[i..].to_ascii_lowercase();
    if lower_tail.starts_with("px") {
        i += 2;
    } else if lower_tail.starts_with("rem") {
        i += 3;
    }
    Ok((raw[..i].to_string(), &raw[i..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::CodebaseScanner;
    use crate::token_extractor::{
        ColorToken, RadiusToken, SpacingToken, TypographyToken, extract_from_files,
    };

    fn sample_css() -> &'static str {
        ".a { color: #112233; color: #112233; }\n\
         .b { color: #ffffff; }\n\
         h1 { font-family: Inter; }\n\
         p { font-family: Source Serif; }\n\
         .x { padding: 8px; margin: 16px; }\n\
         .y { border-radius: 4px; }\n\
         .z { box-shadow: 0px 2px 8px 0px #00000022; }\n"
    }

    fn extracted_document() -> TokenDocument {
        let scan = CodebaseScanner::new(vec![]).scan_blob("brand.css", sample_css());
        let tokens = extract_from_files(&[scan]);
        TokenDocument::from_extracted(&tokens)
    }

    #[test]
    fn extracted_css_round_trips_through_dtcg_and_compiled_css() {
        let doc = extracted_document();
        assert!(doc.color.iter().any(|c| c.value == "#112233"));
        assert!(doc.color.iter().any(|c| c.value == "#ffffff"));
        assert!(doc.typography.iter().any(|t| t.font_family == "Inter"));
        assert!(
            doc.typography
                .iter()
                .any(|t| t.font_family == "Source Serif"
                    && t.font_size == "16px"
                    && t.font_weight == 400)
        );
        assert!(doc.spacing.iter().any(|s| s.value == "8px"));
        assert!(doc.spacing.iter().any(|s| s.value == "16px"));
        assert!(doc.radius.iter().any(|r| r.value == "4px"));
        assert!(doc.shadow.iter().any(|s| {
            s.offset_y == "2px" && s.blur == "8px" && s.spread == "0px" && s.color == "#00000022"
        }));

        let json = doc.to_dtcg();
        let parsed = TokenDocument::from_dtcg(&json).expect("dtcg parses");
        assert_eq!(parsed, doc);
        assert_eq!(parsed.to_dtcg(), json);

        let css = doc.compile_css().expect("css compiles");
        let from_css = TokenDocument::from_compiled_css(&css).expect("css parses");
        assert_eq!(from_css, doc);

        let again = CodebaseScanner::new(vec![]).scan_blob("tokens.css", &css);
        let seen = extract_from_files(&[again]);
        assert!(seen.colors.iter().any(|c| c.value == "#112233"));
        assert!(seen.typography.iter().any(|t| t.font_family == "Inter"));
        assert!(seen.spacing.iter().any(|s| s.value_px == 8.0));
        assert!(seen.radii.iter().any(|r| r.value_px == 4.0));
        assert!(
            seen.shadows
                .iter()
                .any(|s| s.blur == 8.0 && s.color == "#00000022")
        );
    }

    #[test]
    fn an_edit_to_the_json_survives_compile() {
        let doc = extracted_document();
        let edited = doc
            .to_dtcg()
            .replace("#112233", "#abcdef")
            .replace("\"8px\"", "\"13px\"");
        let parsed = TokenDocument::from_dtcg(&edited).expect("edited json parses");
        assert!(parsed.color.iter().any(|c| c.value == "#abcdef"));
        assert!(!parsed.color.iter().any(|c| c.value == "#112233"));
        assert!(parsed.spacing.iter().any(|s| s.value == "13px"));
        assert!(!parsed.spacing.iter().any(|s| s.value == "8px"));
        let css = parsed.compile_css().expect("edited document compiles");
        let back = TokenDocument::from_compiled_css(&css).expect("compiled edit parses");
        assert_eq!(back, parsed);
        assert!(css.contains("#abcdef"));
        assert!(css.contains("13px"));
        assert!(!css.contains("#112233"));
    }

    #[test]
    fn hand_authored_dtcg_keeps_nested_groups_description_and_rem() {
        let json = r##"
        {
          "color": {
            "$description": "brand",
            "brand": {
              "primary": { "$type": "color", "$value": { "hex": "#ABCDEF" } }
            }
          },
          "typography": {
            "$type": "typography",
            "body": {
              "$description": "reading text",
              "$value": {
                "fontFamily": "Inter, sans-serif",
                "fontWeight": "bold",
                "fontSize": "1rem",
                "lineHeight": 1.5
              }
            }
          },
          "spacing": {
            "gap": { "$type": "dimension", "$value": "0.5rem" }
          },
          "radius": {
            "card": { "$value": 12, "$type": "dimension" }
          },
          "shadow": {
            "card": {
              "$type": "shadow",
              "$value": {
                "offsetX": "0px",
                "offsetY": "4px",
                "blur": "12px",
                "spread": "0px",
                "color": "rgba(0, 0, 0, 0.08)"
              }
            }
          },
          "motion": {
            "fast": { "$type": "duration", "$value": "120ms" }
          }
        }
        "##;
        let doc = TokenDocument::from_dtcg(json).expect("hand-authored document parses");
        assert_eq!(doc.color.len(), 1);
        assert_eq!(doc.color[0].name, "brand.primary");
        assert_eq!(doc.color[0].value, "#ABCDEF");
        assert_eq!(doc.typography[0].font_family, "Inter, sans-serif");
        assert_eq!(doc.typography[0].font_weight, 700);
        assert_eq!(doc.typography[0].font_size, "16px");
        assert_eq!(doc.typography[0].line_height, "1.5");
        assert_eq!(doc.spacing[0].value, "8px");
        assert_eq!(doc.radius[0].value, "12px");
        assert_eq!(doc.shadow[0].color, "rgba(0, 0, 0, 0.08)");

        let css = doc.compile_css().expect("hand-authored document compiles");
        let back = TokenDocument::from_compiled_css(&css).expect("compiled css parses");
        assert_eq!(back.color[0].name, "brand-primary");
        assert_eq!(back.color[0].value, "#ABCDEF");
        assert_eq!(back.typography[0].font_family, "Inter, sans-serif");
        assert_eq!(back.typography[0].font_weight, 700);
        assert_eq!(back.typography[0].font_size, "16px");
        assert_eq!(back.shadow[0].color, "rgba(0, 0, 0, 0.08)");
        assert_eq!(back.spacing[0].value, "8px");
        assert_eq!(back.radius[0].value, "12px");
    }

    #[test]
    fn refuses_aliases_wrong_types_and_shadow_arrays() {
        let alias = r#"{"color":{"a":{"$type":"color","$value":"{color.b}"}}}"#;
        assert!(
            TokenDocument::from_dtcg(alias)
                .unwrap_err()
                .0
                .contains("aliases")
        );
        let wrong = r#"{"color":{"a":{"$type":"dimension","$value":"4px"}}}"#;
        assert!(
            TokenDocument::from_dtcg(wrong)
                .unwrap_err()
                .0
                .contains("expected color")
        );
        let many = r#"{"shadow":{"a":{"$type":"shadow","$value":[]}}}"#;
        assert!(
            TokenDocument::from_dtcg(many)
                .unwrap_err()
                .0
                .contains("one shadow")
        );
    }

    #[test]
    fn from_extracted_is_deterministic_when_usage_ties() {
        let mut tokens = ExtractedTokens::default();
        tokens.typography.push(TypographyToken {
            font_family: "Zilla".into(),
            weight: 400,
            size_px: 16.0,
            line_height: 1.5,
            usage_count: 1,
        });
        tokens.typography.push(TypographyToken {
            font_family: "Inter".into(),
            weight: 700,
            size_px: 32.0,
            line_height: 1.2,
            usage_count: 1,
        });
        tokens.colors.push(ColorToken {
            name: "color-aaa".into(),
            value: "#aaa".into(),
            usage_count: 1,
            contexts: vec![],
        });
        tokens.spacing.push(SpacingToken {
            value_px: 8.0,
            usage_count: 1,
            contexts: vec![],
        });
        tokens.radii.push(RadiusToken {
            value_px: 8.0,
            usage_count: 1,
        });
        let a = TokenDocument::from_extracted(&tokens);
        let b = TokenDocument::from_extracted(&tokens);
        assert_eq!(a, b);
        assert_eq!(a.typography[0].font_family, "Inter");
        assert_eq!(a.typography[1].font_family, "Zilla");
        assert_eq!(a.spacing[0].name, "space-8");
        assert_eq!(a.radius[0].name, "radius-8");
        assert_ne!(a.spacing[0].name, a.radius[0].name);
    }

    #[test]
    fn var_citations_are_not_token_definitions() {
        let doc = extracted_document();
        let css = doc.compile_css().expect("css compiles");
        let name = &doc.color[0].name;
        let cited = format!("{css}\n.button {{ color: var(--lux-color--{name}); }}\n");
        let from_css = TokenDocument::from_compiled_css(&cited).expect("css parses");
        assert_eq!(from_css, doc);
    }
}
