//! Shared input readers for commands that accept JSON inline, from a file or stdin.
//!
//! Keeping the three forms in one place is what makes `--json '@file'` and
//! `--json -` behave identically across schema, draft, plan and tool commands.

use std::{io::Read, path::Path};

use anyhow::{Context, Result};

/// Reads an input spec: inline text, `@file`, or `-` for stdin.
pub(crate) fn read_spec(spec: &str, stdin: &mut dyn Read) -> Result<String> {
    if spec == "-" {
        read_all(stdin, "stdin")
    } else if let Some(file) = spec.strip_prefix('@') {
        std::fs::read_to_string(file).with_context(|| format!("reading {file}"))
    } else {
        Ok(spec.to_owned())
    }
}

/// Reads a file argument, where `-` means stdin.
pub(crate) fn read_file(file: &Path, stdin: &mut dyn Read) -> Result<String> {
    if file == Path::new("-") {
        read_all(stdin, "stdin")
    } else {
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))
    }
}

/// Drains one reader into a string with a labelled error.
fn read_all(reader: &mut dyn Read, label: &str) -> Result<String> {
    let mut text = String::new();
    reader
        .read_to_string(&mut text)
        .with_context(|| format!("reading from {label}"))?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::Cursor,
        time::{SystemTime, UNIX_EPOCH},
    };

    /// A uniquely named temp directory that cleans itself up.
    struct TestDir(std::path::PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "fnscope-input-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn inline_text_is_returned_unchanged() {
        let mut stdin = Cursor::new(String::new());
        assert_eq!(
            read_spec(r#"{"name":"goal.get"}"#, &mut stdin).expect("inline"),
            r#"{"name":"goal.get"}"#
        );
    }

    #[test]
    fn at_file_reads_the_named_file() {
        let dir = TestDir::new("at-file");
        let file = dir.path().join("body.json");
        fs::write(&file, r#"{"intent":"ship it"}"#).expect("write");
        let mut stdin = Cursor::new(String::new());
        let spec = format!("@{}", file.display());
        assert_eq!(
            read_spec(&spec, &mut stdin).expect("file"),
            r#"{"intent":"ship it"}"#
        );
    }

    #[test]
    fn dash_reads_stdin() {
        let mut stdin = Cursor::new("from stdin".to_owned());
        assert_eq!(read_spec("-", &mut stdin).expect("stdin"), "from stdin");
    }

    #[test]
    fn read_file_accepts_a_path_or_dash() {
        let dir = TestDir::new("file-arg");
        let file = dir.path().join("plan.json");
        fs::write(&file, "plan body").expect("write");
        let mut stdin = Cursor::new(String::new());
        assert_eq!(read_file(&file, &mut stdin).expect("path"), "plan body");

        let mut stdin = Cursor::new("stdin body".to_owned());
        assert_eq!(
            read_file(Path::new("-"), &mut stdin).expect("stdin"),
            "stdin body"
        );
    }

    #[test]
    fn a_missing_file_is_a_labelled_error() {
        let mut stdin = Cursor::new(String::new());
        let error = read_spec("@/definitely/missing.json", &mut stdin).expect_err("missing");
        assert!(error.to_string().contains("missing.json"));
    }
}
