//! Invocation backend shared by CLI parsing and server configuration.

use clap::ValueEnum;

/// Execution backend selected by `--invoke`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum InvokeKind {
    /// Return deterministic simulated traces without running project code.
    Simulate,
    /// Import and call the real function with `node`.
    Node,
    /// Import and call the real function with a Python 3 interpreter.
    Python,
    /// Import and call the real function with `go`.
    Go,
    /// Build and call the real function with `cargo`.
    Rust,
}

impl From<InvokeKind> for fnscope_server::InvokeMode {
    /// Maps the CLI value onto the server crate's invoke mode.
    fn from(kind: InvokeKind) -> Self {
        match kind {
            InvokeKind::Simulate => Self::Simulate,
            InvokeKind::Node => Self::Node,
            InvokeKind::Python => Self::Python,
            InvokeKind::Go => Self::Go,
            InvokeKind::Rust => Self::Rust,
        }
    }
}
