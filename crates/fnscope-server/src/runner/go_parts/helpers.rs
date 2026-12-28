use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::super::sandbox;
use super::super::{
    apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner,
};
use crate::InvokeMode;

use super::core::*;
use super::runtime::*;

/// Find the target function or method and statically validate its signature.
pub(super) fn parse_function(
    source: &str,
    name: &str,
    class_name: Option<&str>,
) -> Result<(Vec<GoParam>, Option<String>, Option<GoReceiver>), String> {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if let Some(after_func) = trimmed.strip_prefix("func ") {
            let after_trim = after_func.trim_start();
            let leading = after_func.len() - after_trim.len();
            let start = offset + indent + "func ".len() + leading;

            if after_trim.starts_with('(') {
                // A method declaration: `func (r *Type) Name(...)`.
                let close = matching_paren(source, start).ok_or_else(|| {
                    format!("method '{name}' has an unclosed receiver declaration")
                })?;
                let receiver_text = source[start + 1..close].trim();
                let rest = &source[close + 1..];
                let rest_trim = rest.trim_start();
                let method_name = identifier(rest_trim);
                if method_name != name {
                    offset += line.len();
                    continue;
                }
                let Some(expected) = class_name else {
                    return Err(format!(
                        "method '{name}' needs a class name; the invoke request must name its receiver type"
                    ));
                };
                let receiver_type = receiver_type_name(receiver_text)?;
                if receiver_type != expected {
                    offset += line.len();
                    continue;
                }
                if !method_name
                    .chars()
                    .next()
                    .map(|ch| ch.is_uppercase())
                    .unwrap_or(false)
                {
                    return Err(format!(
                        "method '{name}' is unexported; Go live execution requires an exported method"
                    ));
                }
                let name_end = close + 1 + (rest.len() - rest_trim.len()) + method_name.len();
                let (params, returns) = parse_signature(source, name_end, name)?;
                return Ok((params, returns, Some(GoReceiver { ty: receiver_type })));
            } else {
                let fn_name = identifier(after_trim);
                if fn_name == name {
                    // A class-qualified target must resolve to a method, not a
                    // same-named package function.
                    if class_name.is_some() {
                        offset += line.len();
                        continue;
                    }
                    if !fn_name
                        .chars()
                        .next()
                        .map(|ch| ch.is_uppercase())
                        .unwrap_or(false)
                    {
                        return Err(format!(
                            "function '{name}' is unexported; Go live execution requires an exported function"
                        ));
                    }
                    let name_end = start + fn_name.len();
                    let (params, returns) = parse_signature(source, name_end, name)?;
                    return Ok((params, returns, None));
                }
            }
        }
        offset += line.len();
    }

    if let Some(class_name) = class_name {
        return Err(format!(
            "method '{class_name}.{name}' was not found in the target file"
        ));
    }
    if !name
        .chars()
        .next()
        .map(|ch| ch.is_uppercase())
        .unwrap_or(false)
    {
        return Err(format!(
            "function '{name}' is unexported; Go live execution requires an exported function"
        ));
    }
    Err(format!(
        "function '{name}' was not found in the target file"
    ))
}

/// Read the receiver type from `(r *Type)` / `(r Type)` and reject generics.
pub(super) fn receiver_type_name(text: &str) -> Result<String, String> {
    let ty = text.split_whitespace().last().unwrap_or(text);
    let ty = ty.trim_start_matches('*');
    if ty.is_empty() || ty.contains('[') || !ty.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
    {
        return Err(format!(
            "receiver type '{text}' is not supported; use a simple named struct"
        ));
    }
    Ok(ty.to_owned())
}

/// Parse the parameter list and return clause after a function or method name.
pub(super) fn parse_signature(
    source: &str,
    name_end: usize,
    name: &str,
) -> Result<(Vec<GoParam>, Option<String>), String> {
    let open = skip_ws(source, name_end);
    if source[open..].starts_with('[') {
        return Err(format!(
            "generic function or method '{name}' is not supported yet"
        ));
    }
    if !source[open..].starts_with('(') {
        return Err(format!("function '{name}' has no parameter list"));
    }
    let close = matching_paren(source, open)
        .ok_or_else(|| format!("function '{name}' has an unclosed parameter list"))?;
    let params = parse_params(&source[open + 1..close])?;
    let rest = source[close + 1..].trim_start();
    let ret_text = rest.split('{').next().unwrap_or("").trim();
    let returns = parse_return(ret_text)?;
    Ok((params, returns))
}

