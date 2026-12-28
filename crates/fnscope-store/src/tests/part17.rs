use super::*;

fn write_file(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    fs::write(&path, body).expect("write fixture");
}

#[test]
fn create_project_adopts_existing_goal_and_skills_without_overwriting_them() {
    let dir = TestDir::new("adopt-agent-files");
    let root = dir.path().join("project");
    let goal_text = "# Ship onboarding\n\nMake signup smooth.\n\n## Constraints\n- Keep offline\n- No new deps\n";
    write_file(&root, ".agents/goals/GOAL.md", goal_text);
    let skill_text = "---\nname: domain-first\ndescription: \"Entities before flows\"\n---\n\n# Domain first\n\nStart with entities\nThen drafts\n";
    write_file(&root, ".agents/skills/domain-first/SKILL.md", skill_text);
    let builtin_owned = "---\nname: custom-builtin\ndescription: \"User owned\"\n---\n\n# Mine\n\nDo not overwrite\n";
    write_file(
        &root,
        ".agents/skills/builtin-default/SKILL.md",
        builtin_owned,
    );
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");

    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");

    assert_eq!(
        fs::read_to_string(root.join(".agents/goals/GOAL.md")).expect("goal file"),
        goal_text,
        "adoption must not rewrite the user's goal file"
    );
    let goals = store.list_goals(&root).expect("list goals");
    assert_eq!(goals.len(), 1);
    assert_eq!(goals[0].title, "Ship onboarding");
    assert!(goals[0].intent.contains("Make signup smooth."));
    assert_eq!(
        goals[0].constraints,
        vec!["Keep offline".to_owned(), "No new deps".to_owned()]
    );
    let state = store.goal_state(&root).expect("goal state");
    assert_eq!(state.active_goal_id.as_deref(), Some(goals[0].id.as_str()));

    let skills = store.list_skills(&root).expect("list skills");
    let adopted = skills
        .iter()
        .find(|skill| skill.name == "domain-first")
        .expect("disk skill adopted");
    assert_eq!(adopted.description, "Entities before flows");
    assert!(adopted.instructions.contains("Start with entities"));
    assert!(!adopted.builtin);
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/domain-first/SKILL.md")).expect("skill file"),
        skill_text,
        "adoption must leave the hand-authored skill bytes untouched"
    );
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/builtin-default/SKILL.md"))
            .expect("user builtin folder"),
        builtin_owned,
        "the builtin writer must not overwrite a user-owned folder"
    );
}

#[test]
fn listing_goals_and_skills_adopts_files_for_an_already_scanned_project() {
    let dir = TestDir::new("adopt-scanned");
    let root = dir.path().join("project");
    let goal_text = "# Existing goal\n\nKeep the scanned repo goal.";
    write_file(&root, ".agents/goals/GOAL.md", goal_text);
    let skill_text =
        "---\nname: release-check\ndescription: Checklist\n---\n\nCheck changelog first.\n";
    write_file(&root, ".agents/skills/release-check/SKILL.md", skill_text);
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .upsert_graph(&root, "demo", "Demo", "", &sample_graph())
        .expect("scan project");

    let goals = store.list_goals(&root).expect("list goals");
    assert_eq!(goals.len(), 1);
    assert_eq!(goals[0].title, "Existing goal");
    assert_eq!(
        fs::read_to_string(root.join(".agents/goals/GOAL.md")).expect("goal file"),
        goal_text
    );
    let skills = store.list_skills(&root).expect("list skills");
    assert!(skills
        .iter()
        .any(|skill| skill.name == "release-check" && !skill.builtin));
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/release-check/SKILL.md")).expect("skill file"),
        skill_text
    );
}

#[test]
fn clearing_active_goal_keeps_a_user_edited_file_but_removes_an_owned_file() {
    let (_dir, store, root) = project_with_store("goal-ownership-clear");
    store
        .create_goal(
            &root,
            "Owned",
            "Fnscope wrote this goal",
            Vec::new(),
            "test",
        )
        .expect("create goal");
    let file = root.join(".agents/goals/GOAL.md");
    let edited = "# Hand written\n\nKeep this goal on disk.\n";
    fs::write(&file, edited).expect("user edit");
    store
        .set_goal_state(&root, Some(""), None)
        .expect("clear active");
    assert_eq!(
        fs::read_to_string(&file).expect("user file preserved"),
        edited,
        "clearing the active goal must not delete a file fnscope did not write"
    );
}

#[test]
fn deleting_an_adopted_skill_keeps_the_user_authored_folder() {
    let dir = TestDir::new("adopt-delete-skill");
    let root = dir.path().join("project");
    let skill_text = "---\nname: legacy-flow\ndescription: \"Old flow\"\n---\n\n# Legacy flow\n\nKeep this workflow.\n";
    write_file(&root, ".agents/skills/legacy-flow/SKILL.md", skill_text);
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");
    let skills = store.list_skills(&root).expect("skills");
    let adopted = skills
        .iter()
        .find(|skill| skill.name == "legacy-flow")
        .expect("adopted skill");
    assert!(store.delete_skill(&root, &adopted.id).expect("delete row"));
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/legacy-flow/SKILL.md"))
            .expect("user folder preserved"),
        skill_text
    );
    assert!(store
        .list_skills(&root)
        .expect("relists")
        .iter()
        .all(|skill| skill.id != adopted.id));
}

#[test]
fn creating_a_skill_rejects_a_name_already_owned_by_a_disk_skill() {
    let dir = TestDir::new("adopt-create-collision");
    let root = dir.path().join("project");
    let skill_text = "---\nname: domain-first\n---\n\n# Domain first\n\nOriginal instructions\n";
    write_file(&root, ".agents/skills/domain-first/SKILL.md", skill_text);
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");
    assert!(store
        .create_skill(&root, "Domain first", "", "Replacement instructions")
        .is_err());
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/domain-first/SKILL.md")).expect("skill file"),
        skill_text
    );
}
