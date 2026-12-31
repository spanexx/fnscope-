//! Pure normalization for OpenCode-shaped question prompts, replies and prompts.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One selectable answer option; matches OpenCode's `QuestionOption`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    /// Concise display label.
    pub label: String,
    /// Explanation of the choice; empty when a legacy request omitted it.
    #[serde(default)]
    pub description: String,
}

/// One question in a request; mirrors OpenCode's `QuestionPrompt`/`Info`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionPrompt {
    /// Complete question text.
    pub question: String,
    /// Very short label (max 30 chars in OpenCode guidance).
    pub header: String,
    /// Available choices (may be empty for a free-form question).
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    /// Allow selecting multiple choices.
    #[serde(default)]
    pub multiple: bool,
    /// Allow typing a custom answer; defaults to true like OpenCode.
    #[serde(default = "default_true")]
    pub custom: bool,
}

fn default_true() -> bool {
    true
}

fn text_at(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn parse_options(value: Option<&Value>) -> Result<Vec<QuestionOption>, String> {
    let Some(raw) = value else {
        return Ok(Vec::new());
    };
    let rows = raw
        .as_array()
        .ok_or_else(|| "question.ask options must be an array".to_owned())?;
    let mut options = Vec::with_capacity(rows.len());
    for row in rows {
        let label = row
            .get("label")
            .and_then(Value::as_str)
            .or_else(|| row.as_str())
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .ok_or_else(|| "each question option requires a non-empty label".to_owned())?;
        let description = match row.get("description") {
            Some(Value::String(text)) => text.trim().to_owned(),
            Some(Value::Null) | None => String::new(),
            Some(_) => return Err("question option description must be a string".to_owned()),
        };
        options.push(QuestionOption {
            label: label.to_owned(),
            description,
        });
    }
    Ok(options)
}

fn parse_prompt(row: &Value, label: &str) -> Result<QuestionPrompt, String> {
    if !row.is_object() {
        return Err(format!("{label} must be an object"));
    }
    let question =
        text_at(row, "question").ok_or_else(|| format!("{label} requires a non-empty question"))?;
    let header = match row.get("header") {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                "Question".to_owned()
            } else {
                trimmed.to_owned()
            }
        }
        Some(Value::Null) | None => "Question".to_owned(),
        Some(_) => return Err(format!("{label}.header must be a string")),
    };
    let options = parse_options(row.get("options"))?;
    let multiple = match row.get("multiple") {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Null) | None => false,
        Some(_) => return Err(format!("{label}.multiple must be a boolean")),
    };
    let custom = match row.get("custom") {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Null) | None => true,
        Some(_) => return Err(format!("{label}.custom must be a boolean")),
    };
    Ok(QuestionPrompt {
        question,
        header,
        options,
        multiple,
        custom,
    })
}

/// Normalizes `question.ask` arguments to the canonical OpenCode-shaped payload.
///
/// A `questions` array is the primary contract; the legacy single-question
/// top-level form is still accepted so older callers and fixtures keep working.
pub fn normalize_ask_payload(args: &Value) -> Result<Value, String> {
    let questions = if let Some(raw) = args.get("questions") {
        let rows = raw
            .as_array()
            .ok_or_else(|| "question.ask requires questions to be an array".to_owned())?;
        if rows.is_empty() {
            return Err("question.ask requires at least one question".to_owned());
        }
        if rows.len() > 50 {
            return Err("question.ask accepts at most 50 questions".to_owned());
        }
        rows.iter()
            .enumerate()
            .map(|(index, row)| parse_prompt(row, &format!("questions[{index}]")))
            .collect::<Result<Vec<_>, _>>()?
    } else if args.get("question").is_some() {
        vec![parse_prompt(args, "question")?]
    } else {
        return Err("question.ask requires questions".to_owned());
    };
    Ok(json!({ "questions": questions }))
}

/// Reads either the canonical `{questions}` payload or a legacy single-question row.
pub fn questions_from_payload(payload: &Value) -> Vec<QuestionPrompt> {
    if let Some(rows) = payload.get("questions").and_then(Value::as_array) {
        let parsed: Vec<QuestionPrompt> = rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| parse_prompt(row, &format!("questions[{index}]")).ok())
            .collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    if payload.get("question").is_some() {
        return parse_prompt(payload, "question").into_iter().collect();
    }
    Vec::new()
}

/// Converts a reply body into ordered answer arrays, one per question.
///
/// Primary form is OpenCode's `{answers: string[][]}`. The legacy
/// `{answer, choice}` form maps to one answer array for one question.
pub fn normalize_reply_answers(
    answers: Option<&Vec<Vec<String>>>,
    legacy_answer: &str,
    legacy_choice: Option<&str>,
    question_count: usize,
) -> Result<Vec<Vec<String>>, String> {
    let raw = if let Some(rows) = answers {
        if rows.len() > question_count.max(1) && question_count > 0 {
            return Err(format!(
                "answers has {} entries but only {question_count} questions were asked",
                rows.len()
            ));
        }
        rows.clone()
    } else {
        let text = legacy_answer.trim();
        let choice = legacy_choice
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if text.is_empty() && choice.is_none() {
            return Err("answers or answer/choice is required".to_owned());
        }
        let single = if !text.is_empty() {
            vec![text.to_owned()]
        } else {
            vec![choice.unwrap_or_default().to_owned()]
        };
        vec![single]
    };
    let mut normalized = Vec::with_capacity(question_count.max(raw.len()));
    for index in 0..question_count.max(raw.len()) {
        let values = raw.get(index).cloned().unwrap_or_default();
        let cleaned: Vec<String> = values
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .collect();
        normalized.push(cleaned);
    }
    Ok(normalized)
}

