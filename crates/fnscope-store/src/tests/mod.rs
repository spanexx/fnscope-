use super::*;
use fnscope_model::{EnrichEntry, ErrorSpec, ReturnField};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct TestDir(PathBuf);

impl TestDir {
    pub(super) fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "fnscope-store-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn sample_graph() -> FnGraph {
    FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-12-02T08:00:00Z".to_owned(),
        root_dir: "demo".to_owned(),
        functions: vec![FnRecord {
            id: "demo-parse".to_owned(),
            name: "parse".to_owned(),
            module: "src".to_owned(),
            class_name: Some("Parser".to_owned()),
            file_path: "src/lib.rs".to_owned(),
            line: 12,
            ast_hash: format!("sha256:{}", "a".repeat(64)),
            version: "1.0.0".to_owned(),
            runtime: "universal".to_owned(),
            purity: Purity::SideEffect,
            timeout_ms: 150,
            permissions: vec!["fs:read".to_owned(), "net".to_owned()],
            description: "Parses a document.".to_owned(),
            tags: vec!["parser".to_owned()],
            called_by: vec![CallerRef {
                fn_id: Some("demo-main".to_owned()),
                name: "main".to_owned(),
                module: "src".to_owned(),
                call_site: "src/main.rs:8".to_owned(),
            }],
            parameters: vec![Parameter {
                name: "input".to_owned(),
                input_id: "demo-parse:input:input".to_owned(),
                type_: "string".to_owned(),
                required: true,
                default_value: Some(serde_json::json!("hello")),
                description: "Text to parse.".to_owned(),
            }],
            steps: vec![
                Step {
                    id: "step-1".to_owned(),
                    kind: StepKind::Call,
                    calls_fn_id: Some("demo-read".to_owned()),
                    title: "Call read".to_owned(),
                    code: "let raw = read(input);".to_owned(),
                    inputs: vec!["input".to_owned()],
                    input_ids: vec!["demo-parse:input:input".to_owned()],
                    output: "raw".to_owned(),
                    detail: "Reads the input.".to_owned(),
                    line: None,
                    end_line: None,
                    code_hash: None,
                },
                Step {
                    id: "step-2".to_owned(),
                    kind: StepKind::Return,
                    calls_fn_id: None,
                    title: "Return parsed".to_owned(),
                    code: "return raw;".to_owned(),
                    inputs: vec!["raw".to_owned()],
                    input_ids: Vec::new(),
                    output: "parsed".to_owned(),
                    detail: "Returns the value.".to_owned(),
                    line: None,
                    end_line: None,
                    code_hash: None,
                },
            ],
            returns: ReturnShape {
                type_: "Document".to_owned(),
                fields: vec![ReturnField {
                    name: "title".to_owned(),
                    type_: "string".to_owned(),
                }],
            },
            errors: vec![ErrorSpec {
                code: "empty".to_owned(),
                status: Some(400),
                when: "input is empty".to_owned(),
            }],
            source_code: "fn parse(input: &str) { ... }".to_owned(),
        }],
    }
}

pub(super) fn sample_blueprint() -> ProjectBlueprint {
    ProjectBlueprint {
        name: "orders".to_owned(),
        language: "Rust".to_owned(),
        framework: Some("Axum".to_owned()),
        database: Some("SurrealDB".to_owned()),
        notes: Some("orders API".to_owned()),
    }
}

/// Builds a usable schema; tests override one part at a time.
pub(super) fn sample_schema() -> SchemaRecord {
    SchemaRecord {
        id: String::new(),
        name: "User".to_owned(),
        description: Some("A person with an account.".to_owned()),
        fields: vec![
            SchemaField {
                id: String::new(),
                name: "id".to_owned(),
                field_type: "uuid".to_owned(),
                required: true,
                constraints: BTreeMap::new(),
            },
            SchemaField {
                id: String::new(),
                name: "email".to_owned(),
                field_type: "string".to_owned(),
                required: true,
                constraints: BTreeMap::from([("unique".to_owned(), serde_json::json!(true))]),
            },
        ],
        relations: Vec::new(),
        origin: "authored".to_owned(),
        source_file: None,
    }
}

/// Creates a project and returns (temp dir, store, target) ready for schema operations.
pub(super) fn project_with_store(label: &str) -> (TestDir, Store, PathBuf) {
    let dir = TestDir::new(label);
    let target = dir.path().join("project");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    store
        .create_project(&target, &sample_blueprint())
        .expect("create project");
    (dir, store, target)
}

