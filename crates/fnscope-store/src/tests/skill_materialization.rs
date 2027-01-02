use super::*;

#[test]
fn list_and_get_skills_leave_filesystem_untouched_for_builtins() {
    let (_dir, store, root) = project_with_store("builtin-read-only");
    assert!(!root.join(".agents").exists());
    let listed = store.list_skills(&root).expect("list skills");
    assert_eq!(listed.len(), fnscope_model::builtin_skills().len());
    assert!(!root.join(".agents").exists(), "list_skills wrote files");
    for id in [
        DEFAULT_SKILL_ID,
        fnscope_model::CLI_SKILL_ID,
        fnscope_model::MCP_SKILL_ID,
        fnscope_model::CODE_SKILL_ID,
        "feature-pipeline",
        "tdd",
    ] {
        let skill = store.get_skill(&root, id).expect("get skill").expect(id);
        assert!(skill.builtin, "{id}");
        assert!(
            !root.join(".agents").exists(),
            "get_skill({id}) wrote files"
        );
    }
    let effective = store.effective_skills(&root).expect("effective skills");
    assert!(effective
        .skills
        .iter()
        .all(|entry| entry.source == "builtin"));
    assert!(
        !root.join(".agents").exists(),
        "effective_skills wrote files"
    );
}

#[test]
fn explicit_materialization_writes_only_the_selected_builtin_skill() {
    let (_dir, store, root) = project_with_store("explicit-materialize");
    let materialized = store
        .materialize_skill(&root, "tdd")
        .expect("materialize")
        .expect("tdd builtin");
    assert_eq!(materialized.id, "tdd");
    let tdd_dir = root.join(".agents").join("skills").join("tdd");
    assert!(tdd_dir.join("SKILL.md").is_file());
    assert!(tdd_dir.join("tests.md").is_file());
    for skill in fnscope_model::builtin_skills() {
        if skill.id == "tdd" {
            continue;
        }
        let slug = fnscope_model::skill_folder_slug(&skill);
        assert!(
            !root.join(".agents").join("skills").join(slug).exists(),
            "selected materialization must not write {}",
            skill.id
        );
    }
    store.list_skills(&root).expect("list after materialize");
    assert!(store
        .get_skill(&root, DEFAULT_SKILL_ID)
        .expect("get default")
        .is_some());
    assert!(!root
        .join(".agents")
        .join("skills")
        .join(DEFAULT_SKILL_ID)
        .exists());

    let removed = store
        .cleanup_materialized_builtin_skills(&root)
        .expect("cleanup");
    assert_eq!(removed, vec!["tdd".to_owned()]);
    assert!(!tdd_dir.exists());
    assert!(!root
        .join(".agents")
        .join("skills")
        .join("builtin-default")
        .exists());
}

#[test]
fn cleanup_preserves_user_edited_builtin_files_and_folders() {
    let (_dir, store, root) = project_with_store("cleanup-user-owned");
    store
        .materialize_skill(&root, "tdd")
        .expect("materialize tdd");
    store
        .materialize_skill(&root, DEFAULT_SKILL_ID)
        .expect("materialize default");
    let tdd_dir = root.join(".agents").join("skills").join("tdd");
    let user_companion = tdd_dir.join("tests.md");
    fs::write(&user_companion, "user edited companion\n").expect("edit companion");
    let default_dir = root.join(".agents").join("skills").join("builtin-default");
    let user_skill = default_dir.join("SKILL.md");
    fs::write(&user_skill, "user edited builtin\n").expect("edit builtin");

    let removed = store
        .cleanup_materialized_builtin_skills(&root)
        .expect("cleanup");
    assert_eq!(removed, vec!["tdd".to_owned()]);
    assert!(!tdd_dir.join("SKILL.md").exists(), "owned skill removed");
    assert!(!tdd_dir.join("deep-modules.md").exists());
    assert!(!tdd_dir.join(".fnscope-owner").exists());
    assert_eq!(
        fs::read_to_string(&user_companion).expect("user companion kept"),
        "user edited companion\n"
    );
    assert_eq!(
        fs::read_to_string(&user_skill).expect("edited builtin kept"),
        "user edited builtin\n"
    );
    assert!(default_dir.join(".fnscope-owner").exists());
}