/// Parse a parameter list, including grouped names such as `a, b int`.
pub(super) fn parse_params(text: &str) -> Result<Vec<GoParam>, String> {
    let mut pending: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for part in split_top_level(text, ',') {
        let item = part.trim();
        if item.is_empty() {
            continue;
        }
        if item.starts_with("...") {
            return Err("variadic parameters are not supported yet".to_owned());
        }
        let tokens: Vec<&str> = item.split_whitespace().collect();
        if tokens.len() == 1 {
            pending.push(tokens[0].to_owned());
            continue;
        }
        let ty = tokens[tokens.len() - 1].to_owned();
        let name = tokens[..tokens.len() - 1].join(" ");
        if name.is_empty() || name.contains(' ') {
            return Err("unnamed or grouped parameter names are not supported yet".to_owned());
        }
        pending.push(name);
        for pending_name in pending.drain(..) {
            if pending_name == "_" {
                return Err("blank parameters are not supported yet".to_owned());
            }
            if !is_supported_param_type(&ty) {
                return Err(format!(
                    "parameter '{pending_name}' has unsupported type '{ty}'; supported: string, bool, int/uint widths, float32, float64, byte, rune"
                ));
            }
            out.push(GoParam {
                name: pending_name,
                ty: ty.clone(),
            });
        }
    }
    if !pending.is_empty() {
        return Err("unnamed parameters are not supported yet".to_owned());
    }
    Ok(out)
}

/// JSON-decodable Go primitives accepted as parameters.
pub(super) fn is_supported_param_type(ty: &str) -> bool {
    matches!(
        ty,
        "string"
            | "bool"
            | "int"
            | "int8"
            | "int16"
            | "int32"
            | "int64"
            | "uint"
            | "uint8"
            | "uint16"
            | "uint32"
            | "uint64"
            | "uintptr"
            | "float32"
            | "float64"
            | "byte"
            | "rune"
    )
}

/// Parse the return clause; one value is supported, multiple/error returns are not.
pub(super) fn parse_return(text: &str) -> Result<Option<String>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    let text = text.trim();
    let inner = if text.starts_with('(') {
        let stripped = text
            .strip_prefix('(')
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or(text);
        let parts: Vec<&str> = split_top_level(stripped, ',')
            .into_iter()
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() != 1 {
            return Err("multiple return values are not supported yet".to_owned());
        }
        parts[0]
    } else {
        text
    };
    if inner == "error" {
        return Err("error returns are not supported yet".to_owned());
    }
    Ok(Some(inner.to_owned()))
}

/// Index of the `)` matching the `(` at `open`.
pub(super) fn matching_paren(source: &str, open: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut index = open;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// Skip ASCII whitespace from `start`.
pub(super) fn skip_ws(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find(|(_, ch)| !ch.is_whitespace())
        .map(|(index, _)| start + index)
        .unwrap_or(source.len())
}

/// Read a Go identifier at the start of `text`.
pub(super) fn identifier(text: &str) -> &str {
    let end = text
        .char_indices()
        .find(|(_, ch)| !(ch.is_alphanumeric() || *ch == '_'))
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    &text[..end]
}

/// Split a comma list while ignoring nested brackets, parentheses and braces.
pub(super) fn split_top_level(text: &str, separator: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if ch == separator && depth == 0 {
            out.push(&text[start..index]);
            start = index + ch.len_utf8();
        }
    }
    out.push(&text[start..]);
    out
}

/// Build the temporary module that imports the target package by path.
pub(super) fn harness_go_mod(analysis: &GoAnalysis, module_replace: &str) -> String {
    format!(
        "module fnscope_go_harness\n\ngo {}\n\nrequire {} v0.0.0\n\nreplace {} => \"{}\"\n",
        analysis.go_version,
        analysis.module,
        analysis.module,
        module_replace.replace('\\', "/")
    )
}
