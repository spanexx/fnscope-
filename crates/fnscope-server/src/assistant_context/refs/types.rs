//! Type/model context block: fields, definition and matching Blueprint schema.

use fnscope_model::{type_name_key, TypeDefinition};
use fnscope_store::Store;
use std::path::Path;

use super::clip_chars;

pub(super) fn type_block(store: &Store, root: &Path, definition: &TypeDefinition) -> String {
    let mut out = format!(
        "Context target: {} \"{}\" (id {})\n",
        definition.kind, definition.name, definition.id
    );
    if let Some(description) = &definition.description {
        if !description.trim().is_empty() {
            out.push_str(&format!("Description: {}\n", description.trim()));
        }
    }
    if !definition.fields.is_empty() {
        out.push_str("Fields:\n");
        for field in &definition.fields {
            out.push_str(&format!(
                "- {}: {} ({})\n",
                field.name,
                field.field_type,
                if field.required {
                    "required"
                } else {
                    "optional"
                }
            ));
        }
    }
    if !definition.definition.trim().is_empty() {
        out.push_str(&format!(
            "Definition:\n{}\n",
            clip_chars(definition.definition.trim(), 2_000)
        ));
    }
    if let Some(source) = &definition.source_file {
        out.push_str(&format!("Source file: `{source}`\n"));
    }
    if let Ok(schemas) = store.list_schemas(root) {
        let type_key = type_name_key(&definition.name);
        if let Some(schema) = schemas
            .iter()
            .find(|entry| type_name_key(&entry.name) == type_key)
        {
            out.push_str(&format!(
                "Matching Blueprint schema: \"{}\" (id {})\n",
                schema.name, schema.id
            ));
        }
    }
    out
}
