use fnscope_agent::{spill, Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::core::*;
use super::helpers::*;

/// Collapses `.` and `..` without touching the filesystem.
pub(super) fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-agent-tools-{stamp}"));
        fs::create_dir_all(root.join("src")).expect("temp root");
        fs::write(root.join("src/greet.ts"), "export function greet() {}\n").expect("file");
        root
    }

    #[test]
    fn read_file_numbers_lines_and_stays_inside_the_root() {
        let root = temp_root();
        let tool = ReadFileTool::new(&root);
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/greet.ts" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert!(result.data["text"]
            .as_str()
            .unwrap_or_default()
            .contains("1  export function greet"));
        let escaped = tool.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "../outside.txt" }),
        });
        assert!(!escaped.ok);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn write_and_patch_return_a_diff_summary_for_the_ui() {
        let root = temp_root();
        let store = std::sync::Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let writer = WriteFileTool::new(root.clone(), std::sync::Arc::clone(&store));
        let result = writer.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({
                "path": "src/greet.py",
                "content": "def greet(name):\n    return f\"Hello, {name}!\"\n"
            }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["linesAdded"], 2);
        assert_eq!(result.data["linesRemoved"], 0);
        assert!(result.data["diff"]
            .as_str()
            .unwrap_or_default()
            .contains("+def greet"));

        let patcher = PatchFileTool::new(root.clone(), std::sync::Arc::clone(&store));
        let result = patcher.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.patch_file".to_owned(),
            args: json!({
                "path": "src/greet.py",
                "find": "Hello,",
                "replace": "Hi,"
            }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["linesAdded"], 1);
        assert_eq!(result.data["linesRemoved"], 1);
        assert!(result.data["diff"]
            .as_str()
            .unwrap_or_default()
            .contains("+    return f\"Hi, {name}!\""));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn list_dir_marks_directories_and_rejects_escape() {
        let root = temp_root();
        let tool = ListDirTool::new(&root);
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.list_dir".to_owned(),
            args: json!({ "path": "." }),
        });
        assert!(result.ok, "{}", result.summary);
        let entries = result.data["entries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(entries.iter().any(|entry| entry == "src/"));
        let escaped = tool.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.list_dir".to_owned(),
            args: json!({ "path": "../" }),
        });
        assert!(!escaped.ok);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn absolute_project_paths_work_for_read_search_list_and_write() {
        let root = temp_root();
        let absolute_file = root.join("src/greet.ts").to_string_lossy().into_owned();
        let reader = ReadFileTool::new(&root);
        let read = reader.execute(&ToolCall {
            id: "call-abs-read".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": absolute_file }),
        });
        assert!(read.ok, "{}", read.summary);
        assert!(read.data["text"]
            .as_str()
            .unwrap_or_default()
            .contains("export function greet"));
        let searcher = SearchFileTool::new(&root);
        let found = searcher.execute(&ToolCall {
            id: "call-abs-search".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": absolute_file, "pattern": "greet" }),
        });
        assert!(found.ok, "{}", found.summary);
        assert_eq!(found.data["totalMatches"], 1);
        let lister = ListDirTool::new(&root);
        let listed = lister.execute(&ToolCall {
            id: "call-abs-list".to_owned(),
            name: "workspace.list_dir".to_owned(),
            args: json!({ "path": root.to_string_lossy() }),
        });
        assert!(listed.ok, "{}", listed.summary);
        let entries = listed.data["entries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(entries.iter().any(|entry| entry == "src/"));
        let store = std::sync::Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let writer = WriteFileTool::new(root.clone(), store);
        let absolute_new = root.join("src/added.ts").to_string_lossy().into_owned();
        let wrote = writer.execute(&ToolCall {
            id: "call-abs-write".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({ "path": absolute_new, "content": "export function added() {}\n" }),
        });
        assert!(wrote.ok, "{}", wrote.summary);
        assert!(root.join("src/added.ts").is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn read_file_reaches_another_registered_root() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let active = std::env::temp_dir().join(format!("fnscope-read-active-{stamp}"));
        let other = std::env::temp_dir().join(format!("fnscope-read-other-{stamp}"));
        fs::create_dir_all(&active).expect("active root");
        fs::create_dir_all(&other).expect("other root");
        fs::write(other.join("caller.rs"), "fn caller() {}\n").expect("caller file");
        let store = Arc::new(Store::open(active.join("fnscope.db")).expect("store"));
        store
            .create_project(
                &other,
                &fnscope_model::ProjectBlueprint {
                    name: "other".to_owned(),
                    language: "Rust".to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("register other root");
        let tool = ReadFileTool::new(active.clone()).with_store(Arc::clone(&store));
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "caller.rs" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert!(result.data["text"]
            .as_str()
            .unwrap_or_default()
            .contains("fn caller"));
        assert!(result.data["root"].as_str().is_some());
        let _ = fs::remove_dir_all(active);
        let _ = fs::remove_dir_all(other);
    }

    fn unique_spill_scope(tag: &str) -> String {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("fs-test-{tag}-{}-{stamp}", std::process::id())
    }

    #[test]
    fn read_file_pages_large_files_only_with_offset_and_limit() {
        let root = temp_root();
        let body: String = (1..=1500)
            .map(|index| format!("line-{index:04} {}\n", "a".repeat(80)))
            .collect();
        fs::write(root.join("src/large.txt"), &body).expect("large file");
        let tool = ReadFileTool::new(&root);
        let refused = tool.execute(&ToolCall {
            id: "call-big".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/large.txt" }),
        });
        assert!(!refused.ok);
        assert!(
            refused.summary.contains("offset and limit"),
            "{}",
            refused.summary
        );
        let paged = tool.execute(&ToolCall {
            id: "call-page".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/large.txt", "offset": 10, "limit": 5 }),
        });
        assert!(paged.ok, "{}", paged.summary);
        let text = paged.data["text"].as_str().unwrap_or_default();
        assert!(text.contains("10  line-0010"));
        assert!(text.contains("14  line-0014"));
        assert!(!text.contains("line-0015"));
        assert_eq!(paged.data["lines"], 5);
        assert_eq!(paged.data["offset"], 10);
        assert_eq!(paged.data["truncated"], true);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn read_file_accepts_start_and_end_line_ranges() {
        let root = temp_root();
        let body: String = (1..=30).map(|index| format!("line-{index:02}\n")).collect();
        fs::write(root.join("src/range.txt"), &body).expect("range file");
        let tool = ReadFileTool::new(&root);
        let result = tool.execute(&ToolCall {
            id: "call-range".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/range.txt", "startLine": 8, "endLine": 10 }),
        });
        assert!(result.ok, "{}", result.summary);
        let text = result.data["text"].as_str().unwrap_or_default();
        assert!(text.contains("line-08"));
        assert!(text.contains("line-10"));
        assert!(!text.contains("line-07"));
        assert!(!text.contains("line-11"));
        assert_eq!(result.data["offset"], 8);
        assert_eq!(result.data["lines"], 3);
        let invalid = tool.execute(&ToolCall {
            id: "call-range-bad".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/range.txt", "startLine": 10, "endLine": 2 }),
        });
        assert!(!invalid.ok);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn read_file_can_page_and_search_a_spill_file_but_not_escape_it() {
        let root = temp_root();
        let scope = unique_spill_scope("read");
        let content: String = (1..=200)
            .map(|index| format!("spill line {index} NEEDLE {index}\n"))
            .collect();
        let spill_path = spill::write_file(&scope, "call.json", &content).expect("spill");
        let spill_text = spill_path.to_string_lossy().into_owned();
        let reader = ReadFileTool::new(&root);
        let read = reader.execute(&ToolCall {
            id: "call-read-spill".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": spill_text, "offset": 50, "limit": 3 }),
        });
        assert!(read.ok, "{}", read.summary);
        assert!(read.data["text"]
            .as_str()
            .unwrap_or_default()
            .contains("spill line 50"));

        let searcher = SearchFileTool::new(&root);
        let found = searcher.execute(&ToolCall {
            id: "call-search".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": spill_text, "pattern": "needle 51", "maxMatches": 2 }),
        });
        assert!(found.ok, "{}", found.summary);
        let matches = found.data["matches"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0]["line"], 51);
        assert_eq!(matches[0]["before"].as_array().map(Vec::len), Some(2));
        assert_eq!(matches[0]["after"].as_array().map(Vec::len), Some(2));
        assert_eq!(found.data["totalMatches"], 1);
        assert_eq!(found.data["truncated"], false);

        let outside =
            std::env::temp_dir().join(format!("fnscope-outside-{}.txt", std::process::id()));
        fs::write(&outside, "secret").expect("outside file");
        let escaped = reader.execute(&ToolCall {
            id: "call-escape".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": outside.to_string_lossy() }),
        });
        assert!(!escaped.ok);
        let _ = fs::remove_file(outside);
        let _ = spill::remove_scope_dir(&scope);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn search_file_reports_case_sensitivity_and_truncates_matches() {
        let root = temp_root();
        fs::write(root.join("src/notes.txt"), "Alpha\nalpha one\nbeta ALPHA\n").expect("notes");
        let tool = SearchFileTool::new(&root);
        let insensitive = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": "src/notes.txt", "pattern": "alpha" }),
        });
        assert!(insensitive.ok, "{}", insensitive.summary);
        assert_eq!(insensitive.data["totalMatches"], 3);
        let sensitive = tool.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": "src/notes.txt", "pattern": "alpha", "caseSensitive": true }),
        });
        assert!(sensitive.ok);
        assert_eq!(sensitive.data["totalMatches"], 1);
        assert_eq!(sensitive.data["matches"][0]["line"], 2);
        let limited = tool.execute(&ToolCall {
            id: "call-3".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": "src/notes.txt", "pattern": "a", "maxMatches": 1 }),
        });
        assert_eq!(limited.data["matches"].as_array().map(Vec::len), Some(1));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn delete_temp_file_only_removes_spill_files() {
        let root = temp_root();
        fs::write(root.join("src/keep.ts"), "export {};\n").expect("keep file");
        let scope = unique_spill_scope("delete");
        let spill_path = spill::write_file(&scope, "call.json", "{}").expect("spill");
        let spill_text = spill_path.to_string_lossy().into_owned();
        let tool = DeleteTempFileTool::new();
        let project_attempt = tool.execute(&ToolCall {
            id: "call-project".to_owned(),
            name: "workspace.delete_temp_file".to_owned(),
            args: json!({ "path": root.join("src/keep.ts").to_string_lossy() }),
        });
        assert!(!project_attempt.ok);
        assert!(root.join("src/keep.ts").is_file());
        let traversal = tool.execute(&ToolCall {
            id: "call-traversal".to_owned(),
            name: "workspace.delete_temp_file".to_owned(),
            args: json!({ "path": format!("{spill_text}/../../keep.txt") }),
        });
        assert!(!traversal.ok);
        let deleted = tool.execute(&ToolCall {
            id: "call-spill".to_owned(),
            name: "workspace.delete_temp_file".to_owned(),
            args: json!({ "path": spill_text }),
        });
        assert!(deleted.ok, "{}", deleted.summary);
        assert!(!spill_path.exists());
        let _ = spill::remove_scope_dir(&scope);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn write_and_patch_refuse_the_approval_owned_goal_file() {
        let root = temp_root();
        let store = std::sync::Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let writer = WriteFileTool::new(root.clone(), std::sync::Arc::clone(&store));
        let blocked = writer.execute(&ToolCall {
            id: "call-goal-write".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({
                "path": ".agents/goals/GOAL.md",
                "content": "# Goal\n\nchanged directly\n"
            }),
        });
        assert!(!blocked.ok);
        assert!(
            blocked.summary.contains("approval-only"),
            "{}",
            blocked.summary
        );
        let goal_path = root.join(".agents/goals/GOAL.md");
        assert!(!goal_path.exists(), "blocked write must not create GOAL.md");
        fs::create_dir_all(goal_path.parent().expect("goal parent")).expect("goal dir");
        fs::write(&goal_path, "# Goal\n\nlive text\n").expect("seed goal");
        let patcher = PatchFileTool::new(root.clone(), store);
        let blocked = patcher.execute(&ToolCall {
            id: "call-goal-patch".to_owned(),
            name: "workspace.patch_file".to_owned(),
            args: json!({
                "path": ".agents\\goals\\..\\goals\\GOAL.md",
                "find": "live",
                "replace": "changed"
            }),
        });
        assert!(!blocked.ok);
        assert_eq!(
            fs::read_to_string(&goal_path).expect("goal file"),
            "# Goal\n\nlive text\n"
        );
        let _ = fs::remove_dir_all(root);
    }
}
