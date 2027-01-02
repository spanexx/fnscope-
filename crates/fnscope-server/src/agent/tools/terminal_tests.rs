use super::*;
use crate::terminal::MAX_SESSIONS;
use std::time::{SystemTime, UNIX_EPOCH};

fn root() -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("fnscope-terminal-{stamp}"));
    std::fs::create_dir_all(&path).expect("root");
    path
}

fn tool(root: &PathBuf) -> TerminalRunTool {
    TerminalRunTool::new(root.clone(), Arc::new(SessionRegistry::new()))
}

#[test]
fn a_successful_command_returns_a_shell_id_and_output() {
    let root = root();
    let result = tool(&root).execute(&ToolCall {
        id: "c".to_owned(),
        name: "terminal.run".to_owned(),
        // ConPTY plus a cold PowerShell start on a loaded CI runner can spend
        // several seconds before the command even runs; the product default is
        // 60 s, so the test must not use a 5 s budget.
        args: json!({ "command": "echo fnscope-shell", "timeoutMs": 30000 }),
    });
    assert!(result.ok, "{}", result.summary);
    assert!(result.data["shellId"]
        .as_str()
        .is_some_and(|id| !id.is_empty()));
    assert!(result.data["output"]
        .as_str()
        .unwrap_or_default()
        .contains("fnscope-shell"));
    assert_eq!(result.data["exitCode"], 0);
    assert_eq!(result.data["status"], "done");
    assert!(result.data["tail"]
        .as_str()
        .unwrap_or_default()
        .contains("fnscope-shell"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_failing_command_keeps_output_and_exit_code() {
    let root = root();
    // PowerShell has no `>&2`; write to the error stream explicitly.
    let command = if cfg!(windows) {
        "[Console]::Error.WriteLine('broken'); exit 3"
    } else {
        "echo broken >&2; exit 3"
    };
    let result = tool(&root).execute(&ToolCall {
        id: "c".to_owned(),
        name: "terminal.run".to_owned(),
        // Cold ConPTY + PowerShell start can exceed a 5 s budget; the product
        // default is 60 s and the failure should still be observed as exit 3.
        args: json!({ "command": command, "timeoutMs": 30000 }),
    });
    assert!(!result.ok, "{}", result.summary);
    assert_eq!(result.data["exitCode"], 3);
    assert!(result.data["output"]
        .as_str()
        .unwrap_or_default()
        .contains("broken"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn oversized_shell_output_spills_the_complete_cleaned_text() {
    let root = root();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let scope = format!("term-test-{stamp}");
    let tool = tool(&root).with_scope(scope.clone());
    let full = format!("HEAD-MARKER\n{}\nTAIL-MARKER", "line\n".repeat(5_000));
    let fields = tool.output_fields("term-xyz", &full);
    let spill_path = fields["spillPath"].as_str().expect("spill path");
    assert_eq!(std::fs::read_to_string(spill_path).expect("spill"), full);
    assert_eq!(
        fields["totalLines"].as_u64().unwrap_or_default(),
        spill::total_lines(&full) as u64
    );
    assert!(fields["headPreview"]
        .as_str()
        .unwrap_or_default()
        .starts_with("HEAD-MARKER"));
    assert!(fields["tailPreview"]
        .as_str()
        .unwrap_or_default()
        .ends_with("TAIL-MARKER"));
    assert!(
        fields["output"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .count()
            < full.chars().count()
    );
    let _ = spill::remove_scope_dir(&scope);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_targeted_run_writes_into_an_existing_session() {
    let root = root();
    let registry = Arc::new(SessionRegistry::new());
    let view = registry
        .create(CreateRequest {
            owner: "user".to_owned(),
            title: None,
            command: None,
            cwd: Some(root.to_string_lossy().into_owned()),
            scope_id: None,
            rows: Some(24),
            cols: Some(80),
        })
        .expect("shell");
    let session = registry.get(&view.id).expect("session");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && session.tail(5).trim().is_empty() {
        std::thread::sleep(Duration::from_millis(50));
    }
    let tool = TerminalRunTool::new(root.clone(), Arc::clone(&registry));
    // Slow Windows runners can take longer than the 400 ms quiet window to run
    // the first PowerShell command; allow a short bounded retry in that case.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last_summary = String::new();
    loop {
        let result = tool.execute(&ToolCall {
            id: "c".to_owned(),
            name: "terminal.run".to_owned(),
            args: json!({ "command": "echo targeted-ok", "sessionId": view.id }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["sessionId"], view.id);
        assert_eq!(result.data["shellId"], view.id);
        if result.data["output"]
            .as_str()
            .unwrap_or_default()
            .contains("targeted-ok")
        {
            break;
        }
        last_summary = result.data["output"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(
            Instant::now() < deadline,
            "targeted output never appeared: {last_summary}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    registry.remove(&view.id);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn background_run_returns_quickly_with_a_live_session() {
    let root = root();
    let registry = Arc::new(SessionRegistry::new());
    let tool = TerminalRunTool::new(root.clone(), Arc::clone(&registry));
    let command = if cfg!(windows) {
        "Start-Sleep -Seconds 3; Write-Output bg-done"
    } else {
        "sleep 3; echo bg-done"
    };
    let started = Instant::now();
    let result = tool.execute(&ToolCall {
        id: "c".to_owned(),
        name: "terminal.run".to_owned(),
        args: json!({ "command": command, "background": true }),
    });
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(result.ok, "{}", result.summary);
    assert_eq!(result.data["status"], "running");
    assert_eq!(result.data["background"], true);
    let session_id = result.data["shellId"].as_str().expect("shell id");
    let session = registry.get(session_id).expect("session stays live");
    assert!(!session.is_done());
    registry.remove(session_id);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn targeted_run_rejects_unknown_and_exited_sessions() {
    let root = root();
    let registry = Arc::new(SessionRegistry::new());
    let tool = TerminalRunTool::new(root.clone(), Arc::clone(&registry));
    let unknown = tool.execute(&ToolCall {
        id: "c".to_owned(),
        name: "terminal.run".to_owned(),
        args: json!({ "command": "echo hi", "sessionId": "term-missing" }),
    });
    assert!(!unknown.ok);
    assert!(unknown.summary.contains("unknown terminal session"));
    let view = registry
        .create(CreateRequest {
            owner: "agent".to_owned(),
            title: None,
            command: Some("echo exited-ok".to_owned()),
            cwd: Some(root.to_string_lossy().into_owned()),
            scope_id: None,
            rows: Some(24),
            cols: Some(80),
        })
        .expect("command");
    let session = registry.get(&view.id).expect("session");
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline && !session.is_done() {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        session.is_done(),
        "command session must exit before targeting it"
    );
    let exited = tool.execute(&ToolCall {
        id: "c".to_owned(),
        name: "terminal.run".to_owned(),
        args: json!({ "command": "echo hi", "sessionId": view.id }),
    });
    assert!(!exited.ok);
    assert!(exited.summary.contains("has exited"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn more_than_the_session_cap_of_sequential_commands_succeed() {
    let root = root();
    let registry = Arc::new(SessionRegistry::new());
    let tool = TerminalRunTool::new(root.clone(), Arc::clone(&registry));
    for index in 0..(MAX_SESSIONS + 2) {
        let result = tool.execute(&ToolCall {
            id: format!("c{index}"),
            name: "terminal.run".to_owned(),
            args: json!({ "command": format!("echo auto-{index}"), "timeoutMs": 30000 }),
        });
        assert!(result.ok, "command {index}: {}", result.summary);
        assert!(result.data["shellId"].is_string(), "missing shell id");
    }
    assert!(registry.list().len() <= MAX_SESSIONS);
    registry.shutdown_all();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_finished_agent_command_session_is_auto_retired_after_a_short_grace() {
    let root = root();
    let registry = Arc::new(SessionRegistry::new());
    let tool = TerminalRunTool::new(root.clone(), Arc::clone(&registry));
    let result = tool.execute(&ToolCall {
        id: "c".to_owned(),
        name: "terminal.run".to_owned(),
        args: json!({ "command": "echo retire-me", "timeoutMs": 30000 }),
    });
    assert!(result.ok, "{}", result.summary);
    let session_id = result.data["shellId"]
        .as_str()
        .expect("shell id")
        .to_owned();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if registry.get(&session_id).is_none() {
            registry.shutdown_all();
            let _ = std::fs::remove_dir_all(root);
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("exited agent command session {session_id} was not auto-retired");
}

#[test]
fn the_prompt_heuristic_labels_only_prompting_tails() {
    assert_eq!(prompt_status("Continue? [y/n]"), "awaiting_input");
    assert_eq!(prompt_status("Password: "), "awaiting_input");
    assert_eq!(prompt_status("line 1\n> "), "awaiting_input");
    assert_eq!(prompt_status("building the widget..."), "running");
    assert_eq!(prompt_status(""), "running");
}
