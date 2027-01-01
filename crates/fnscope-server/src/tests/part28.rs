use super::*;

#[tokio::test]
async fn opening_a_file_reports_the_scanned_folder_and_relative_file() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-open-file-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("hello.ts");
    std::fs::write(&file, "export function hello() { return 1; }\n").expect("source file");
    let app = workspace::workspace_router(store_workspace_config(&dir));
    let opened = call(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/workspace/open")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "path": file.to_string_lossy() }).to_string(),
            ))
            .expect("valid open request"),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    let body = body_json(opened).await;
    assert_eq!(body["file"], "hello.ts");
    assert!(body["scopeId"].as_str().is_some());
    assert!(body["folderPath"].as_str().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
