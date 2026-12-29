//! Prompt renderer for function context sections.

use fnscope_model::StepKind;

use super::function::AssistantContext;

/// Which role a function block plays in the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PromptHead {
    /// The selected function base context (emits the one `Scope:` header).
    Selected,
    /// An explicit function target (no `Scope:` header).
    Target,
}

/// Renders one function context block. Source, steps, callers and callees are
/// complete; the inline budget in `budget.rs` is the only place text is cut.
pub(super) fn render_prompt(context: &AssistantContext, head: PromptHead) -> String {
    let mut out = String::new();
    if head == PromptHead::Selected {
        out.push_str(&format!(
            "Scope: {} ({} functions, {} files)\n\n",
            context.scope_label, context.scope_function_count, context.scope_file_count
        ));
    }
    let title = match head {
        PromptHead::Selected => format!("Selected function: `{}`", context.signature),
        PromptHead::Target => format!(
            "Context target: function `{}` (id `{}`)",
            context.signature, context.fn_id
        ),
    };
    out.push_str(&format!(
        "{title}\n- file: {}:{}\n- module: {}\n- purity: {}\n- runtime: {}\n- description: {}\n\n",
        context.file_path,
        context.line,
        context.module,
        context.purity,
        context.runtime,
        if context.description.trim().is_empty() {
            "(none)"
        } else {
            context.description.as_str()
        }
    ));
    if context.parameters.is_empty() {
        out.push_str("Inputs: none\n");
    } else {
        out.push_str("Inputs:\n");
        for parameter in &context.parameters {
            out.push_str(&format!(
                "- `{}`: {}{}{}\n",
                parameter.name,
                parameter.type_,
                if parameter.required {
                    " (required)"
                } else {
                    ""
                },
                if parameter.description.trim().is_empty() {
                    String::new()
                } else {
                    format!(" — {}", parameter.description)
                }
            ));
        }
    }
    out.push_str(&format!("Returns: `{}`\n", context.returns.type_));
    if !context.returns.fields.is_empty() {
        for field in &context.returns.fields {
            out.push_str(&format!("- `{}`: {}\n", field.name, field.type_));
        }
    }
    if context.errors.is_empty() {
        out.push_str("Declared errors: none\n");
    } else {
        out.push_str("Declared errors:\n");
        for error in &context.errors {
            out.push_str(&format!(
                "- `{}`{} when {}\n",
                error.code,
                error
                    .status
                    .map(|status| format!(" (HTTP {status})"))
                    .unwrap_or_default(),
                error.when
            ));
        }
    }
    out.push_str("\nSource:\n```\n");
    out.push_str(&context.source);
    out.push_str("\n```\n");

    if context.steps.is_empty() {
        out.push_str("\nSteps: none extracted\n");
    } else {
        out.push_str("\nSteps:\n");
        for (index, step) in context.steps.iter().enumerate() {
            out.push_str(&format!(
                "{}. [{}] {} ({})\n",
                index + 1,
                step_kind_label(&step.kind),
                step.title,
                step.id
            ));
            if !step.code.trim().is_empty() && !code_in_source(&step.code, &context.source) {
                out.push_str(&format!("   code: {}\n", step.code.replace('\n', " ")));
            }
            if !step.inputs.is_empty() || !step.output.is_empty() {
                out.push_str(&format!(
                    "   {} -> {}\n",
                    step.inputs.join(", "),
                    step.output
                ));
            }
            if !step.detail.trim().is_empty() {
                out.push_str(&format!("   note: {}\n", step.detail.trim()));
            }
        }
    }

    if context.callers.is_empty() {
        out.push_str("\nCallers (colors): none resolved in this scope.\n");
    } else {
        out.push_str("\nCallers (colors):\n");
        for caller in &context.callers {
            out.push_str(&format!(
                "- {} at {}{}{}\n",
                caller.name,
                caller.call_site,
                if caller.module.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", caller.module)
                },
                if caller.in_scope {
                    String::new()
                } else {
                    " [outside scope]".to_owned()
                }
            ));
        }
    }

    if context.callees.is_empty() {
        out.push_str("\nCallees: none resolved.\n");
    } else {
        out.push_str("\nCallees:\n");
        for callee in &context.callees {
            out.push_str(&format!(
                "- {}{}{}\n",
                callee.name,
                if callee.resolved {
                    format!(" at {}:{}", callee.file_path, callee.line)
                } else {
                    " [unresolved]".to_owned()
                },
                if callee.module.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", callee.module)
                }
            ));
        }
    }

    if !context.related.is_empty() {
        out.push_str("\nRequested neighbour records:\n");
        for related in &context.related {
            out.push_str(&format!(
                "\n### {} — {}:{}\n```\n{}\n```\n",
                related.name, related.file_path, related.line, related.source
            ));
        }
    }
    out
}

/// True when the step excerpt already appears verbatim in the function source
/// (whitespace-insensitive), so repeating it would duplicate code.
fn code_in_source(code: &str, source: &str) -> bool {
    let needle = squash(code);
    if needle.is_empty() {
        return true;
    }
    squash(source).contains(&needle)
}

fn squash(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .collect()
}

/// Uses the manifest's lowercase step vocabulary in prompts.
fn step_kind_label(kind: &StepKind) -> &'static str {
    match kind {
        StepKind::Call => "call",
        StepKind::Branch => "branch",
        StepKind::Transform => "transform",
        StepKind::Return => "return",
    }
}
