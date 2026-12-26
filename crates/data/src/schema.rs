//! JSON schemas of all kinds of definitions. The loader finds mistakes with them, and editors use a variant that knows the keys of the loader.

use crate::pack::{Definition, PackInfo};
use crate::problem::{NAME_PATTERN, NAME_RULE};
use crate::{Composition, Map, Mission, Model, Plant, Prop, Style, Surface, Unit, shape};
use schemars::generate::SchemaSettings;
use schemars::JsonSchema;
use serde_json::{Map as Object, Value, json};

const REFERENCE: &str = "#/definitions/";

/// Schema of a definition without anything left out. Editors for TOML support this draft of JSON Schema best.
pub fn complete<T: JsonSchema>() -> Value {
    let mut root = SchemaSettings::draft07().into_generator().into_root_schema_for::<T>().to_value();
    restrict_names(&mut root);
    root.sort_all_objects();
    root
}

/// Requires valid names for the entries of every table that states no rule of its own.
fn restrict_names(schema: &mut Value) {
    match schema {
        Value::Object(o) => {
            if o.get("additionalProperties").is_some_and(Value::is_object) && !o.contains_key("propertyNames") {
                o.insert("propertyNames".into(), json!({ "pattern": NAME_PATTERN, "description": NAME_RULE }));
            }
            o.values_mut().for_each(restrict_names);
        }
        Value::Array(list) => list.iter_mut().for_each(restrict_names),
        _ => {}
    }
}

/// Puts the limits of quantities into the descriptions, because editors do not know the words with which the loader reads them.
fn describe_limits(schema: &mut Value) {
    match schema {
        Value::Object(o) => {
            let limits = ["above", "least", "most", "rising"].map(|key| if o.get(key).is_some_and(Value::is_string) { o.remove(key) } else { None });
            let [above, least, most, rising] = limits.each_ref().map(|l| l.as_ref().and_then(Value::as_str));
            let mut text = o.get("description").and_then(Value::as_str).unwrap_or_default().to_string();
            if above.or(least).or(most).is_some() {
                text += &format!(" Must be {}.", shape::range(above, least, most));
            }
            if let Some(rising) = rising {
                let order = shape::order(rising);
                text += &format!(" {}{}.", order[..1].to_uppercase(), &order[1..]);
            }
            if !text.is_empty() {
                o.insert("description".into(), text.trim_start().into());
            }
            o.values_mut().for_each(describe_limits);
        }
        Value::Array(list) => list.iter_mut().for_each(describe_limits),
        _ => {}
    }
}

/// Definition that a `$ref` points to.
pub fn referred<'a>(root: &'a Value, schema: &Value) -> Option<(&'a str, &'a Value)> {
    let name = schema.get("$ref")?.as_str()?.strip_prefix(REFERENCE)?;
    root["definitions"].as_object()?.get_key_value(name).map(|(k, v)| (k.as_str(), v))
}

/// Schemas that a value may follow, without references, unions and the absent value.
pub fn forms<'a>(root: &'a Value, schema: &'a Value) -> Vec<&'a Value> {
    if let Some((_, schema)) = referred(root, schema) {
        return forms(root, schema);
    }
    let unions = ["allOf", "anyOf", "oneOf"].iter().find_map(|key| schema.get(key)?.as_array());
    match unions {
        Some(list) => list.iter().flat_map(|s| forms(root, s)).collect(),
        None if schema["type"] == "null" => vec![],
        None => vec![schema],
    }
}

/// Every kind with the schema that editors use for its files, in the order of the documentation.
pub fn files() -> Vec<(&'static str, Value)> {
    fn file<T: Definition>() -> (&'static str, Value) {
        (T::KIND, for_editors(T::KIND, complete::<T>()))
    }
    let mut pack = complete::<PackInfo>();
    pack["title"] = "pack".into();
    vec![("pack", pack), file::<Unit>(), file::<Model>(), file::<Prop>(), file::<Plant>(), file::<Surface>(), file::<Style>(), file::<Composition>(), file::<Map>(), file::<Mission>()]
}

