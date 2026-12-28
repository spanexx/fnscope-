use super::*;

/// Creates a manifest whose target function source is one kind of huge tail,
/// so the assembled context overflows the 40,000-char inline budget.
fn write_huge_assistant_manifest() -> PathBuf {
    let path = write_assistant_manifest();
    let mut graph: FnGraph =
        serde_json::from_slice(&std::fs::read(&path).expect("read manifest")).expect("graph");
    graph.functions[0].source_code = format!(
        "export function target(x: number): number {{ return x + 1; }}\n// {}",
        "y".repeat(45_000)
    );
    let huge = std::env::temp_dir().join(format!(
        "fnscope-assistant-huge-{}-{}.json",
        std::process::id(),
        stamp()
    ));
    std::fs::write(&huge, serde_json::to_vec(&graph).expect("serialize graph")).expect("write");
    let _ = std::fs::remove_file(&path);
    huge
}

#[tokio::test]
async fn assistant_route_assembles_a_covered_quote_once() {
    let path = write_assistant_manifest();
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router(
        path.clone(),
        Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })),
    );
    let line = "export function target(x: number): number { return x + 1; }";
    let request = Request::builder()
        .method("POST")
        .uri("/api/assistant")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "fnId": "target",
                "question": "What does it do?",
                "quotedRanges": [{
                    "id": "src/target.ts:10-10",
                    "path": "src/target.ts",
                    "startLine": 10,
                    "endLine": 10,
                    "text": line
                }]
            })
            .to_string(),
        ))
        .expect("valid request");
    let response = call(app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    let deduped = body["context"]["deduped"]
        .as_array()
        .expect("deduped array");
    assert!(deduped.iter().any(|entry| entry.as_str().is_some_and(
        |text| text.contains("quoted `src/target.ts` lines 10 (already shown verbatim)")
    )));
    let prompt = prompts.lock().expect("prompt log").join("\n");
    assert_eq!(
        prompt.matches(line).count(),
        1,
        "the quoted source line reaches the model exactly once"
    );
    assert!(prompt.contains("Quoted file range attached by the user: `src/target.ts` lines 10"));
    assert!(!prompt.contains("CONTEXT SPILL"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn assistant_route_rejects_overflowing_quote_line_numbers() {
    let path = write_assistant_manifest();
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router(
        path.clone(),
        Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })),
    );
    let request = Request::builder()
        .method("POST")
        .uri("/api/assistant")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "fnId": "target",
                "question": "bad quote",
                "quotedRanges": [{
                    "path": "src/target.ts",
                    "startLine": 18446744073709551615u64,
                    "endLine": 18446744073709551615u64,
                    "text": "one\ntwo"
                }]
            })
            .to_string(),
        ))
        .expect("valid request");
    let response = call(app, request).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert!(body["error"]
        .as_str()
        .is_some_and(|text| text.contains("line numbers are too large")));
    assert!(prompts.lock().expect("prompt log").is_empty());
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn assistant_route_spills_overflow_with_a_readable_pointer() {
    let path = write_huge_assistant_manifest();
    let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = assistant_router(
        path.clone(),
        Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })),
    );
    let request = Request::builder()
        .method("POST")
        .uri("/api/assistant")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "fnId": "target", "question": "Explain the function." }).to_string(),
        ))
        .expect("valid request");
    let response = call(app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["context"]["sourceTruncated"], true);
    let omitted = body["context"]["omittedInline"]
        .as_array()
        .expect("omittedInline");
    assert!(omitted
        .iter()
        .any(|entry| entry.as_str() == Some("selected function `target`")));
    let spill = &body["context"]["spilled"];
    let spill_path = spill["path"].as_str().expect("spill path");
    assert!(spill_path.ends_with(".md"));
    assert!(spill["chars"].as_u64().expect("spill chars") > 45_000);
    let file = std::fs::read_to_string(spill_path).expect("spill file readable");
    assert!(
        file.contains(&"y".repeat(45_000)),
        "spill keeps the complete source"
    );
    assert!(file.contains("## [1] "));
    let prompt = prompts.lock().expect("prompt log").join("\n");
    assert!(prompt.starts_with("CONTEXT SPILL —"));
    assert!(prompt.contains(spill_path));
    assert!(prompt.contains("workspace.read_file { path: \""));
    assert!(prompt.chars().count() <= 40_000 + 64);
    assert!(
        !prompt.contains(&"y".repeat(45_000)),
        "the full source left the inline prompt"
    );
    let _ = std::fs::remove_file(spill_path);
    let _ = std::fs::remove_dir(fnscope_agent::spill::scope_dir("context"));
    let _ = std::fs::remove_file(&path);
}
