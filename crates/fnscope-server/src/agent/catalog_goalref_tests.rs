//! Regression: the MCP/catalog plan.upsert schema must advertise goalRefs.

use super::catalog;

#[test]
fn catalog_plan_upsert_advertises_goal_refs() {
    let spec = catalog::tools()
        .into_iter()
        .find(|spec| spec.name == "plan.upsert")
        .expect("plan.upsert catalog spec");
    let patch = &spec.parameters["properties"]["patches"]["items"]["properties"];
    let goal_refs = &patch["goalRefs"];
    assert_eq!(goal_refs["type"], "array");
    let variants = goal_refs["items"]["anyOf"]
        .as_array()
        .expect("goalRefs anyOf");
    assert!(variants.iter().any(|item| item["type"] == "string"));
    assert!(variants.iter().any(|item| {
        item["properties"]["quote"]["type"] == "string"
            && item["required"]
                .as_array()
                .is_some_and(|req| req.iter().any(|r| r == "quote"))
    }));
}
