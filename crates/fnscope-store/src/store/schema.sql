CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    root TEXT NOT NULL UNIQUE,
    display_root TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    note TEXT NOT NULL DEFAULT '',
    tool TEXT NOT NULL,
    schema_version TEXT NOT NULL,
    generated_at TEXT NOT NULL,
    function_count INTEGER NOT NULL,
    file_count INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS functions (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    module TEXT NOT NULL,
    class_name TEXT,
    file_path TEXT NOT NULL,
    line INTEGER NOT NULL,
    ast_hash TEXT NOT NULL,
    version TEXT NOT NULL,
    runtime TEXT NOT NULL,
    purity TEXT NOT NULL,
    timeout_ms INTEGER NOT NULL,
    description TEXT NOT NULL,
    source_code TEXT NOT NULL,
    returns_type TEXT NOT NULL,
    permissions_json TEXT NOT NULL,
    tags_json TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS parameters (
    project_id INTEGER NOT NULL,
    function_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    input_id TEXT NOT NULL DEFAULT '',
    type TEXT NOT NULL,
    required INTEGER NOT NULL,
    default_json TEXT,
    description TEXT NOT NULL,
    PRIMARY KEY (project_id, function_id, position)
);
CREATE TABLE IF NOT EXISTS steps (
    project_id INTEGER NOT NULL,
    function_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    id TEXT NOT NULL,
    kind TEXT NOT NULL,
    calls_fn_id TEXT,
    title TEXT NOT NULL,
    code TEXT NOT NULL,
    inputs_json TEXT NOT NULL,
    input_ids_json TEXT NOT NULL DEFAULT '[]',
    output TEXT NOT NULL,
    detail TEXT NOT NULL,
    line INTEGER,
    end_line INTEGER,
    code_hash TEXT,
    PRIMARY KEY (project_id, function_id, position)
);
CREATE TABLE IF NOT EXISTS callers (
    project_id INTEGER NOT NULL,
    function_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    fn_id TEXT,
    name TEXT NOT NULL,
    module TEXT NOT NULL,
    call_site TEXT NOT NULL,
    PRIMARY KEY (project_id, function_id, position)
);
CREATE TABLE IF NOT EXISTS errors (
    project_id INTEGER NOT NULL,
    function_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    code TEXT NOT NULL,
    status INTEGER,
    "when" TEXT NOT NULL,
    PRIMARY KEY (project_id, function_id, position)
);
CREATE TABLE IF NOT EXISTS return_fields (
    project_id INTEGER NOT NULL,
    function_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    type TEXT NOT NULL,
    PRIMARY KEY (project_id, function_id, position)
);
CREATE TABLE IF NOT EXISTS blueprints (
    project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    language TEXT NOT NULL,
    framework TEXT,
    database TEXT,
    notes TEXT,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS schemas (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    origin TEXT NOT NULL DEFAULT 'authored',
    source_file TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS schema_fields (
    project_id INTEGER NOT NULL,
    schema_id TEXT NOT NULL,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    field_type TEXT NOT NULL,
    required INTEGER NOT NULL,
    constraints_json TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (project_id, schema_id, id)
);
CREATE TABLE IF NOT EXISTS schema_relations (
    project_id INTEGER NOT NULL,
    schema_id TEXT NOT NULL,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    kind TEXT NOT NULL,
    target_schema_id TEXT NOT NULL,
    source_field TEXT,
    label TEXT,
    PRIMARY KEY (project_id, schema_id, id)
);
CREATE TABLE IF NOT EXISTS function_schema_links (
    project_id INTEGER NOT NULL,
    fn_id TEXT NOT NULL,
    schema_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    PRIMARY KEY (project_id, fn_id, schema_id, kind)
);
CREATE TABLE IF NOT EXISTS draft_functions (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    module TEXT,
    description TEXT,
    returns TEXT NOT NULL,
    errors_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS draft_fn_inputs (
    project_id INTEGER NOT NULL,
    fn_id TEXT NOT NULL,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    field_type TEXT NOT NULL,
    required INTEGER NOT NULL,
    default_value TEXT,
    PRIMARY KEY (project_id, fn_id, id)
);
CREATE TABLE IF NOT EXISTS draft_fn_steps (
    project_id INTEGER NOT NULL,
    fn_id TEXT NOT NULL,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    title TEXT NOT NULL,
    detail TEXT NOT NULL,
    code TEXT NOT NULL DEFAULT '',
    language TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (project_id, fn_id, id)
);
CREATE TABLE IF NOT EXISTS fn_schema_edges (
    project_id INTEGER NOT NULL,
    fn_id TEXT NOT NULL,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    target_kind TEXT NOT NULL DEFAULT 'schema',
    target_id TEXT NOT NULL DEFAULT '',
    target_schema_id TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,
    label TEXT,
    PRIMARY KEY (project_id, fn_id, id)
);
CREATE TABLE IF NOT EXISTS enrich_cache (
    ast_hash TEXT PRIMARY KEY,
    description TEXT,
    step_titles_json TEXT NOT NULL,
    step_details_json TEXT NOT NULL,
    defaults_json TEXT NOT NULL,
    tags_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS assistant_sessions (
    id TEXT PRIMARY KEY,
    scope_id TEXT NOT NULL,
    owner_key TEXT NOT NULL DEFAULT 'main',
    culture_notes TEXT NOT NULL DEFAULT '',
    compaction_mode TEXT NOT NULL DEFAULT 'deterministic',
    token_ceiling INTEGER NOT NULL DEFAULT 200000,
    focus_seq INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(scope_id, owner_key)
);
CREATE TABLE IF NOT EXISTS assistant_messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    status TEXT NOT NULL,
    actions_json TEXT,
    source_msg_id TEXT,
    created_at TEXT NOT NULL,
    reply_to_seq INTEGER,
    reply_snippet TEXT,
    model TEXT,
    usage_json TEXT,
    duration_ms INTEGER,
    origin TEXT,
    UNIQUE(session_id, seq)
);
CREATE INDEX IF NOT EXISTS assistant_messages_session_seq
    ON assistant_messages(session_id, seq);
CREATE TABLE IF NOT EXISTS assistant_compactions (
    id TEXT PRIMARY KEY,
    assistant_session_id TEXT NOT NULL
        REFERENCES assistant_sessions(id) ON DELETE CASCADE,
    project_scope_id TEXT NOT NULL,
    owner_key TEXT NOT NULL,
    through_seq INTEGER NOT NULL,
    reason TEXT NOT NULL,
    status TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    tokens_before INTEGER NOT NULL DEFAULT 0,
    tokens_after INTEGER NOT NULL DEFAULT 0,
    keep_tokens INTEGER NOT NULL DEFAULT 0,
    model TEXT,
    created_at TEXT NOT NULL,
    completed_at TEXT
);
CREATE INDEX IF NOT EXISTS assistant_compactions_session
    ON assistant_compactions(assistant_session_id, status, through_seq);
CREATE TABLE IF NOT EXISTS agent_scopes (
    session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    assistant_seq INTEGER NOT NULL,
    parent_scope_id TEXT,
    mode TEXT NOT NULL,
    status TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    opened_at TEXT NOT NULL,
    sealed_at TEXT,
    seal_reason TEXT,
    PRIMARY KEY (session_id, id)
);
CREATE TABLE IF NOT EXISTS opencode_sessions (
    assistant_session_id TEXT PRIMARY KEY
        REFERENCES assistant_sessions(id) ON DELETE CASCADE,
    opencode_session_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS engine_sessions (
    engine_id TEXT NOT NULL,
    assistant_session_id TEXT NOT NULL
        REFERENCES assistant_sessions(id) ON DELETE CASCADE,
    external_session_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (engine_id, assistant_session_id)
);
CREATE INDEX IF NOT EXISTS agent_scopes_session
    ON agent_scopes(session_id, assistant_seq);
CREATE TABLE IF NOT EXISTS agent_events (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    scope_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    call_id TEXT,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(session_id, scope_id, seq),
    FOREIGN KEY (session_id, scope_id)
        REFERENCES agent_scopes(session_id, id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS agent_traces (
    session_id TEXT NOT NULL,
    scope_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    stage TEXT NOT NULL,
    message TEXT NOT NULL,
    data_json TEXT,
    created_at TEXT NOT NULL,
    PRIMARY KEY (session_id, scope_id, seq),
    FOREIGN KEY (session_id, scope_id)
        REFERENCES agent_scopes(session_id, id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS agent_permission_rules (
    session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
    tool TEXT NOT NULL,
    pattern TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (session_id, tool, pattern)
);
CREATE TABLE IF NOT EXISTS agent_sessions (
    id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    session_kind TEXT NOT NULL,
    parent_session_id TEXT,
    parent_action_id TEXT,
    owner_key TEXT,
    engine_id TEXT NOT NULL,
    external_session_id TEXT,
    event_scope_id TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    interaction_mode TEXT NOT NULL,
    model TEXT,
    thinking TEXT,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS agent_sessions_project
    ON agent_sessions(project_scope_id);
CREATE UNIQUE INDEX IF NOT EXISTS agent_sessions_engine_owner
    ON agent_sessions(project_scope_id, owner_key, engine_id) WHERE owner_key IS NOT NULL;
CREATE TABLE IF NOT EXISTS symbol_breadcrumbs (
    root TEXT NOT NULL,
    scope_id TEXT NOT NULL,
    symbol_name TEXT NOT NULL,
    def_file TEXT NOT NULL,
    def_line INTEGER NOT NULL,
    visibility TEXT NOT NULL,
    kind TEXT NOT NULL,
    caller_file TEXT,
    caller_scope_id TEXT,
    caller_root TEXT,
    caller_line INTEGER,
    caller_name TEXT,
    caller_id TEXT,
    preview TEXT,
    detail TEXT,
    untrusted_boundary INTEGER NOT NULL DEFAULT 0,
    boundary_kind TEXT
);
CREATE INDEX IF NOT EXISTS symbol_breadcrumbs_symbol_name
    ON symbol_breadcrumbs(symbol_name);
CREATE INDEX IF NOT EXISTS symbol_breadcrumbs_def_file
    ON symbol_breadcrumbs(def_file);
CREATE INDEX IF NOT EXISTS symbol_breadcrumbs_caller_file
    ON symbol_breadcrumbs(caller_file);
CREATE TABLE IF NOT EXISTS goals (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    intent TEXT NOT NULL,
    constraints_json TEXT NOT NULL DEFAULT '[]',
    revision INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS goal_revisions (
    project_id INTEGER NOT NULL,
    id TEXT NOT NULL,
    goal_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    title TEXT NOT NULL,
    intent TEXT NOT NULL,
    constraints_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL,
    author TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id),
    UNIQUE(project_id, goal_id, revision)
);
CREATE TABLE IF NOT EXISTS skills (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    instructions TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS global_skills (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    instructions TEXT NOT NULL,
    source_project_root TEXT NOT NULL DEFAULT '',
    source_skill_id TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS skill_promotions (
    id TEXT PRIMARY KEY,
    project_root TEXT NOT NULL,
    source_skill_id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    instructions TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'proposed',
    created_at TEXT NOT NULL,
    resolved_at TEXT,
    resolved_global_skill_id TEXT
);
CREATE TABLE IF NOT EXISTS worker_profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    instructions TEXT NOT NULL DEFAULT '',
    subagent_type TEXT NOT NULL DEFAULT 'build',
    model TEXT NOT NULL DEFAULT '',
    thinking TEXT NOT NULL DEFAULT '',
    skills_json TEXT NOT NULL DEFAULT '[]',
    allowed_tools_json TEXT NOT NULL DEFAULT '[]',
    max_concurrent INTEGER NOT NULL DEFAULT 4,
    builtin INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS worker_assignments (
    session_id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    profile_id TEXT NOT NULL DEFAULT '',
    profile_instructions TEXT NOT NULL DEFAULT '',
    profile_allowed_tools_json TEXT NOT NULL DEFAULT '[]',
    skills_json TEXT NOT NULL DEFAULT '[]',
    lease_key TEXT NOT NULL DEFAULT '',
    paused INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'active',
    turns_started INTEGER NOT NULL DEFAULT 0,
    turns_completed INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    last_run_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS worker_leases (
    session_id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    lease_key TEXT NOT NULL,
    acquired_at TEXT NOT NULL,
    expires_at TEXT,
    released_at TEXT
);
CREATE TABLE IF NOT EXISTS host_capability_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    default_consent TEXT NOT NULL DEFAULT 'deny',
    allow_apps_json TEXT NOT NULL DEFAULT '[]',
    deny_apps_json TEXT NOT NULL DEFAULT '[]',
    screen_capture INTEGER NOT NULL DEFAULT 0,
    input_injection INTEGER NOT NULL DEFAULT 0,
    accessibility INTEGER NOT NULL DEFAULT 0,
    kill_switch INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS host_capability_audit (
    id TEXT PRIMARY KEY,
    capability TEXT NOT NULL,
    app_id TEXT NOT NULL,
    decision TEXT NOT NULL,
    reason TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS plans (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    goal_id TEXT NOT NULL,
    goal_revision INTEGER NOT NULL,
    skill_id TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS plan_patches (
    project_id INTEGER NOT NULL,
    plan_id TEXT NOT NULL,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'planned',
    schema_ids_json TEXT NOT NULL DEFAULT '[]',
    draft_ids_json TEXT NOT NULL DEFAULT '[]',
    depends_on_json TEXT NOT NULL DEFAULT '[]',
    goal_refs_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (project_id, plan_id, id)
);
CREATE TABLE IF NOT EXISTS project_goal_state (
    project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    active_goal_id TEXT,
    active_skill_id TEXT NOT NULL DEFAULT 'builtin-default',
    active_strategy_id TEXT NOT NULL DEFAULT 'feature-pipeline',
    active_strategy_explicit INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS type_definitions (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'model',
    description TEXT NOT NULL DEFAULT '',
    fields_json TEXT NOT NULL DEFAULT '[]',
    definition TEXT NOT NULL DEFAULT '',
    source_file TEXT,
    origin TEXT NOT NULL DEFAULT 'authored',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS annotations (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    target_kind TEXT NOT NULL,
    target_id TEXT NOT NULL,
    target_name TEXT,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    author TEXT NOT NULL DEFAULT 'user',
    author_kind TEXT NOT NULL DEFAULT 'user',
    anchor_json TEXT,
    change_id TEXT,
    plan_id TEXT,
    patch_id TEXT,
    resolved_by TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS annotation_replies (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    annotation_id TEXT NOT NULL,
    author TEXT NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'note',
    change_id TEXT,
    created_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS change_blueprints (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    annotation_ids_json TEXT NOT NULL DEFAULT '[]',
    plan_id TEXT,
    patch_id TEXT,
    strategy_id TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'preview',
    created_by TEXT NOT NULL DEFAULT 'user',
    applied_at TEXT,
    promoted_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
);
CREATE TABLE IF NOT EXISTS change_blueprint_patches (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    blueprint_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    id TEXT NOT NULL,
    proposed_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'preview',
    applied_at TEXT,
    PRIMARY KEY (project_id, blueprint_id, position)
);
CREATE TABLE IF NOT EXISTS graph_change_events (
    id TEXT PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    source TEXT NOT NULL,
    changed_paths_json TEXT NOT NULL DEFAULT '[]',
    added_count INTEGER NOT NULL DEFAULT 0,
    modified_count INTEGER NOT NULL DEFAULT 0,
    removed_count INTEGER NOT NULL DEFAULT 0,
    moved_count INTEGER NOT NULL DEFAULT 0,
    formatted_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS graph_change_events_project_revision
    ON graph_change_events(project_id, revision);
CREATE TABLE IF NOT EXISTS graph_function_changes (
    id TEXT PRIMARY KEY,
    event_id TEXT NOT NULL REFERENCES graph_change_events(id) ON DELETE CASCADE,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    function_id TEXT NOT NULL,
    function_name TEXT NOT NULL,
    file_path TEXT NOT NULL,
    change_kind TEXT NOT NULL,
    added_lines INTEGER NOT NULL DEFAULT 0,
    removed_lines INTEGER NOT NULL DEFAULT 0,
    diff_text TEXT,
    prev_ast_hash TEXT,
    next_ast_hash TEXT,
    changed_step_ids_json TEXT,
    reviewed_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS graph_function_changes_project_revision
    ON graph_function_changes(project_id, revision);
CREATE INDEX IF NOT EXISTS graph_function_changes_event
    ON graph_function_changes(event_id);
CREATE TABLE IF NOT EXISTS source_control_artifacts (
    id TEXT PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    artifact_id TEXT NOT NULL,
    title TEXT NOT NULL,
    change_kind TEXT NOT NULL,
    subtitle TEXT NOT NULL DEFAULT '',
    diff_text TEXT,
    source TEXT NOT NULL DEFAULT 'user',
    reviewed_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS source_control_artifacts_project_created
    ON source_control_artifacts(project_id, created_at);
CREATE TABLE IF NOT EXISTS watcher_profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    engine_id TEXT NOT NULL DEFAULT '',
    model TEXT,
    thinking TEXT,
    instructions TEXT NOT NULL DEFAULT '',
    allowed_tools_json TEXT NOT NULL DEFAULT '[]',
    mode TEXT NOT NULL DEFAULT 'nudge',
    countdown_seconds INTEGER NOT NULL DEFAULT 20,
    presence_aware INTEGER NOT NULL DEFAULT 1,
    max_consecutive_turns INTEGER NOT NULL DEFAULT 5,
    session_policy TEXT NOT NULL DEFAULT 'persistent',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS watcher_scope_state (
    project_scope_id TEXT NOT NULL,
    watcher_id TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0,
    last_session_id TEXT,
    consecutive_turns INTEGER NOT NULL DEFAULT 0,
    last_finding TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(project_scope_id, watcher_id)
);
CREATE INDEX IF NOT EXISTS watcher_scope_state_project
    ON watcher_scope_state(project_scope_id);
CREATE TABLE IF NOT EXISTS watcher_claims (
    project_scope_id TEXT NOT NULL,
    claim_id TEXT PRIMARY KEY,
    intent_key TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'freeform',
    target_id TEXT NOT NULL DEFAULT '',
    plan_id TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL DEFAULT 'freeform',
    prompt TEXT NOT NULL DEFAULT '',
    prompt_hash TEXT NOT NULL DEFAULT '',
    source_watcher_id TEXT NOT NULL,
    state_fingerprint TEXT NOT NULL DEFAULT '',
    priority INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    generation INTEGER NOT NULL DEFAULT 1,
    countdown_seconds INTEGER,
    scheduled_at TEXT,
    deadline_at TEXT,
    claimed_at TEXT,
    heartbeat_at TEXT,
    expires_at TEXT,
    turn_id TEXT,
    outcome TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS watcher_claims_project_status
    ON watcher_claims(project_scope_id, status);
CREATE INDEX IF NOT EXISTS watcher_claims_project_source
    ON watcher_claims(project_scope_id, source_watcher_id, status);
CREATE UNIQUE INDEX IF NOT EXISTS watcher_claims_active_intent
    ON watcher_claims(project_scope_id, intent_key)
    WHERE status IN ('proposed','scheduled','dispatching','running');
CREATE TABLE IF NOT EXISTS open_findings (
    project_scope_id TEXT NOT NULL,
    watcher_id TEXT NOT NULL,
    finding_key TEXT NOT NULL,
    severity TEXT NOT NULL,
    title TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    resolved_at TEXT,
    PRIMARY KEY(project_scope_id, watcher_id, finding_key)
);
CREATE INDEX IF NOT EXISTS open_findings_project_watcher
    ON open_findings(project_scope_id, watcher_id, resolved_at);
CREATE TABLE IF NOT EXISTS turns (
    id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    owner_key TEXT NOT NULL,
    origin TEXT,
    owner_kind TEXT NOT NULL,
    status TEXT NOT NULL,
    queued_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    assistant_session_id TEXT,
    user_seq INTEGER,
    assistant_seq INTEGER,
    scope_id TEXT,
    error TEXT,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS turns_conversation
    ON turns(project_scope_id, owner_key, queued_at, id);
CREATE INDEX IF NOT EXISTS turns_scope
    ON turns(assistant_session_id, scope_id);
CREATE INDEX IF NOT EXISTS turns_status
    ON turns(project_scope_id, status, updated_at);
CREATE TABLE IF NOT EXISTS durability_journal (
    id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    assistant_session_id TEXT,
    turn_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    checkpoint_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS durability_journal_turn
    ON durability_journal(turn_id, created_at);
CREATE TABLE IF NOT EXISTS session_waits (
    id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    assistant_session_id TEXT NOT NULL,
    owner_key TEXT NOT NULL DEFAULT 'main',
    turn_id TEXT NOT NULL,
    wait_kind TEXT NOT NULL,
    predicate_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'waiting',
    wake_payload_json TEXT,
    due_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS session_waits_status
    ON session_waits(status, due_at);
CREATE TABLE IF NOT EXISTS ask_user_questions (
    id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    assistant_session_id TEXT NOT NULL,
    owner_key TEXT NOT NULL DEFAULT 'main',
    turn_id TEXT NOT NULL,
    question_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    answer_text TEXT,
    answer_choice TEXT,
    answers_json TEXT,
    created_at TEXT NOT NULL,
    answered_at TEXT
);
CREATE INDEX IF NOT EXISTS ask_user_questions_session
    ON ask_user_questions(assistant_session_id, created_at);
CREATE TABLE IF NOT EXISTS subagent_messages (
    id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    parent_session_id TEXT NOT NULL,
    child_session_id TEXT NOT NULL,
    turn_id TEXT,
    sender TEXT NOT NULL,
    text TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    created_at TEXT NOT NULL,
    delivered_at TEXT
);
CREATE INDEX IF NOT EXISTS subagent_messages_child
    ON subagent_messages(child_session_id, created_at);
CREATE TABLE IF NOT EXISTS repl_snapshots (
    session_id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL,
    engine_id TEXT NOT NULL DEFAULT 'builtin',
    snapshot_json TEXT NOT NULL,
    bytes INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS session_inbox (
    id TEXT PRIMARY KEY,
    assistant_session_id TEXT NOT NULL
        REFERENCES assistant_sessions(id) ON DELETE CASCADE,
    project_scope_id TEXT NOT NULL,
    owner_key TEXT NOT NULL,
    seq INTEGER NOT NULL,
    delivery TEXT NOT NULL,
    text TEXT NOT NULL,
    request_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(assistant_session_id, seq)
);
CREATE INDEX IF NOT EXISTS session_inbox_session
    ON session_inbox(assistant_session_id, seq);
CREATE TABLE IF NOT EXISTS api_endpoints (
    id TEXT PRIMARY KEY,
    project_root TEXT NOT NULL,
    name TEXT NOT NULL,
    method TEXT NOT NULL,
    path TEXT NOT NULL,
    headers_json TEXT NOT NULL DEFAULT '[]',
    body TEXT NOT NULL DEFAULT '',
    auth_profile_id TEXT,
    description TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS api_endpoints_root ON api_endpoints(project_root);
CREATE TABLE IF NOT EXISTS api_scenarios (
    id TEXT PRIMARY KEY,
    project_root TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    steps_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS api_scenarios_root ON api_scenarios(project_root);
CREATE TABLE IF NOT EXISTS api_auth_profiles (
    id TEXT PRIMARY KEY,
    project_root TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    header TEXT,
    query_param TEXT,
    secret TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS api_auth_profiles_root ON api_auth_profiles(project_root);
CREATE TABLE IF NOT EXISTS work_receipts (
    id TEXT PRIMARY KEY,
    project_scope_id TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,
    actor TEXT,
    summary TEXT NOT NULL DEFAULT '',
    payload_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS work_receipts_scope_kind_created
    ON work_receipts(project_scope_id, kind, created_at DESC);
CREATE INDEX IF NOT EXISTS work_receipts_created
    ON work_receipts(created_at DESC);
CREATE TABLE IF NOT EXISTS cadence_counters (
    scope_key TEXT NOT NULL,
    counter_key TEXT NOT NULL,
    value INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (scope_key, counter_key)
);
CREATE INDEX IF NOT EXISTS session_waits_project_status
    ON session_waits(project_scope_id, status, updated_at);
CREATE INDEX IF NOT EXISTS ask_user_questions_project_status
    ON ask_user_questions(project_scope_id, status, answered_at);
CREATE INDEX IF NOT EXISTS worker_assignments_project_status
    ON worker_assignments(project_scope_id, status, updated_at);
CREATE INDEX IF NOT EXISTS worker_leases_project
    ON worker_leases(project_scope_id, released_at);
CREATE INDEX IF NOT EXISTS host_capability_audit_created
    ON host_capability_audit(created_at DESC);
CREATE INDEX IF NOT EXISTS host_capability_audit_id_created
    ON host_capability_audit(id, created_at DESC);
