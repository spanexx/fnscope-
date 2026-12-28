use std::collections::BTreeMap;

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use super::super::{callee_name, node_text, normalize_line, unquote};
use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

use super::discovery::*;

/// Index `Record = Struct.new(:a, :b)`, `Data.define(...)` and constant aliases.
pub(super) fn index_constant_assignment(
    node: Node<'_>,
    source: &str,
    map: &mut BTreeMap<String, ReturnShape>,
) {
    let left = match node.child_by_field_name("left") {
        Some(left) => left,
        None => return,
    };
    if left.kind() != "constant" {
        return;
    }
    let name = node_text(&left, source).trim().to_owned();
    if name.is_empty() {
        return;
    }
    let right = match node.child_by_field_name("right") {
        Some(right) => right,
        None => return,
    };
    let shape = if right.kind() == "call" {
        let method = match callee_name(right, source) {
            Some(method) => method,
            None => return,
        };
        let receiver = right
            .child_by_field_name("receiver")
            .map(|node| node_text(&node, source).trim().to_owned())
            .unwrap_or_default();
        if method != "new" && method != "define" {
            return;
        }
        if receiver != "Struct" && receiver != "Data" {
            return;
        }
        let fields = right
            .child_by_field_name("arguments")
            .map(|args| {
                argument_words(args, source)
                    .into_iter()
                    .map(|name| ReturnField {
                        name,
                        type_: "unknown".to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        ReturnShape {
            type_: receiver,
            fields,
        }
    } else if matches!(right.kind(), "constant" | "scope_resolution") {
        ReturnShape {
            type_: node_text(&right, source).trim().to_owned(),
            fields: Vec::new(),
        }
    } else {
        return;
    };
    map.insert(name, shape);
}

/// Symbol and string arguments of an `argument_list`, used for field names.
pub(super) fn argument_words(node: Node<'_>, source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        let name = match child.kind() {
            "simple_symbol" | "delimited_symbol" => node_text(&child, source)
                .trim()
                .trim_start_matches(':')
                .trim()
                .to_owned(),
            "string" => unquote(&node_text(&child, source)),
            _ => continue,
        };
        if !name.is_empty() {
            out.push(name);
        }
    }
    out
}
