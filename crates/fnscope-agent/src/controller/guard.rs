//! Loop-guard arithmetic for repeated and alternating calls.

use crate::tools::ToolCall;

/// Stable signature for `(tool, normalized args, outcome)`.
pub(super) fn call_signature(call: &ToolCall, outcome: &str) -> String {
    format!("{}|{}|{}", call.name, normalized(&call.args), outcome)
}

/// Sorts object keys recursively so argument order cannot hide a repeat.
fn normalized(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let body = keys
                .into_iter()
                .map(|key| format!("{}:{}", key, normalized(&map[key])))
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{body}}}")
        }
        serde_json::Value::Array(items) => {
            let body = items.iter().map(normalized).collect::<Vec<_>>().join(",");
            format!("[{body}]")
        }
        other => other.to_string(),
    }
}

/// Number of identical trailing call signatures.
pub(super) fn trailing_repeat(signatures: &[String]) -> usize {
    let Some(last) = signatures.last() else {
        return 0;
    };
    signatures
        .iter()
        .rev()
        .take_while(|entry| *entry == last)
        .count()
}

/// True when the tail alternates A,B,A,B for 	hreshold entries.
pub(super) fn alternating(signatures: &[String], threshold: usize) -> bool {
    if threshold < 4 || signatures.len() < threshold {
        return false;
    }
    let tail = &signatures[signatures.len() - threshold..];
    (0..threshold.saturating_sub(2)).all(|index| tail[index] == tail[index + 2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(args: serde_json::Value) -> ToolCall {
        ToolCall {
            id: "c".to_owned(),
            name: "terminal.run".to_owned(),
            args,
        }
    }

    #[test]
    fn argument_order_cannot_hide_a_repeated_call() {
        let first = call_signature(&call(json!({ "b": 2, "a": 1 })), "deferred");
        let second = call_signature(&call(json!({ "a": 1, "b": 2 })), "deferred");
        assert_eq!(first, second);
        let different = call_signature(&call(json!({ "a": 2, "b": 2 })), "deferred");
        assert_ne!(first, different);
    }

    #[test]
    fn trailing_repeat_and_alternating_count_every_outcome() {
        let signatures = vec!["a".to_owned(), "a".to_owned(), "a".to_owned()];
        assert_eq!(trailing_repeat(&signatures), 3);
        let alternate = vec![
            "a".to_owned(),
            "b".to_owned(),
            "a".to_owned(),
            "b".to_owned(),
        ];
        assert!(alternating(&alternate, 4));
        assert!(!alternating(&alternate, 3));
    }
}