/// Adds the keys of the loader. Definitions that build on others may leave out everything that they do not change.
fn for_editors(kind: &str, mut complete: Value) -> Value {
    describe_limits(&mut complete);
    let mut whole = complete.as_object().cloned().unwrap_or_default();
    whole.retain(|key, _| !["$schema", "title", "definitions"].contains(&key.as_str()));
    let mut wanted = vec![];
    let part = partial(&complete, &Value::Object(whole.clone()), &mut wanted);
    let mut properties = part["properties"].as_object().cloned().unwrap_or_default();
    let is_abstract = json!({ "type": "boolean", "default": false, "description": "The definition exists only to be extended." });
    let name = json!({ "type": "string", "pattern": "^[a-z0-9_-]+:[a-z0-9_-]+$" });
    properties.insert("abstract".into(), is_abstract.clone());
    for (key, text) in [("extends", "This definition changes a copy of another one, named as `pack:name`."), ("patch", "The entries of this file change another definition itself, named as `pack:name`.")] {
        let mut property = name.clone();
        property["description"] = text.into();
        properties.insert(key.into(), property);
    }
    whole.entry("properties").or_insert_with(|| json!({}))["abstract"] = is_abstract;

    let mut definitions = complete["definitions"].as_object().cloned().unwrap_or_default();
    while let Some(name) = wanted.pop() {
        let own = part_name(&name);
        if !definitions.contains_key(&own) {
            let part = partial(&complete, &complete["definitions"][&name], &mut wanted);
            definitions.insert(own, part);
        }
    }
    definitions.insert("Complete".into(), Value::Object(whole));
    definitions.insert("Remove".into(), json!({ "type": "object", "description": "Deletes the entry.", "properties": { "remove": { "const": true } }, "required": ["remove"], "additionalProperties": false }));
    let mut document = json!({
        "$schema": complete["$schema"],
        "title": kind,
        "type": "object",
        "properties": properties,
        "additionalProperties": false,
        "if": { "anyOf": [{ "required": ["extends"] }, { "required": ["patch"] }, { "properties": { "abstract": { "const": true } }, "required": ["abstract"] }] },
        "else": { "$ref": format!("{REFERENCE}Complete") },
        "definitions": definitions,
    });
    document.sort_all_objects();
    document
}

fn part_name(name: &str) -> String {
    format!("{name}Changes")
}

/// Schema of changes to a value: tables may lack entries and may remove some. Lists are always given as a whole.
fn partial(root: &Value, schema: &Value, wanted: &mut Vec<String>) -> Value {
    if let Some((name, target)) = referred(root, schema) {
        if !forms(root, target).iter().any(|f| f["type"] == "object") {
            return schema.clone();
        }
        wanted.push(name.to_string());
        return json!({ "$ref": format!("{REFERENCE}{}", part_name(name)) });
    }
    let Value::Object(object) = schema else { return schema.clone() };
    let mut result = Object::new();
    for (key, value) in object {
        match (key.as_str(), value) {
            ("required", _) => {}
            // A change without a tag fits several alternatives.
            ("allOf" | "anyOf" | "oneOf", Value::Array(list)) => {
                let key = if key == "oneOf" { "anyOf" } else { key };
                result.insert(key.into(), list.iter().map(|s| partial(root, s, wanted)).collect());
            }
            ("properties", Value::Object(entries)) => {
                result.insert(key.clone(), Value::Object(entries.iter().map(|(k, v)| (k.clone(), change(root, v, wanted))).collect()));
            }
            ("additionalProperties", Value::Object(_)) => {
                result.insert(key.clone(), change(root, value, wanted));
            }
            _ => {
                result.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(result)
}

/// Schema of an entry that is changed or removed.
fn change(root: &Value, entry: &Value, wanted: &mut Vec<String>) -> Value {
    if entry.get("const").is_some() {
        return entry.clone();
    }
    let mut changed = partial(root, entry, wanted);
    let mut result = Object::new();
    for key in ["description", "default"] {
        if let Some(value) = changed.as_object_mut().and_then(|o| o.remove(key)) {
            result.insert(key.into(), value);
        }
    }
    result.insert("anyOf".into(), json!([changed, { "$ref": format!("{REFERENCE}Remove") }]));
    Value::Object(result)
}
