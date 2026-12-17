//! Lets CLI subcommands print to the terminal they were started from.

/// On Windows release builds the app has no console of its own; attach to the
/// parent's so `println!` output is visible. No-op elsewhere.
pub fn attach_parent() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: plain Win32 call without pointers; failure is harmless.
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
