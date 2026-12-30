//! Copy-paste example payloads for core blueprint and plan tools.

/// Copy-paste example payloads for the core blueprint/plan chain.
///
/// `fnscope tool describe` prints these verbatim. Placeholder ids
/// (`sch_...`, `dfn_...`) are replaced by real ones in the handler tests, so
/// the shapes cannot silently rot.
pub fn example_for(name: &str) -> Option<&'static str> {
    match name {
        "blueprint.upsertSchema" => Some(
            r#"{"schema":{"name":"User","fields":[{"name":"id","fieldType":"string","required":true}]}}"#,
        ),
        "blueprint.upsertDraft" => Some(
            r#"{"draft":{"name":"loadWallet","kind":"function","module":"wallet","inputs":[{"name":"walletId","fieldType":"string","required":true}],"steps":[{"title":"Look up wallet","code":"return db.wallet.findUnique({ where: { id: walletId } });"}]}}"#,
        ),
        "blueprint.wireEdge" => {
            Some(r#"{"fnId":"dfn_...","kind":"reads","targetSchemaId":"sch_..."}"#)
        }
        "plan.upsert" => Some(
            r#"{"title":"Wallet groundwork","patches":[{"id":"p1-wallet","title":"Schemas and draft","status":"done","goalRefs":[{"quote":"Design the wallet model"}],"schemaIds":["sch_..."],"draftIds":["dfn_..."]}]}"#,
        ),
        "goal.proposeEdit" => Some(
            r#"{"title":"Wallet support","intent":"Ship the wallet data model","note":"keeps the goal current"}"#,
        ),
        _ => None,
    }
}
