use crate::model::{
    CanonicalMessage, CanonicalSession, NormalizedMessage, Session, CANONICAL_SCHEMA_VERSION,
};
use crate::store::{load_store, store_key};
use anyhow::{anyhow, Result};
use serde_json::Value;

pub const AGENT_SESSION_SCHEMA_V1: &str =
    include_str!("../docs/schemas/agent-session.v1.schema.json");

pub fn schema_value() -> Value {
    serde_json::from_str(AGENT_SESSION_SCHEMA_V1)
        .expect("embedded agent-session.v1.schema.json must be valid JSON")
}

fn normalize_canonical_role(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "user" | "human" => "user".into(),
        "assistant" | "model" | "gemini" | "ai" | "bot" | "aider" => "assistant".into(),
        "tool" | "function" | "tool_result" => "tool".into(),
        "system" => "system".into(),
        _ => "assistant".into(),
    }
}

pub fn session_to_canonical(
    session: &Session,
    msgs: &[NormalizedMessage],
    turn_range: Option<[usize; 2]>,
) -> CanonicalSession {
    let store = load_store();
    let k = store_key(&session.host, &session.agent, &session.id, session.is_remote);
    let cached = store.get(&k);

    let decisions = cached
        .map(|c| c.decisions.clone())
        .unwrap_or_default();
    let lessons = cached
        .map(|c| c.lessons.clone())
        .unwrap_or_default();

    let canonical_messages: Vec<CanonicalMessage> = if let Some([start, end]) = turn_range {
        let s = start.max(1);
        let e = end.max(s);
        let expected_len = e - s + 1;
        if msgs.len() >= e {
            msgs[s - 1..e]
                .iter()
                .enumerate()
                .map(|(i, m)| CanonicalMessage {
                    turn: s + i,
                    role: normalize_canonical_role(&m.role),
                    mode: m.mode.clone(),
                    text: m.text.clone(),
                    tools: m.tools.clone(),
                })
                .collect()
        } else if msgs.len() == expected_len {
            // Caller already pre-sliced messages to [start, end]
            msgs.iter()
                .enumerate()
                .map(|(i, m)| CanonicalMessage {
                    turn: s + i,
                    role: normalize_canonical_role(&m.role),
                    mode: m.mode.clone(),
                    text: m.text.clone(),
                    tools: m.tools.clone(),
                })
                .collect()
        } else if s <= msgs.len() {
            msgs[s - 1..]
                .iter()
                .enumerate()
                .map(|(i, m)| CanonicalMessage {
                    turn: s + i,
                    role: normalize_canonical_role(&m.role),
                    mode: m.mode.clone(),
                    text: m.text.clone(),
                    tools: m.tools.clone(),
                })
                .collect()
        } else {
            Vec::new()
        }
    } else {
        msgs.iter()
            .enumerate()
            .map(|(i, m)| CanonicalMessage {
                turn: i + 1,
                role: normalize_canonical_role(&m.role),
                mode: m.mode.clone(),
                text: m.text.clone(),
                tools: m.tools.clone(),
            })
            .collect()
    };

    CanonicalSession {
        schema_version: CANONICAL_SCHEMA_VERSION.to_string(),
        id: session.id.clone(),
        agent: session.agent.clone(),
        host: session.host.clone(),
        cwd: session.cwd.clone(),
        model: session.model.clone(),
        status: session.status.clone(),
        raw_title: session.raw_title.clone(),
        summary: session.summary.clone(),
        tags: session.tags.clone(),
        updated_at: session.updated_at.clone(),
        mtime: if session.mtime.is_finite() && session.mtime >= 0.0 {
            session.mtime
        } else {
            0.0
        },
        turn_range,
        touched_files: session.touched_files.clone(),
        used_tools: session.used_tools.clone(),
        decisions,
        lessons,
        env_fingerprint: session.env_fingerprint.clone(),
        lineage: session.lineage.clone(),
        messages: canonical_messages,
    }
}

/// Validate a JSON instance against the embedded Draft 2020-12 JSON Schema subset:
/// `$defs`/`$ref`, single & union `type` arrays, `required`, `properties`,
/// `additionalProperties`, `enum`, `items`, `minItems`, `maxItems`, `minimum`.
pub fn validate_canonical_session(schema: &Value, instance: &Value) -> Result<()> {
    validate_node(schema, schema, instance, "$", 0)
}

