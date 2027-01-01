use super::*;

fn raw_request(method: &str, uri: &str, content_type: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body.to_owned()))
        .expect("valid raw request")
}

#[tokio::test]
async fn strategy_manifest_routes_validate_archive_detach_and_expose_status() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-strategy-routes-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}");
    let root = dir.join("demo");
    let strategy_file = root.join(".agents/strategy.yaml");

    let default_status = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/strategy"), None),
        )
        .await,
    )
    .await;
    assert_eq!(default_status["manifest"]["source"], "default");
    assert_eq!(default_status["manifest"]["valid"], true);
    assert_eq!(default_status["manifest"]["present"], false);
    assert_eq!(
        default_status["state"]["activeStrategyId"],
        "feature-pipeline"
    );
    assert!(default_status["archivedSkills"]
        .as_array()
        .unwrap()
        .is_empty());

    let invalid_yaml = "schemaVersion: 2\nid: broken\nname: Broken\nroutes:\n  new_feature:\n    skill: feature-pipeline\n  bug_or_gap:\n    skill: surgical-change\n";
    let rejected = call(
        app.clone(),
        raw_request(
            "PUT",
            &format!("{base}/strategy"),
            "text/yaml",
            invalid_yaml,
        ),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    let rejected = body_json(rejected).await;
    assert!(rejected["error"]
        .as_str()
        .unwrap_or_default()
        .contains("schemaVersion"));
    assert!(!strategy_file.exists());

    let skill_folder = root.join(".agents/skills/team-plan");
    std::fs::create_dir_all(&skill_folder).expect("skill folder");
    std::fs::write(
        skill_folder.join("SKILL.md"),
        "---\nname: team-plan\ndescription: \"Team planning\"\n---\n\n# Team plan\n\nPlan in team batches.\n",
    )
    .expect("skill file");
    let manifest = json!({
        "schemaVersion": 1,
        "id": "team-flow",
        "name": "Team Flow",
        "description": "Custom route workflow",
        "routes": {
            "new_feature": {
                "skill": "team-plan",
                "required_docs": ["GRILL", "PRD-TRD", "IMPL"]
            },
            "bug_or_gap": { "skill": "surgical-change", "sync_docs": true }
        },
        "supporting_skills": ["team-plan", "tdd"]
    });
    let saved = call(
        app.clone(),
        schema_request("PUT", &format!("{base}/strategy"), Some(manifest.clone())),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = body_json(saved).await;
    assert_eq!(saved["ok"], true);
    assert_eq!(saved["manifest"]["source"], "project");
    assert_eq!(saved["manifest"]["valid"], true);
    assert_eq!(saved["manifest"]["present"], true);
    assert_eq!(saved["manifest"]["manifest"]["id"], "team-flow");
    assert_eq!(saved["state"]["activeStrategyId"], "team-flow");
    assert_eq!(saved["manifest"]["resolvedSkills"][0]["slug"], "team-plan");
    assert!(strategy_file.is_file());
    assert!(std::fs::read_to_string(&strategy_file)
        .expect("manifest file")
        .contains("id: team-flow"));

    let listed = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("/api/strategies?scopeId={scope_id}"), None),
        )
        .await,
    )
    .await;
    assert_eq!(listed["activeStrategyId"], "team-flow");
    assert_eq!(listed["manifest"]["source"], "project");
    let listed_strategy = listed["strategies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "team-flow")
        .expect("manifest strategy in list");
    assert_eq!(listed_strategy["source"], "project");
    assert_eq!(
        listed_strategy["routes"]["new_feature"]["skill"],
        "team-plan"
    );
    assert_eq!(
        listed_strategy["supportingSkills"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let goal = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/goals"),
            Some(json!({
                "title": "Book rooms",
                "intent": "Let guests reserve rooms"
            })),
        ),
    )
    .await;
    assert_eq!(goal.status(), StatusCode::OK);

    let bad_plan = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/plans"),
            Some(json!({
                "skillId": "builtin-default",
                "title": "Wrong skill",
                "patches": [{ "title": "First" }]
            })),
        ),
    )
    .await;
    assert_eq!(bad_plan.status(), StatusCode::BAD_REQUEST);
    let bad_plan = body_json(bad_plan).await;
    let error = bad_plan["error"].as_str().unwrap_or_default();
    assert!(error.contains("not allowed by active strategy `team-flow`"));
    assert!(error.contains("team-plan"));
    assert!(error.contains("supporting_skills"));

    let planned = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/plans"),
            Some(json!({
                "skillId": "team-plan",
                "title": "Team plan",
                "patches": [{ "id": "p1", "title": "Work" }]
            })),
        ),
    )
    .await;
    assert_eq!(planned.status(), StatusCode::OK);
    let planned = body_json(planned).await;
    let custom_skill_id = planned["skillId"]
        .as_str()
        .expect("plan skill id")
        .to_owned();
    assert!(custom_skill_id.starts_with("skill_"), "{custom_skill_id}");

    let explicit = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/goal-state"),
            Some(json!({ "activeStrategyId": "surgical-change" })),
        ),
    )
    .await;
    assert_eq!(explicit.status(), StatusCode::OK);
    assert_eq!(
        body_json(explicit).await["activeStrategyId"],
        "surgical-change"
    );

    let validated = body_json(
        call(
            app.clone(),
            raw_request(
                "POST",
                &format!("{base}/strategy/validate"),
                "text/yaml",
                invalid_yaml,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(validated["ok"], true);
    assert_eq!(validated["manifest"]["valid"], false);
    assert!(validated["manifest"]["error"]
        .as_str()
        .unwrap_or_default()
        .contains("schemaVersion"));

    let replacement = json!({
        "schemaVersion": 1,
        "id": "team-flow-2",
        "name": "Team Flow 2",
        "description": "Replacement workflow",
        "routes": {
            "new_feature": {
                "skill": "feature-pipeline",
                "required_docs": ["GRILL", "PRD-TRD", "IMPL"]
            },
            "bug_or_gap": { "skill": "surgical-change", "sync_docs": true }
        },
        "supporting_skills": ["tdd"]
    });
    let replaced = body_json(
        call(
            app.clone(),
            schema_request("PUT", &format!("{base}/strategy"), Some(replacement)),
        )
        .await,
    )
    .await;
    assert_eq!(replaced["replaced"], true);
    assert_eq!(replaced["state"]["activeStrategyId"], "surgical-change");
    let archived = replaced["archivedSkills"]
        .as_array()
        .expect("archived skills");
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0]["id"], custom_skill_id.as_str());
    assert_eq!(archived[0]["archived"], true);
    assert!(skill_folder.join("SKILL.md").is_file());
    assert!(skill_folder.join(".fnscope-archived").is_file());

    let active_skills = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/skills"), None),
        )
        .await,
    )
    .await;
    assert!(!active_skills["skills"]
        .as_array()
        .unwrap()
        .iter()
        .any(|skill| skill["id"] == custom_skill_id.as_str()));
    let archived_list = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/skills/archived"), None),
        )
        .await,
    )
    .await;
    assert_eq!(
        archived_list["archivedSkills"][0]["id"],
        custom_skill_id.as_str()
    );

    let ghost_manifest = json!({
        "schemaVersion": 1,
        "id": "ghost-flow",
        "name": "Ghost Flow",
        "routes": {
            "new_feature": { "skill": "ghost-skill" },
            "bug_or_gap": { "skill": "surgical-change" }
        },
        "supporting_skills": []
    });
    let ghost = call(
        app.clone(),
        schema_request("PUT", &format!("{base}/strategy"), Some(ghost_manifest)),
    )
    .await;
    assert_eq!(ghost.status(), StatusCode::BAD_REQUEST);
    assert!(body_json(ghost).await["error"]
        .as_str()
        .unwrap_or_default()
        .contains("ghost-skill"));

    let detached = body_json(
        call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/strategy"), None),
        )
        .await,
    )
    .await;
    assert_eq!(detached["ok"], true);
    assert_eq!(detached["detached"], true);
    assert_eq!(detached["manifest"]["source"], "default");
    assert_eq!(detached["state"]["activeStrategyId"], "feature-pipeline");
    assert!(!strategy_file.exists());
    assert!(skill_folder.join(".fnscope-archived").is_file());

    let after = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/strategy"), None),
        )
        .await,
    )
    .await;
    assert_eq!(after["manifest"]["source"], "default");
    assert_eq!(after["manifest"]["present"], false);
    assert_eq!(after["archivedSkills"][0]["id"], custom_skill_id.as_str());

    let protected = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/skills/feature-pipeline"), None),
    )
    .await;
    assert_eq!(protected.status(), StatusCode::BAD_REQUEST);

    let deleted = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/skills/{custom_skill_id}"), None),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    assert!(!skill_folder.exists());
    let empty = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/skills/archived"), None),
        )
        .await,
    )
    .await;
    assert!(empty["archivedSkills"].as_array().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
