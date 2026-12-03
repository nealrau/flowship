//! A small JSON Schema (2020-12) validator for the subset the tool catalogue
//! uses: type, properties, required, additionalProperties, items, enum,
//! minimum, maximum, minLength, maxLength, minItems, maxItems. Annotations
//! (title, description, default) are ignored. `check` rejects every other
//! keyword, so the catalogue cannot use a rule this validator would skip.

use serde_json::{Map, Value};

const KEYWORDS: &[&str] = &[
    "type",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "enum",
    "minimum",
    "maximum",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "title",
    "description",
    "default",
];

const TYPES: &[&str] = &[
    "object", "array", "string", "number", "integer", "boolean", "null",
];

/// Checks that a schema is well formed and uses only supported keywords.
pub fn check(schema: &Value) -> Result<(), String> {
    check_at(schema, "schema")
}

fn check_at(schema: &Value, path: &str) -> Result<(), String> {
    let obj = schema
        .as_object()
        .ok_or_else(|| format!("{path} is not an object"))?;
    for k in obj.keys() {
        if !KEYWORDS.contains(&k.as_str()) {
            return Err(format!("{path} uses the unsupported keyword {k}"));
        }
    }
    if let Some(t) = obj.get("type") {
        let types = types_of(t)
            .ok_or_else(|| format!("{path}.type is not a type name or a list of them"))?;
        if types.is_empty() || types.iter().any(|t| !TYPES.contains(t)) {
            return Err(format!("{path}.type names an unknown type"));
        }
    }
    let props = match obj.get("properties") {
        None => None,
        Some(Value::Object(p)) => Some(p),
        Some(_) => return Err(format!("{path}.properties is not an object")),
    };
    for (name, sub) in props.into_iter().flatten() {
        check_at(sub, &format!("{path}.properties.{name}"))?;
    }
    if let Some(req) = obj.get("required") {
        let req = req
            .as_array()
            .ok_or_else(|| format!("{path}.required is not an array"))?;
        for r in req {
            let r = r
                .as_str()
                .ok_or_else(|| format!("{path}.required holds a non-string"))?;
            if !props.is_some_and(|p| p.contains_key(r)) {
                return Err(format!(
                    "{path}.required names {r}, which is not a property"
                ));
            }
        }
    }
    match obj.get("additionalProperties") {
        None | Some(Value::Bool(_)) => {}
        Some(sub @ Value::Object(_)) => check_at(sub, &format!("{path}.additionalProperties"))?,
        Some(_) => {
            return Err(format!(
                "{path}.additionalProperties is not a boolean or a schema"
            ));
        }
    }
    if let Some(items) = obj.get("items") {
        check_at(items, &format!("{path}.items"))?;
    }
    if let Some(e) = obj.get("enum")
        && !e.as_array().is_some_and(|a| !a.is_empty())
    {
        return Err(format!("{path}.enum is not a non-empty array"));
    }
    for k in ["minimum", "maximum"] {
        if obj.get(k).is_some_and(|v| !v.is_number()) {
            return Err(format!("{path}.{k} is not a number"));
        }
    }
    for k in ["minLength", "maxLength", "minItems", "maxItems"] {
        if obj.get(k).is_some_and(|v| v.as_u64().is_none()) {
            return Err(format!("{path}.{k} is not a non-negative integer"));
        }
    }
    Ok(())
}

/// Validates a value against a schema. The error names the first problem in
/// words a model can act on, such as `"max_elements" must be at most 1000.`
pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    validate_at(schema, value, "")
}

fn validate_at(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    let Some(obj) = schema.as_object() else {
        return Ok(());
    };
    let name = if path.is_empty() {
        "The arguments".to_string()
    } else {
        format!("\"{path}\"")
    };
    if let Some(types) = obj.get("type").and_then(types_of)
        && !types.iter().any(|t| matches_type(t, value))
    {
        return Err(format!("{name} must be {}.", describe(&types)));
    }
    if let Some(choices) = obj.get("enum").and_then(Value::as_array)
        && !choices.contains(value)
    {
        let list = choices
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!("{name} must be one of {list}."));
    }
    let num = |k: &str| obj.get(k).and_then(Value::as_f64);
    let count = |k: &str| obj.get(k).and_then(Value::as_u64);
    match value {
        Value::String(s) => {
            let n = s.chars().count() as u64;
            if let Some(min) = count("minLength")
                && n < min
            {
                return Err(if min == 1 {
                    format!("{name} must not be empty.")
                } else {
                    format!("{name} must have at least {min} characters.")
                });
            }
            if let Some(max) = count("maxLength")
                && n > max
            {
                return Err(format!("{name} must have at most {max} characters."));
            }
        }
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(0.0);
            if let Some(min) = num("minimum")
                && x < min
            {
                return Err(format!("{name} must be at least {}.", show(min)));
            }
            if let Some(max) = num("maximum")
                && x > max
            {
                return Err(format!("{name} must be at most {}.", show(max)));
            }
        }
        Value::Array(items) => {
            let n = items.len() as u64;
            if let Some(min) = count("minItems")
                && n < min
            {
                return Err(format!("{name} must have at least {min} item(s)."));
            }
            if let Some(max) = count("maxItems")
                && n > max
            {
                return Err(format!("{name} must have at most {max} items."));
            }
            if let Some(item_schema) = obj.get("items") {
                for (i, item) in items.iter().enumerate() {
                    validate_at(item_schema, item, &format!("{path}[{i}]"))?;
                }
            }
        }
        Value::Object(map) => validate_object(obj, map, path)?,
        Value::Bool(_) | Value::Null => {}
    }
    Ok(())
}

