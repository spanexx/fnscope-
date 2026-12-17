//! Cross-platform child-process helpers for agent runtimes.
//!
//! Agent sidecars and adapters are implementation details: on Windows they must
//! never flash or open a console window in front of the fnscope UI.

use std::process::Command;

/// Windows `CREATE_NO_WINDOW` creation flag.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Suppresses a child console window on Windows; a no-op elsewhere.
pub(crate) fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}
