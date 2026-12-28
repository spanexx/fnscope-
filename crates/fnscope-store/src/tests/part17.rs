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
    assert!(
        !root.join(".agents/goals/.fnscope-owner").exists(),
        "adoption must not claim an existing goal file as fnscope-owned"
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
    store
        .set_goal_state(&root, Some(""), None)
        .expect("clear active goal");
    assert_eq!(
        fs::read_to_string(root.join(".agents/goals/GOAL.md")).expect("goal preserved"),
        goal_text,
        "clearing the active goal must keep an adopted user-owned goal file"
    );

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
    let goal_text = "\u{feff}# Existing goal\n\nKeep the scanned repo goal.";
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
fn canonical_text_user_skill_stays_unowned_after_adoption_and_delete() {
    let dir = TestDir::new("adopt-canonical-skill");
    let root = dir.path().join("project");
    let skill_text = "---\nname: canonical-skill\ndescription: \"Canonical\"\n---\n\n# canonical-skill\n\nDo this\n";
    write_file(&root, ".agents/skills/canonical-skill/SKILL.md", skill_text);
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");
    let skills = store.list_skills(&root).expect("skills");
    let adopted = skills
        .iter()
        .find(|skill| skill.name == "canonical-skill")
        .expect("adopted skill");
    assert!(
        !root
            .join(".agents/skills/canonical-skill/.fnscope-owner")
            .exists(),
        "adoption must not claim a canonical-text user skill"
    );
    assert!(store.delete_skill(&root, &adopted.id).expect("delete row"));
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/canonical-skill/SKILL.md"))
            .expect("user folder preserved"),
        skill_text
    );
    assert!(store
        .list_skills(&root)
        .expect("relists")
        .iter()
        .all(|skill| skill.name != "canonical-skill"));
}

#[test]
fn deleting_adopted_goal_preserves_file_and_stays_dismissed_until_edited() {
    let dir = TestDir::new("adopt-delete-goal");
    let root = dir.path().join("project");
    let goal_text = "# Ship onboarding\n\nMake signup smooth.\n\n## Constraints\n- Keep offline\n";
    write_file(&root, ".agents/goals/GOAL.md", goal_text);
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");
    let goals = store.list_goals(&root).expect("goals");
    assert_eq!(goals.len(), 1);
    assert!(store.delete_goal(&root, &goals[0].id).expect("delete goal"));
    assert_eq!(
        fs::read_to_string(root.join(".agents/goals/GOAL.md")).expect("goal preserved"),
        goal_text
    );
    assert!(
        root.join(".agents/goals/.fnscope-ignored").exists(),
        "explicit delete must dismiss the unowned goal file"
    );
    assert!(
        store.list_goals(&root).expect("relists").is_empty(),
        "a dismissed goal file must not be re-adopted"
    );
    let edited = "# Fresh direction\n\nShip the new thing.\n";
    fs::write(root.join(".agents/goals/GOAL.md"), edited).expect("user edit");
    let re_adopted = store.list_goals(&root).expect("re-adopts edited file");
    assert_eq!(re_adopted.len(), 1);
    assert_eq!(re_adopted[0].title, "Fresh direction");
    assert_eq!(
        fs::read_to_string(root.join(".agents/goals/GOAL.md")).expect("edited file kept"),
        edited
    );
    assert!(store
        .delete_goal(&root, &re_adopted[0].id)
        .expect("delete re-adopted goal"));
    assert!(root.join(".agents/goals/.fnscope-ignored").exists());
    let recreated = store
        .create_goal(
            &root,
            "Fresh direction",
            "Ship the new thing.",
            Vec::new(),
            "recreate",
        )
        .expect("recreate goal with the same body");
    assert_eq!(recreated.title, "Fresh direction");
    assert!(
        !root.join(".agents/goals/.fnscope-ignored").exists(),
        "explicit goal creation takes over and clears dismissal"
    );
    assert!(root.join(".agents/goals/.fnscope-owner").exists());
    assert!(store
        .delete_goal(&root, &recreated.id)
        .expect("delete owned goal"));
    assert!(
        !root.join(".agents/goals/GOAL.md").exists(),
        "an owned goal file is removed on delete"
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
    assert!(root
        .join(".agents/skills/legacy-flow/.fnscope-ignored")
        .exists());
    assert!(store
        .list_skills(&root)
        .expect("relists")
        .iter()
        .all(|skill| skill.id != adopted.id && skill.name != "legacy-flow"));
    let edited = skill_text.replace("Keep this workflow.", "Edited by the user.");
    fs::write(root.join(".agents/skills/legacy-flow/SKILL.md"), &edited).expect("user edit");
    assert!(store
        .list_skills(&root)
        .expect("re-adopts edited skill")
        .iter()
        .any(|skill| skill.name == "legacy-flow"));
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/legacy-flow/SKILL.md"))
            .expect("edited skill kept"),
        edited
    );
}

#[test]
fn non_slug_adopted_skill_folder_is_dismissed_on_delete_or_rename() {
    let dir = TestDir::new("adopt-non-slug-skill");
    let root = dir.path().join("project");
    let skill_text = "---\nname: MySkill\ndescription: \"Mixed case folder\"\n---\n\n# MySkill\n\nKeep this flow.\n";
    write_file(&root, ".agents/skills/MySkill/SKILL.md", skill_text);
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");
    let adopted = store
        .list_skills(&root)
        .expect("skills")
        .into_iter()
        .find(|skill| !skill.builtin)
        .expect("adopted skill");
    assert_eq!(adopted.name, "MySkill");
    assert!(store.delete_skill(&root, &adopted.id).expect("delete row"));
    assert_eq!(
        fs::read_to_string(root.join(".agents/skills/MySkill/SKILL.md")).expect("raw folder kept"),
        skill_text
    );
    assert!(root
        .join(".agents/skills/MySkill/.fnscope-ignored")
        .exists());
    assert!(store
        .list_skills(&root)
        .expect("relists")
        .iter()
        .all(|skill| skill.name != "MySkill"));

    let renamed_text = skill_text.replace("Keep this flow.", "Keep this flow v2.");
    write_file(&root, ".agents/skills/MySkill/SKILL.md", &renamed_text);
    let readopted = store
        .list_skills(&root)
        .expect("re-adopts edited file")
        .into_iter()
        .find(|skill| skill.name == "MySkill")
        .expect("readopted");
    let renamed = store
        .update_skill(
            &root,
            &readopted.id,
            "Renamed flow",
            "Moved",
            "Keep this flow v3.",
        )
        .expect("rename")
        .expect("skill");
    assert_eq!(renamed.name, "Renamed flow");
    assert!(root
        .join(".agents/skills/MySkill/.fnscope-ignored")
        .exists());
    assert!(store
        .list_skills(&root)
        .expect("relists after rename")
        .iter()
        .all(|skill| skill.name != "MySkill"));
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
