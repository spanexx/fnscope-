//! Service command arguments shared by autostart installers and detached start.

use std::path::PathBuf;

use crate::config::DaemonConfig;

/// One daemon execution line: program + CLI prefix + db/host/port arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceSpec {
    /// Daemon paths and bind settings.
    pub config: DaemonConfig,
    /// Executable to launch (`fnscope-daemon` or `fnscope`).
    pub program: PathBuf,
    /// CLI prefix such as `daemon run` when launched through the main CLI.
    pub prefix_args: Vec<String>,
}

impl ServiceSpec {
    /// Builds a spec from config and invocation prefix.
    pub fn new(config: DaemonConfig, program: PathBuf, prefix_args: Vec<String>) -> Self {
        Self {
            config,
            program,
            prefix_args,
        }
    }

    /// Full argument vector appended after the program path.
    pub fn command_args(&self) -> Vec<String> {
        let mut args = self.prefix_args.clone();
        args.extend([
            "--foreground".to_owned(),
            "--db".to_owned(),
            self.config.db_path.to_string_lossy().into_owned(),
            "--host".to_owned(),
            self.config.bind.ip().to_string(),
            "--port".to_owned(),
            self.config.bind.port().to_string(),
        ]);
        args
    }
}
