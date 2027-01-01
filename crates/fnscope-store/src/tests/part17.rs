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
fn disk_goal_edits_and_deletions_win_and_are_never_recreated_on_read() {
    let (_dir, store, root) = project_with_store("goal-disk-first");
    let goal = store
        .create_goal(
            &root,
            "Book rooms",
            "Let guests reserve rooms",
            Vec::new(),
            "test",
        )
        .expect("create goal");
    let file = root.join(".agents/goals/GOAL.md");
    assert!(file.exists());

    let edited = "# Fresh direction\n\nShip the new thing.\n\n## Constraints\n- Stay local\n";
    fs::write(&file, edited).expect("user edit on disk");
    let listed = store.list_goals(&root).expect("list adopts disk edit");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, goal.id);
    assert_eq!(listed[0].title, "Fresh direction");
    assert_eq!(listed[0].intent, "Ship the new thing.");
    assert_eq!(listed[0].constraints, vec!["Stay local".to_owned()]);
    assert_eq!(listed[0].revision, 2, "disk edit becomes a revision");
    assert_eq!(fs::read_to_string(&file).expect("disk bytes kept"), edited);

    let updated = store
        .update_goal(
            &root,
            &goal.id,
            "Fresh direction",
            "Ship the next thing.",
            vec!["Stay local".to_owned()],
            "user",
            "ui edit",
        )
        .expect("update")
        .expect("goal");
    assert_eq!(updated.revision, 3);
    let disk_after_update = fs::read_to_string(&file).expect("file written by UI edit");
    assert!(disk_after_update.contains("Ship the next thing."));
    assert_eq!(
        store.get_goal(&root, &goal.id).unwrap().unwrap().intent,
        "Ship the next thing."
    );

    fs::remove_file(&file).expect("delete goal file on disk");
    assert!(store
        .list_goals(&root)
        .expect("list after delete")
        .is_empty());
    assert!(
        !file.exists(),
        "a disk deletion must not be silently recreated by reads"
    );
    assert!(store.get_goal(&root, &goal.id).expect("get").is_none());
    let state = store.goal_state(&root).expect("state");
    assert!(state.active_goal_id.is_none());
    assert!(store.list_goals(&root).expect("list again").is_empty());
    assert!(!file.exists());
}

#[test]
fn clearing_active_goal_removes_the_canonical_goal_file() {
    let (_dir, store, root) = project_with_store("goal-clear-file");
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
    fs::write(&file, "# Hand written\n\nKeep this goal on disk.\n").expect("user edit");
    store
        .set_goal_state(&root, Some(""), None)
        .expect("clear active");
    assert!(!file.exists(), "clearing active removes GOAL.md");
}

#[test]
fn disk_skill_edits_and_deletions_win_and_ui_writes_disk_first() {
    let (_dir, store, root) = project_with_store("skill-disk-first");
    let skill = store
        .create_skill(
            &root,
            "Domain first",
            "entities before flows",
            "Start with entities\nThen drafts",
        )
        .expect("create skill");
    store
        .set_goal_state(&root, None, Some(&skill.id))
        .expect("activate skill");
    let file = root.join(".agents/skills/domain-first/SKILL.md");
    assert!(file.is_file(), "UI creation writes the skill file first");
    let original = fs::read_to_string(&file).expect("skill file");

    let edited = "---\nname: domain-first\ndescription: \"Edited on disk\"\n---\n\n# Domain first\n\nEdited instructions\n";
    fs::write(&file, edited).expect("user edit on disk");
    let listed = store.list_skills(&root).expect("list skills");
    let adopted = listed
        .iter()
        .find(|entry| entry.id == skill.id)
        .expect("cached skill updated");
    assert_eq!(adopted.description, "Edited on disk");
    assert!(adopted.instructions.contains("Edited instructions"));
    assert!(!adopted.instructions.contains("Start with entities"));
    assert_eq!(fs::read_to_string(&file).expect("disk bytes kept"), edited);

    let updated = store
        .update_skill(
            &root,
            &skill.id,
            "Domain first v2",
            "better",
            "Entities, then patches",
        )
        .expect("update")
        .expect("skill");
    assert_eq!(updated.name, "Domain first v2");
    let renamed = root.join(".agents/skills/domain-first-v2/SKILL.md");
    assert!(renamed.is_file(), "UI update writes the new skill file");
    let renamed_text = fs::read_to_string(&renamed).expect("renamed file");
    assert!(renamed_text.contains("Entities, then patches"));
    assert!(!file.exists(), "old folder removed on explicit rename");

    fs::remove_dir_all(root.join(".agents/skills/domain-first-v2")).expect("disk delete");
    let after_delete = store.list_skills(&root).expect("list after disk delete");
    assert!(after_delete.iter().all(|entry| entry.id != skill.id));
    assert!(
        !root.join(".agents/skills/domain-first-v2").exists(),
        "reading skills must not recreate a deleted folder"
    );
    assert_eq!(
        store.goal_state(&root).expect("state").active_skill_id,
        DEFAULT_SKILL_ID,
        "deleting the active skill resets metadata to the builtin"
    );
    let _ = original;

    let removable = store
        .create_skill(&root, "Release check", "", "Check changelog")
        .expect("create second skill");
    assert!(root.join(".agents/skills/release-check/SKILL.md").is_file());
    assert!(store.delete_skill(&root, &removable.id).expect("delete"));
    assert!(
        !root.join(".agents/skills/release-check").exists(),
        "explicit UI delete removes the canonical skill folder"
    );
}

#[test]
fn adopted_goal_and_skill_folders_are_deleted_explicitly_without_ignore_markers() {
    let dir = TestDir::new("adopt-delete");
    let root = dir.path().join("project");
    let goal_text = "# Ship onboarding\n\nMake signup smooth.\n";
    write_file(&root, ".agents/goals/GOAL.md", goal_text);
    let skill_text = "---\nname: legacy-flow\ndescription: \"Old flow\"\n---\n\n# Legacy flow\n\nKeep this workflow.\n";
    write_file(&root, ".agents/skills/legacy-flow/SKILL.md", skill_text);
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&root, &sample_blueprint())
        .expect("create project");

    let goals = store.list_goals(&root).expect("goals");
    assert_eq!(goals.len(), 1);
    assert!(store.delete_goal(&root, &goals[0].id).expect("delete goal"));
    assert!(!root.join(".agents/goals/GOAL.md").exists());
    assert!(!root.join(".agents/goals/.fnscope-ignored").exists());
    assert!(store.list_goals(&root).expect("relists").is_empty());

    let skills = store.list_skills(&root).expect("skills");
    let adopted = skills
        .iter()
        .find(|skill| skill.name == "legacy-flow")
        .expect("adopted skill");
    assert!(store.delete_skill(&root, &adopted.id).expect("delete row"));
    assert!(!root.join(".agents/skills/legacy-flow").exists());
    assert!(!root
        .join(".agents/skills/legacy-flow/.fnscope-ignored")
        .exists());
    assert!(store
        .list_skills(&root)
        .expect("relists")
        .iter()
        .all(|skill| skill.id != adopted.id && skill.name != "legacy-flow"));
}

#[test]
fn non_slug_adopted_skill_folder_renames_on_explicit_update() {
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
    let renamed = store
        .update_skill(
            &root,
            &adopted.id,
            "Renamed flow",
            "Moved",
            "Keep this flow v3.",
        )
        .expect("rename")
        .expect("skill");
    assert_eq!(renamed.name, "Renamed flow");
    assert!(root.join(".agents/skills/renamed-flow/SKILL.md").is_file());
    assert!(!root.join(".agents/skills/MySkill").exists());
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
