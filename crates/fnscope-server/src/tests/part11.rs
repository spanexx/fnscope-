use super::*;

#[tokio::test]
async fn goal_skill_plan_routes_round_trip_and_map_errors() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-goal-routes-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}");

    let empty = call(
        app.clone(),
        schema_request("GET", &format!("{base}/goals"), None),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::OK);
    let empty = body_json(empty).await;
    assert_eq!(empty["goals"].as_array().unwrap().len(), 0);
    assert!(empty["state"]["activeGoalId"].is_null());
    assert_eq!(empty["state"]["activeSkillId"], "builtin-default");

    let created = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/goals"),
            Some(json!({
                "title": "Book rooms",
                "intent": "Let guests reserve rooms",
                "constraints": ["No overbooking"]
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);
    let created = body_json(created).await;
    let goal_id = created["goal"]["id"].as_str().expect("goal id").to_owned();
    assert_eq!(created["goal"]["revision"], 1);
    assert_eq!(created["state"]["activeGoalId"], goal_id);

    let listed = call(
        app.clone(),
        schema_request("GET", &format!("{base}/goals"), None),
    )
    .await;
    let listed = body_json(listed).await;
    assert_eq!(listed["goals"].as_array().unwrap().len(), 1);

    let edited = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/goals/{goal_id}"),
            Some(json!({ "intent": "Guests reserve rooms and see confirmation" })),
        ),
    )
    .await;
    assert_eq!(edited.status(), StatusCode::OK);
    let edited = body_json(edited).await;
    assert_eq!(edited["revision"], 2);
    assert_eq!(
        edited["intent"],
        "Guests reserve rooms and see confirmation"
    );

    // The agent tool writes proposals through the store; the user approves or rejects by route.
    let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("shared store");
    let project_root = dir.join("demo");
    let proposal = store
        .propose_goal_edit(
            &project_root,
            &goal_id,
            None,
            Some("Guests reserve rooms, see availability and pay"),
            None,
            "agent proposal",
        )
        .expect("propose")
        .expect("revision");
    assert_eq!(proposal.revision, 3);
    let approved = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/goals/{goal_id}/revisions/3/approve"),
            None,
        ),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    let approved = body_json(approved).await;
    assert_eq!(approved["revision"], 3);
    assert_eq!(
        approved["intent"],
        "Guests reserve rooms, see availability and pay"
    );
    assert_eq!(
        body_json(
            call(
                app.clone(),
                schema_request(
                    "POST",
                    &format!("{base}/goals/{goal_id}/revisions/3/approve"),
                    None,
                ),
            )
            .await
        )
        .await["error"],
        "proposed goal revision not found"
    );

    let proposal = store
        .propose_goal_edit(
            &project_root,
            &goal_id,
            None,
            Some("A rejected rewrite"),
            None,
            "try again",
        )
        .expect("propose")
        .expect("revision");
    let rejected = call(
        app.clone(),
        schema_request(
            "POST",
            &format!(
                "{base}/goals/{goal_id}/revisions/{}/reject",
                proposal.revision
            ),
            None,
        ),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::OK);
    assert_eq!(body_json(rejected).await["status"], "rejected");
    let detail = call(
        app.clone(),
        schema_request("GET", &format!("{base}/goals/{goal_id}"), None),
    )
    .await;
    let detail = body_json(detail).await;
    assert_eq!(
        detail["goal"]["intent"],
        "Guests reserve rooms, see availability and pay"
    );
    assert_eq!(detail["revisions"].as_array().unwrap().len(), 4);
    assert!(detail["areas"].as_array().unwrap().len() >= 2);

    let skills = call(
        app.clone(),
        schema_request("GET", &format!("{base}/skills"), None),
    )
    .await;
    let skills = body_json(skills).await;
    assert_eq!(skills["skills"][0]["id"], "builtin-default");
    assert_eq!(skills["skills"][0]["builtin"], true);

    let created_skill = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/skills"),
            Some(json!({
                "name": "Domain first",
                "description": "entities before flows",
                "instructions": "Start with schemas, then drafts, then code"
            })),
        ),
    )
    .await;
    assert_eq!(created_skill.status(), StatusCode::OK);
    let created_skill = body_json(created_skill).await;
    let skill_id = created_skill["id"].as_str().expect("skill id").to_owned();

    let selected = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/goal-state"),
            Some(json!({ "activeSkillId": skill_id })),
        ),
    )
    .await;
    assert_eq!(selected.status(), StatusCode::OK);
    assert_eq!(body_json(selected).await["activeSkillId"], skill_id);

    let updated_skill = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/skills/{skill_id}"),
            Some(json!({
                "name": "Domain first v2",
                "description": "entities before flows",
                "instructions": "Entities, then patches"
            })),
        ),
    )
    .await;
    assert_eq!(updated_skill.status(), StatusCode::OK);
    assert_eq!(body_json(updated_skill).await["name"], "Domain first v2");

    let builtin_edit = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/skills/builtin-default"),
            Some(json!({ "name": "X", "instructions": "Y" })),
        ),
    )
    .await;
    assert_eq!(builtin_edit.status(), StatusCode::BAD_REQUEST);
    let builtin_delete = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/skills/builtin-default"), None),
    )
    .await;
    assert_eq!(builtin_delete.status(), StatusCode::BAD_REQUEST);

    let saved_plan = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("{base}/plans"),
                Some(json!({
                    "title": "Reservations plan",
                    "summary": "Schema then draft then code",
                    "patches": [
                        { "id": "patch_schema", "title": "Add reservation schema", "summary": "dates and guest", "goalRefs": ["Guests reserve rooms"] },
                        { "id": "patch_flow", "title": "Draft create reservation", "dependsOn": ["patch_schema"] }
                    ]
                })),
            ),
        )
        .await;
    assert_eq!(saved_plan.status(), StatusCode::OK);
    let saved_plan = body_json(saved_plan).await;
    let plan_id = saved_plan["id"].as_str().expect("plan id").to_owned();
    assert_eq!(saved_plan["goalId"], goal_id);
    assert_eq!(saved_plan["goalRevision"], 3);
    assert_eq!(saved_plan["skillId"], "feature-pipeline");
    assert_eq!(saved_plan["patches"].as_array().unwrap().len(), 2);
    assert_eq!(saved_plan["patches"][1]["dependsOn"][0], "patch_schema");
    assert_eq!(
        saved_plan["patches"][0]["goalRefs"][0]["quote"],
        "Guests reserve rooms"
    );

    let bad_plan = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/plans"),
            Some(json!({
                "title": "Broken",
                "patches": [{ "title": "Ghost schema", "schemaIds": ["schema_missing"] }]
            })),
        ),
    )
    .await;
    assert_eq!(bad_plan.status(), StatusCode::BAD_REQUEST);
    let bad_quote = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/plans"),
            Some(json!({
                "title": "Bad quote",
                "patches": [{ "title": "Ghost", "goalRefs": ["Not in the goal"] }]
            })),
        ),
    )
    .await;
    assert_eq!(bad_quote.status(), StatusCode::BAD_REQUEST);

    let plans = call(
        app.clone(),
        schema_request("GET", &format!("{base}/plans?goalId={goal_id}"), None),
    )
    .await;
    assert_eq!(plans.status(), StatusCode::OK);
    assert_eq!(body_json(plans).await["plans"].as_array().unwrap().len(), 1);
    let one_plan = call(
        app.clone(),
        schema_request("GET", &format!("{base}/plans/{plan_id}"), None),
    )
    .await;
    assert_eq!(one_plan.status(), StatusCode::OK);
    assert_eq!(body_json(one_plan).await["title"], "Reservations plan");

    let deleted_plan = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/plans/{plan_id}"), None),
    )
    .await;
    assert_eq!(deleted_plan.status(), StatusCode::OK);
    let missing_plan = call(
        app.clone(),
        schema_request("GET", &format!("{base}/plans/{plan_id}"), None),
    )
    .await;
    assert_eq!(missing_plan.status(), StatusCode::NOT_FOUND);

    let deleted_skill = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/skills/{skill_id}"), None),
    )
    .await;
    assert_eq!(deleted_skill.status(), StatusCode::OK);
    let state = call(
        app.clone(),
        schema_request("GET", &format!("{base}/goal-state"), None),
    )
    .await;
    assert_eq!(body_json(state).await["activeSkillId"], "builtin-default");
    let strategy = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/goal-state"),
            Some(json!({ "activeStrategyId": "surgical-change" })),
        ),
    )
    .await;
    assert_eq!(strategy.status(), StatusCode::OK);
    assert_eq!(
        body_json(strategy).await["activeStrategyId"],
        "surgical-change"
    );
    let bad_strategy = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/goal-state"),
            Some(json!({ "activeStrategyId": "ghost-flow" })),
        ),
    )
    .await;
    assert_eq!(bad_strategy.status(), StatusCode::BAD_REQUEST);
    let listed_strategies = call(
        app.clone(),
        schema_request("GET", &format!("/api/strategies?scopeId={scope_id}"), None),
    )
    .await;
    assert_eq!(listed_strategies.status(), StatusCode::OK);
    let listed_strategies = body_json(listed_strategies).await;
    assert_eq!(listed_strategies["activeStrategyId"], "surgical-change");
    assert!(listed_strategies["strategies"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == "feature-pipeline"));

    let bad_goal = call(
        app.clone(),
        schema_request("POST", &format!("{base}/goals"), Some(json!({}))),
    )
    .await;
    assert_eq!(bad_goal.status(), StatusCode::BAD_REQUEST);
    let deleted_goal = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/goals/{goal_id}"), None),
    )
    .await;
    assert_eq!(deleted_goal.status(), StatusCode::OK);
    let goals = call(
        app.clone(),
        schema_request("GET", &format!("{base}/goals"), None),
    )
    .await;
    assert_eq!(body_json(goals).await["goals"].as_array().unwrap().len(), 0);
    let unknown_scope = call(
        app,
        schema_request("GET", "/api/scopes/no-such-scope/goals", None),
    )
    .await;
    assert_eq!(unknown_scope.status(), StatusCode::NOT_FOUND);

    let _ = std::fs::remove_dir_all(&dir);
}
