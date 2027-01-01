//! Wave 3 user-global skills, promotion gate and precedence tests.

use super::*;

#[test]
fn global_skills_create_reconcile_disk_edits_and_delete() {
    let (_dir, store, root) = project_with_store("global-skills-crud");
    let created = store
        .create_global_skill("Global Review", "Check diffs", "Review every hunk.")
        .expect("create global skill");
    assert!(created.id.starts_with("gskill"));
    let dir = store.global_skills_dir();
    let file = dir.join("global-review").join("SKILL.md");
    assert!(file.is_file(), "global skill folder written beside store");
    assert_eq!(store.list_global_skills().expect("list global").len(), 1);
    assert_eq!(
        store
            .get_global_skill("global-review")
            .expect("get by slug")
            .expect("found")
            .id,
        created.id
    );

    fs::write(
        &file,
        "---\nname: global-review\ndescription: \"Edited on disk\"\n---\n\n# Global Review\n\nEdited body.\n",
    )
    .expect("edit global file");
    let reconciled = store.list_global_skills().expect("reconcile global");
    assert_eq!(reconciled[0].description, "Edited on disk");
    assert_eq!(reconciled[0].instructions, "Edited body.");

    let effective = store.effective_skills(&root).expect("effective skills");
    assert!(effective
        .skills
        .iter()
        .any(|entry| entry.skill.id == created.id && entry.source == "global"));

    let updated = store
        .update_global_skill(&created.id, "Global Review", "Updated", "Updated body.")
        .expect("update global")
        .expect("found");
    assert_eq!(updated.description, "Updated");
    assert_eq!(updated.instructions, "Updated body.");

    assert!(store
        .delete_global_skill(&created.id)
        .expect("delete global"));
    assert!(!laser_skill_dir_exists(&dir, "global-review"));
    assert!(store.list_global_skills().expect("after delete").is_empty());
}

fn laser_skill_dir_exists(dir: &Path, slug: &str) -> bool {
    dir.join(slug).is_dir()
}

#[test]
fn effective_skills_resolve_project_over_global_with_conflict_provenance() {
    let (_dir, store, root) = project_with_store("global-skill-conflict");
    let global = store
        .create_global_skill("Shared Skill", "global desc", "global body")
        .expect("global");
    let project = store
        .create_skill(&root, "Shared Skill", "project desc", "project body")
        .expect("project");
    let effective = store.effective_skills(&root).expect("effective");
    let winners: Vec<_> = effective
        .skills
        .iter()
        .filter(|entry| entry.skill.name == "Shared Skill")
        .collect();
    assert_eq!(
        winners.len(),
        1,
        "project wins and hides the global duplicate"
    );
    assert_eq!(winners[0].source, "project");
    assert_eq!(winners[0].skill.id, project.id);
    assert_eq!(winners[0].shadows, vec!["global".to_owned()]);
    assert_eq!(effective.conflicts.len(), 1);
    assert_eq!(effective.conflicts[0].winner_source, "project");
    assert_eq!(effective.conflicts[0].winner_id, project.id);
    assert_eq!(effective.conflicts[0].shadowed_source, "global");
    assert_eq!(effective.conflicts[0].shadowed_id, global.id);

    let listed = store.list_skills(&root).expect("list effective");
    assert_eq!(
        listed
            .iter()
            .filter(|skill| skill.name == "Shared Skill")
            .count(),
        1
    );
    assert_eq!(
        store
            .get_skill(&root, &global.id)
            .expect("get global by id")
            .expect("found")
            .id,
        global.id
    );
}

#[test]
fn promotion_gate_proposes_approves_updates_rejects_and_preserves_provenance() {
    let (_dir, store, root) = project_with_store("skill-promotion-gate");
    let source = store
        .create_skill(&root, "Promote Me", "project desc", "project body")
        .expect("project skill");
    let promotion = store
        .propose_skill_promotion(&root, &source.id)
        .expect("propose");
    assert_eq!(promotion.status, "proposed");
    assert!(store
        .list_global_skills()
        .expect("global before")
        .is_empty());
    let duplicate = store
        .propose_skill_promotion(&root, &source.id)
        .expect("propose again");
    assert_eq!(duplicate.id, promotion.id, "open proposals are idempotent");

    let approved = store
        .approve_skill_promotion(&promotion.id)
        .expect("approve");
    assert_eq!(approved.status, "approved");
    let global_id = approved
        .resolved_global_skill_id
        .clone()
        .expect("resolved global id");
    let globals = store.list_global_skills().expect("global after");
    assert_eq!(globals.len(), 1);
    assert_eq!(globals[0].id, global_id);
    assert_eq!(globals[0].name, "Promote Me");

    // Project shadowing is visible while the source still exists; deleting it exposes the global provenance.
    assert_eq!(
        store
            .effective_skills(&root)
            .expect("effective while source exists")
            .conflicts
            .len(),
        1
    );
    assert!(store
        .delete_skill(&root, &source.id)
        .expect("delete source"));
    let effective = store
        .effective_skills(&root)
        .expect("effective after delete");
    let promoted = effective
        .skills
        .iter()
        .find(|entry| entry.skill.id == global_id)
        .expect("promoted global skill");
    assert_eq!(promoted.source, "global");
    assert!(promoted.source_project_root.is_some());
    assert_eq!(
        promoted.source_skill_id.as_deref(),
        Some(source.id.as_str())
    );

    let rejected_source = store
        .create_skill(&root, "Reject Me", "", "do not promote")
        .expect("second project skill");
    let pending = store
        .propose_skill_promotion(&root, &rejected_source.id)
        .expect("propose second");
    let rejected = store.reject_skill_promotion(&pending.id).expect("reject");
    assert_eq!(rejected.status, "rejected");
    assert_eq!(store.list_global_skills().expect("global count").len(), 1);
    assert_eq!(
        store
            .list_skill_promotions(Some("rejected"))
            .expect("list rejected")
            .len(),
        1
    );

    // Re-approving the same source after deletion is impossible; promoting an existing
    // promoted source again and approving updates only same-provenance rows.
    store
        .delete_global_skill(&global_id)
        .expect("delete global");
    let fresh = store
        .create_skill(&root, "Promote Me", "v2", "v2 body")
        .expect("fresh source");
    let second = store
        .propose_skill_promotion(&root, &fresh.id)
        .expect("propose v2");
    let second_approved = store
        .approve_skill_promotion(&second.id)
        .expect("approve v2");
    assert_eq!(second_approved.status, "approved");
}