fn validate_object(
    schema: &Map<String, Value>,
    map: &Map<String, Value>,
    path: &str,
) -> Result<(), String> {
    let props = schema.get("properties").and_then(Value::as_object);
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for r in required.iter().filter_map(Value::as_str) {
            if !map.contains_key(r) {
                return Err(format!("\"{}\" is required.", join(path, r)));
            }
        }
    }
    for (k, v) in map {
        match props.and_then(|p| p.get(k)) {
            Some(sub) => validate_at(sub, v, &join(path, k))?,
            None => match schema.get("additionalProperties") {
                Some(Value::Bool(false)) => {
                    let known = props
                        .map(|p| p.keys().cloned().collect::<Vec<_>>().join(", "))
                        .unwrap_or_default();
                    return Err(if path.is_empty() {
                        if known.is_empty() {
                            format!("\"{k}\" is not a known argument; this tool takes none.")
                        } else {
                            format!("\"{k}\" is not a known argument. Known arguments: {known}.")
                        }
                    } else {
                        format!("\"{}\" is not a known field.", join(path, k))
                    });
                }
                Some(sub @ Value::Object(_)) => validate_at(sub, v, &join(path, k))?,
                _ => {}
            },
        }
    }
    Ok(())
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

fn types_of(t: &Value) -> Option<Vec<&str>> {
    match t {
        Value::String(s) => Some(vec![s.as_str()]),
        Value::Array(a) => a.iter().map(Value::as_str).collect(),
        _ => None,
    }
}

fn matches_type(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "number" => v.is_number(),
        // 2020-12: an integer is any number with a zero fractional part.
        "integer" => {
            v.is_i64()
                || v.is_u64()
                || v.as_f64()
                    .is_some_and(|x| x.is_finite() && x.fract() == 0.0)
        }
        _ => false,
    }
}

fn describe(types: &[&str]) -> String {
    let words: Vec<String> = types
        .iter()
        .map(|t| match *t {
            "object" => "an object".to_string(),
            "array" => "a list".to_string(),
            "string" => "a string".to_string(),
            "boolean" => "true or false".to_string(),
            "null" => "null".to_string(),
            "number" => "a number".to_string(),
            "integer" => "a whole number".to_string(),
            other => other.to_string(),
        })
        .collect();
    words.join(" or ")
}

fn show(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_the_supported_subset() {
        let s = json!({
            "type": "object",
            "properties": {
                "n": {"type": "integer", "minimum": 1, "maximum": 10},
                "s": {"type": "string", "minLength": 1, "maxLength": 3},
                "e": {"type": "string", "enum": ["a", "b"]},
                "l": {"type": "array", "items": {"type": "string"}, "minItems": 1}
            },
            "required": ["n"],
            "additionalProperties": false
        });
        check(&s).unwrap();
        assert!(validate(&s, &json!({"n": 3})).is_ok());
        assert!(validate(&s, &json!({"n": 3.0})).is_ok());
        assert_eq!(validate(&s, &json!({})).unwrap_err(), "\"n\" is required.");
        assert_eq!(
            validate(&s, &json!({"n": 11})).unwrap_err(),
            "\"n\" must be at most 10."
        );
        assert_eq!(
            validate(&s, &json!({"n": 1.5})).unwrap_err(),
            "\"n\" must be a whole number."
        );
        assert_eq!(
            validate(&s, &json!({"n": 1, "s": ""})).unwrap_err(),
            "\"s\" must not be empty."
        );
        assert!(
            validate(&s, &json!({"n": 1, "e": "c"}))
                .unwrap_err()
                .contains("one of")
        );
        assert!(
            validate(&s, &json!({"n": 1, "l": [1]}))
                .unwrap_err()
                .contains("l[0]")
        );
        assert!(
            validate(&s, &json!({"n": 1, "x": 1}))
                .unwrap_err()
                .contains("not a known argument")
        );
        assert!(
            validate(&s, &json!([]))
                .unwrap_err()
                .contains("must be an object")
        );
        assert!(check(&json!({"type": "object", "oneOf": []})).is_err());
        assert!(check(&json!({"type": "object", "required": ["x"]})).is_err());
        assert!(check(&json!({"type": "thing"})).is_err());
    }
}
