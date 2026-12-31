//! Reusable JSON schema helpers for the advertised tool catalog.

use serde_json::{json, Value};

/// Edge-wire arguments accept either legacy target fields or `{ targetKind, targetId }`.
pub(super) fn object_with_target(properties: Value, _name: &str) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": ["fnId", "kind"],
        "anyOf": [
            { "required": ["targetSchemaId"] },
            { "required": ["targetDraftId"] },
            { "required": ["targetKind", "targetId"] }
        ],
        "additionalProperties": false,
    })
}