/// Builds a draft whose single edge targets the supplied schema.
pub(super) fn sample_draft(schema_id: &str) -> DraftFnRecord {
    DraftFnRecord {
        id: String::new(),
        kind: "controller".to_owned(),
        name: "POST /checkout".to_owned(),
        module: Some("orders".to_owned()),
        description: None,
        inputs: vec![DraftFnInput {
            id: String::new(),
            name: "amount".to_owned(),
            field_type: "money".to_owned(),
            required: true,
            default: None,
        }],
        steps: vec![DraftFnStep {
            id: String::new(),
            title: "Charge the card".to_owned(),
            detail: "Calls the payment provider.".to_owned(),
            ..Default::default()
        }],
        returns: "Order".to_owned(),
        errors: vec!["card declined".to_owned()],
        edges: vec![FnSchemaEdge {
            id: String::new(),
            fn_id: String::new(),
            target_kind: "schema".to_owned(),
            target_id: schema_id.to_owned(),
            kind: "mutates".to_owned(),
            label: None,
        }],
    }
}

/// Builds one scanned schema with a source file and the supplied fields.
pub(super) fn scanned_schema(
    name: &str,
    source_file: &str,
    fields: Vec<SchemaField>,
) -> SchemaRecord {
    SchemaRecord {
        id: String::new(),
        name: name.to_owned(),
        description: None,
        fields,
        relations: Vec::new(),
        origin: "scanned".to_owned(),
        source_file: Some(source_file.to_owned()),
    }
}

/// Builds one scanned field with its optional unique constraint.
pub(super) fn scanned_field(name: &str, field_type: &str, unique: bool) -> SchemaField {
    let mut constraints = BTreeMap::new();
    if unique {
        constraints.insert("unique".to_owned(), serde_json::json!(true));
    }
    SchemaField {
        id: String::new(),
        name: name.to_owned(),
        field_type: field_type.to_owned(),
        required: true,
        constraints,
    }
}

pub(super) fn change_graph(functions: Vec<FnRecord>) -> FnGraph {
    FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-12-19T00:00:00Z".to_owned(),
        root_dir: "demo".to_owned(),
        functions,
    }
}

pub(super) fn change_fn(id: &str, name: &str, file: &str, hash: char, source: &str) -> FnRecord {
    FnRecord {
        id: id.to_owned(),
        name: name.to_owned(),
        module: "src".to_owned(),
        file_path: file.to_owned(),
        ast_hash: format!("sha256:{}", hash.to_string().repeat(64)),
        source_code: source.to_owned(),
        ..FnRecord::default()
    }
}

pub(super) fn change_step(id: &str, code: &str, code_hash: Option<&str>) -> Step {
    Step {
        id: id.to_owned(),
        title: id.to_owned(),
        code: code.to_owned(),
        code_hash: code_hash.map(str::to_owned),
        ..Step::default()
    }
}

/// Builds a complete agent session; tests override one field at a time.
pub(super) fn sample_agent_session(project_scope_id: &str, id: &str) -> AgentSession {
    AgentSession {
        id: id.to_owned(),
        project_scope_id: project_scope_id.to_owned(),
        session_kind: "main".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: None,
        engine_id: "opencode".to_owned(),
        external_session_id: Some("ses_main".to_owned()),
        event_scope_id: "s1".to_owned(),
        label: "Orchestrator".to_owned(),
        interaction_mode: "interactive".to_owned(),
        model: Some("openai/gpt-5".to_owned()),
        thinking: Some("high".to_owned()),
        status: "running".to_owned(),
        created_at: "2026-12-19T08:00:00Z".to_owned(),
        updated_at: "2026-12-19T08:00:00Z".to_owned(),
    }
}

/// Builds a complete watcher profile; tests override one field at a time.
pub(super) fn sample_watcher_profile(name: &str) -> WatcherProfile {
    WatcherProfile {
        id: String::new(),
        name: name.to_owned(),
        enabled: true,
        engine_id: "opencode".to_owned(),
        model: Some("openai/gpt-5".to_owned()),
        thinking: Some("high".to_owned()),
        instructions: "Watch the graph.".to_owned(),
        allowed_tools_json: "[\"read\"]".to_owned(),
        mode: "nudge".to_owned(),
        countdown_seconds: 20,
        presence_aware: true,
        max_consecutive_turns: 5,
        session_policy: "persistent".to_owned(),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

/// Builds one open finding; tests override one field at a time.
pub(super) fn sample_open_finding(
    project_scope_id: &str,
    watcher_id: &str,
    key: &str,
) -> OpenFinding {
    OpenFinding {
        project_scope_id: project_scope_id.to_owned(),
        watcher_id: watcher_id.to_owned(),
        finding_key: key.to_owned(),
        severity: "warning".to_owned(),
        title: format!("Finding {key}"),
        detail: "detail".to_owned(),
        created_at: "2026-12-19T08:00:00Z".to_owned(),
        resolved_at: None,
    }
}

mod part01;
mod part02;
mod part03;
mod part04;
mod part05;
mod part06;
mod part07;
mod part08;
mod part09;
mod part10;
mod part11;
mod part12;
mod part13;
mod part14;
mod part15;
mod part16;
mod part17;
mod part18;
mod part19;
mod part20;
mod part21;
mod part22;
mod part30;
mod part31;
mod part32;

mod durability_journal_tests;
mod skill_materialization;
