use super::*;

#[tokio::test]
async fn goal_and_skill_routes_are_disk_first_for_edits_deletes_and_writes() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-disk-first-routes-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}");
    let root = dir.join("demo");
    let goal_file = root.join(".agents/goals/GOAL.md");

    let created = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/goals"),
            Some(json!({
                "title": "Book rooms",
                "intent": "Let guests reserve rooms",
                "constraints": []
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);
    let created = body_json(created).await;
    let goal_id = created["goal"]["id"].as_str().expect("goal id").to_owned();
    assert!(goal_file.is_file(), "UI goal creation writes disk first");
    let disk_edit = "# Fresh direction\n\nShip the new thing.\n";
    std::fs::write(&goal_file, disk_edit).expect("edit goal on disk");

    let listed = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/goals"), None),
        )
        .await,
    )
    .await;
    assert_eq!(listed["goals"][0]["title"], "Fresh direction");
    assert_eq!(listed["goals"][0]["intent"], "Ship the new thing.");
    assert_eq!(listed["goals"][0]["revision"], 2);
    assert_eq!(
        std::fs::read_to_string(&goal_file).expect("goal file kept"),
        disk_edit
    );

    let files = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/files"), None),
        )
        .await,
    )
    .await;
    assert!(files["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["path"] == ".agents/goals/GOAL.md"));

    let updated = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/goals/{goal_id}"),
            Some(json!({ "intent": "Ship the next thing." })),
        ),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    assert!(std::fs::read_to_string(&goal_file)
        .expect("goal file after UI edit")
        .contains("Ship the next thing."));

    let deleted = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/goals/{goal_id}"), None),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    assert!(!goal_file.exists());
    let empty = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/goals"), None),
        )
        .await,
    )
    .await;
    assert_eq!(empty["goals"].as_array().unwrap().len(), 0);
    assert!(empty["state"]["activeGoalId"].is_null());

    let skill_created = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("{base}/skills"),
            Some(json!({
                "name": "Domain first",
                "description": "entities before flows",
                "instructions": "Start with entities"
            })),
        ),
    )
    .await;
    assert_eq!(skill_created.status(), StatusCode::OK);
    let skill_id = body_json(skill_created).await["id"]
        .as_str()
        .expect("skill id")
        .to_owned();
    let skill_file = root.join(".agents/skills/domain-first/SKILL.md");
    assert!(skill_file.is_file(), "UI skill creation writes disk first");
    std::fs::write(
        &skill_file,
        "---\nname: domain-first\ndescription: \"Disk edit\"\n---\n\n# Domain first\n\nDisk instructions\n",
    )
    .expect("edit skill on disk");

    let skills = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/skills"), None),
        )
        .await,
    )
    .await;
    let custom = skills["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|skill| skill["id"] == skill_id.as_str())
        .expect("reconciled skill");
    assert_eq!(custom["description"], "Disk edit");
    assert!(custom["instructions"]
        .as_str()
        .unwrap()
        .contains("Disk instructions"));

    std::fs::remove_dir_all(root.join(".agents/skills/domain-first")).expect("disk delete");
    let skills = body_json(
        call(
            app.clone(),
            schema_request("GET", &format!("{base}/skills"), None),
        )
        .await,
    )
    .await;
    assert!(skills["skills"]
        .as_array()
        .unwrap()
        .iter()
        .all(|skill| skill["id"] != skill_id.as_str()));
    assert_eq!(skills["activeSkillId"], "builtin-default");
    assert!(!root.join(".agents/skills/domain-first").exists());

    let _ = std::fs::remove_dir_all(&dir);
}
