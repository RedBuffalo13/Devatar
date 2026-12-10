//! Child-process spawning that stays invisible on Windows.

/// Silence a child process on Windows: without CREATE_NO_WINDOW every
/// console-subsystem helper (llama-server, sd-server, devin, tar, probes)
/// allocates a visible console window that flashes at the owner. No-op on
/// other platforms.
pub fn silent(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