/// Builds the model-facing continuation prompt using OpenCode's answer wording.
pub fn format_answer_prompt(
    question_id: &str,
    turn_id: &str,
    questions: &[QuestionPrompt],
    answers: &[Vec<String>],
) -> String {
    let formatted = questions
        .iter()
        .enumerate()
        .map(|(index, question)| {
            let value = answers
                .get(index)
                .filter(|answer| !answer.is_empty())
                .map(|answer| answer.join(", "))
                .unwrap_or_else(|| "Unanswered".to_owned());
            format!("\"{}\"=\"{}\"", question.question, value)
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "The user answered question {question_id} from the paused turn {turn_id}.\n\
         User has answered your questions: {formatted}. You can now continue with the user's answers in mind."
    )
}

/// Serializes answer arrays for the durable `answers_json` column.
pub fn encode_answers(answers: &[Vec<String>]) -> String {
    serde_json::to_string(answers).unwrap_or_else(|_| "[]".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_ask_normalizes_opencode_questions_array_and_legacy_single() {
        let payload = normalize_ask_payload(&json!({
            "questions": [
                {
                    "question": "Deliver HTTP layer?",
                    "header": "HTTP LAYER DELIVERABLE",
                    "options": [
                        {"label": "Yes", "description": "Ship the route"},
                        {"label": "No", "description": "Stop here"}
                    ]
                },
                {
                    "question": "Seed startup data?",
                    "header": "STARTUP SEED",
                    "options": [{"label": "Yes", "description": "Insert rows"}],
                    "multiple": true,
                    "custom": false
                }
            ]
        }))
        .expect("normalizes");
        let questions = questions_from_payload(&payload);
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].header, "HTTP LAYER DELIVERABLE");
        assert!(questions[0].custom);
        assert!(!questions[0].multiple);
        assert_eq!(questions[1].multiple, true);
        assert!(!questions[1].custom);
        assert_eq!(questions[0].options[0].description, "Ship the route");

        let legacy = normalize_ask_payload(&json!({
            "header": "Pick scope",
            "question": "Which slice runs first?",
            "options": [{"label": "UI"}, {"label": "Server", "description": "backend"}]
        }))
        .expect("legacy normalizes");
        let legacy_questions = questions_from_payload(&legacy);
        assert_eq!(legacy_questions.len(), 1);
        assert_eq!(legacy_questions[0].options[1].description, "backend");
        assert_eq!(legacy_questions[0].options[0].description, "");

        assert!(normalize_ask_payload(&json!({"questions": []})).is_err());
        assert!(normalize_ask_payload(&json!({"questions": [{"header": "H"}]})).is_err());
        assert!(normalize_ask_payload(&json!({})).is_err());
    }

    #[test]
    fn question_reply_normalizes_opencode_answers_and_legacy_answer() {
        let answers = normalize_reply_answers(
            Some(&vec![vec!["Yes".to_owned(), " custom ".to_owned()], vec![]]),
            "",
            None,
            2,
        )
        .expect("answers");
        assert_eq!(
            answers,
            vec![
                vec!["Yes".to_owned(), "custom".to_owned()],
                Vec::<String>::new()
            ]
        );
        let legacy = normalize_reply_answers(None, "typed", Some("Yes"), 1).expect("legacy answer");
        assert_eq!(legacy, vec![vec!["typed".to_owned()]]);
        let choice_only = normalize_reply_answers(None, "", Some("Yes"), 1).expect("legacy choice");
        assert_eq!(choice_only, vec![vec!["Yes".to_owned()]]);
        assert!(normalize_reply_answers(None, "", None, 1).is_err());
    }

    #[test]
    fn question_answer_prompt_matches_opencode_wording_and_reads_legacy_rows() {
        let legacy = json!({
            "header": "Pick scope",
            "question": "Which slice?",
            "options": [{"label": "UI"}],
            "freeText": true
        });
        let questions = questions_from_payload(&legacy);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].header, "Pick scope");
        let prompt = format_answer_prompt(
            "ask_1",
            "trn_1",
            &questions,
            &[vec!["UI".to_owned(), "extra".to_owned()]],
        );
        assert!(prompt.contains(
            "User has answered your questions: \"Which slice?\"=\"UI, extra\". You can now continue with the user's answers in mind."
        ));
        let unanswered = format_answer_prompt("ask_1", "trn_1", &questions, &[vec![]]);
        assert!(unanswered.contains("\"Which slice?\"=\"Unanswered\""));
    }
}