fn validate_node(
    root: &Value,
    subschema: &Value,
    instance: &Value,
    path: &str,
    depth: usize,
) -> Result<()> {
    if depth > 48 {
        return Err(anyhow!("Schema reference recursion depth exceeded at {path}"));
    }

    match subschema {
        Value::Bool(true) => return Ok(()),
        Value::Bool(false) => {
            return Err(anyhow!("Schema boolean `false` rejected value at {path}"));
        }
        Value::Object(_) => {}
        _ => return Err(anyhow!("Invalid subschema at {path}")),
    }

    if let Some(ref_str) = subschema.get("$ref").and_then(|v| v.as_str()) {
        let target = resolve_ref(root, ref_str).ok_or_else(|| {
            anyhow!("Unresolved schema $ref `{ref_str}` at {path}")
        })?;
        validate_node(root, target, instance, path, depth + 1)?;
    }

    if let Some(type_val) = subschema.get("type") {
        let allowed = match type_val {
            Value::String(s) => matches_json_type(instance, s),
            Value::Array(arr) => arr
                .iter()
                .filter_map(|v| v.as_str())
                .any(|t| matches_json_type(instance, t)),
            _ => false,
        };
        if !allowed {
            return Err(anyhow!(
                "Type mismatch at {path}: expected {type_val}, got {}",
                json_type_name(instance)
            ));
        }
    }

    if let Some(enum_arr) = subschema.get("enum").and_then(|v| v.as_array()) {
        if !enum_arr.iter().any(|allowed| allowed == instance) {
            return Err(anyhow!(
                "Value {instance} at {path} is not in enum {enum_arr:?}"
            ));
        }
    }

    if let Some(num) = instance.as_f64() {
        if let Some(min) = subschema.get("minimum").and_then(|v| v.as_f64()) {
            if num < min {
                return Err(anyhow!(
                    "Number {num} at {path} is less than minimum {min}"
                ));
            }
        }
    }

    if let Some(arr) = instance.as_array() {
        if let Some(min_items) = subschema.get("minItems").and_then(|v| v.as_u64()) {
            if (arr.len() as u64) < min_items {
                return Err(anyhow!(
                    "Array at {path} has {} items, fewer than minItems {min_items}",
                    arr.len()
                ));
            }
        }
        if let Some(max_items) = subschema.get("maxItems").and_then(|v| v.as_u64()) {
            if (arr.len() as u64) > max_items {
                return Err(anyhow!(
                    "Array at {path} has {} items, more than maxItems {max_items}",
                    arr.len()
                ));
            }
        }
        if let Some(items_schema) = subschema.get("items") {
            for (idx, item) in arr.iter().enumerate() {
                validate_node(
                    root,
                    items_schema,
                    item,
                    &format!("{path}[{idx}]"),
                    depth + 1,
                )?;
            }
        }
    }

    if let Some(obj) = instance.as_object() {
        if let Some(req_arr) = subschema.get("required").and_then(|v| v.as_array()) {
            for req in req_arr.iter().filter_map(|v| v.as_str()) {
                if !obj.contains_key(req) {
                    return Err(anyhow!("Missing required property `{req}` at {path}"));
                }
            }
        }

        let props_map = subschema.get("properties").and_then(|v| v.as_object());
        let addl_props = subschema.get("additionalProperties");

        for (key, val) in obj {
            if let Some(prop_schema) = props_map.and_then(|m| m.get(key)) {
                validate_node(
                    root,
                    prop_schema,
                    val,
                    &format!("{path}.{key}"),
                    depth + 1,
                )?;
            } else if let Some(addl) = addl_props {
                match addl {
                    Value::Bool(false) => {
                        return Err(anyhow!(
                            "Additional property `{key}` is not allowed at {path}"
                        ));
                    }
                    Value::Bool(true) => {}
                    other => {
                        validate_node(
                            root,
                            other,
                            val,
                            &format!("{path}.{key}"),
                            depth + 1,
                        )?;
                    }
                }
            }
        }
    }

    Ok(())
}

fn resolve_ref<'a>(root: &'a Value, ref_str: &str) -> Option<&'a Value> {
    if ref_str == "#" {
        return Some(root);
    }
    let pointer = ref_str.strip_prefix('#')?;
    root.pointer(pointer)
}

fn matches_json_type(v: &Value, expected: &str) -> bool {
    match expected {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "string" => v.is_string(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "number" => v.is_number(),
        "integer" => {
            v.is_i64()
                || v.is_u64()
                || (v.is_f64()
                    && v.as_f64()
                        .map(|f| f.is_finite() && f.fract() == 0.0)
                        .unwrap_or(false))
        }
        _ => false,
    }
}

fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EnvFingerprint, Lineage, SyncState};

    fn sample_session() -> Session {
        Session {
            id: "sess-1".into(),
            agent: "claude-code".into(),
            host: "dev-mac".into(),
            is_remote: false,
            shared: false,
            sync_state: SyncState::Local,
            raw_title: "Fix OAuth".into(),
            summary: "Fixed OAuth token refresh".into(),
            tags: vec!["auth".into()],
            favorite: false,
            cwd: "/tmp/demo".into(),
            status: "saved".into(),
            model: "claude-sonnet-4".into(),
            updated_at: "2026-12-16T00:00:00Z".into(),
            mtime: 1700000000.0,
            messages_path: None,
            touched_files: vec!["src/auth.rs".into()],
            used_tools: vec!["read_file".into()],
            env_fingerprint: Some(EnvFingerprint {
                host: "dev-mac".into(),
                agent: "claude-code".into(),
                os: "macos".into(),
                arch: "aarch64".into(),
                ..Default::default()
            }),
            lineage: Some(Lineage {
                root_session_id: "sess-1".into(),
                origin_host: "dev-mac".into(),
                origin_agent: "claude-code".into(),
                branch: "exp-1".into(),
                parent: Some("sess-1".into()),
                fork_turn: Some(2),
            }),
        }
    }

    #[test]
    fn test_canonical_session_validates_against_schema() {
        let _guard = crate::ENV_TEST_LOCK.lock().unwrap();
        let schema = schema_value();
        let sess = sample_session();
        let msgs = vec![
            NormalizedMessage {
                role: "user".into(),
                mode: None,
                text: "Fix OAuth".into(),
                tools: vec![],
            },
            NormalizedMessage {
                role: "gemini".into(),
                mode: Some("act".into()),
                text: "Updated auth.rs".into(),
                tools: vec!["edit_file".into()],
            },
        ];

        let canonical = session_to_canonical(&sess, &msgs, Some([1, 2]));
        let val = serde_json::to_value(&canonical).unwrap();
        validate_canonical_session(&schema, &val).unwrap();
        assert_eq!(canonical.messages[1].role, "assistant");
        assert_eq!(canonical.messages[0].turn, 1);
        assert_eq!(canonical.messages[1].turn, 2);
    }

    #[test]
    fn test_schema_validator_rejects_invalid_inputs() {
        let schema = schema_value();
        let mut valid = serde_json::to_value(session_to_canonical(
            &sample_session(),
            &[NormalizedMessage {
                role: "user".into(),
                mode: None,
                text: "hi".into(),
                tools: vec![],
            }],
            None,
        ))
        .unwrap();

        // Missing required property
        let mut missing_id = valid.clone();
        missing_id.as_object_mut().unwrap().remove("id");
        assert!(validate_canonical_session(&schema, &missing_id).is_err());

        // Additional property rejected
        let mut extra = valid.clone();
        extra
            .as_object_mut()
            .unwrap()
            .insert("unknown_field".into(), Value::Bool(true));
        assert!(validate_canonical_session(&schema, &extra).is_err());

        // Invalid role enum rejected
        valid["messages"][0]["role"] = Value::String("wizard".into());
        assert!(validate_canonical_session(&schema, &valid).is_err());

        // Invalid turn < 1 rejected
        valid["messages"][0]["role"] = Value::String("user".into());
        valid["messages"][0]["turn"] = serde_json::json!(0);
        assert!(validate_canonical_session(&schema, &valid).is_err());

        // Invalid turn_range maxItems > 2 rejected
        valid["messages"][0]["turn"] = serde_json::json!(1);
        valid["turn_range"] = serde_json::json!([1, 2, 3]);
        assert!(validate_canonical_session(&schema, &valid).is_err());
    }
}
