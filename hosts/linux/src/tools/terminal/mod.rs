//! The Linux bash profile shares the POSIX process and mount lifecycle.
use operit_host_api::{HostResult, TerminalDirectory, TerminalDirectoryMount};
use operit_host_native_terminal::{PtyHost, PtyPlatform};
use std::sync::Arc;

pub type LinuxTerminalHost = PtyHost<Linux>;

#[derive(Clone)]
pub struct Linux;
impl PtyPlatform for Linux {
    const NAME: &'static str = "linux";
    const DESCRIPTION: &'static str = "Linux bash terminal";
    const LABEL: &'static str = "terminalBuiltinLinux";
    const OUTPUT_LIMIT: usize = 1024 * 1024;
    const CUSTOM_PROFILES: bool = true;

    /// Exposes a session-scoped FUSE mount to the native shell.
    fn mount(directory: Arc<dyn TerminalDirectory>) -> HostResult<TerminalDirectoryMount> {
        operit_host_native_common::TerminalDirectory::desktop(directory)
    }
}

#[cfg(test)]
mod tests {
    use super::LinuxTerminalHost;
    const TERMINAL: &str = "native";
    const PRIMARY_TERMINAL_TYPE: &str = "bash";
    use operit_host_api::TerminalHost;

    #[test]
    fn linux_command_block_completes_in_pty() {
        let host = LinuxTerminalHost::new();
        let session = host
            .createOrGetSession("linux_terminal_marker")
            .expect("create terminal session");
        let result = host
            .executeInSession(
                &session.sessionId,
                "printf 'hello\\n'; [ -t 0 ] && echo tty=yes || echo tty=no",
                3000,
            )
            .expect("execute terminal command");

        assert!(!result.timedOut);
        assert_eq!(result.exitCode, 0);
        assert_eq!(result.output, "hello\ntty=yes");
    }

    #[test]
    fn linux_screen_records_prompt_command_output_prompt() {
        let host = LinuxTerminalHost::new();
        let session = host
            .createOrGetSession("linux_terminal_screen")
            .expect("create terminal session");
        let workingDir = std::env::current_dir().unwrap().display().to_string();
        let prompt = format!("{workingDir} $ ");
        let command = "printf 'screen-ok\\n'";

        let initialScreen = host
            .getSessionScreen(&session.sessionId)
            .expect("get initial screen");
        assert_eq!(initialScreen.content, prompt);

        let result = host
            .executeInSession(&session.sessionId, command, 3000)
            .expect("execute terminal command");
        let screen = host
            .getSessionScreen(&session.sessionId)
            .expect("get terminal screen");

        assert!(!result.timedOut);
        assert_eq!(result.output, "screen-ok");
        assert_eq!(
            screen.content.split('\n').collect::<Vec<_>>(),
            vec![
                format!("{prompt}{command}"),
                "screen-ok".to_string(),
                prompt
            ]
        );
        assert!(!screen.commandRunning);
    }

    #[test]
    fn visible_linux_sessions_are_listed_as_pty() {
        let host = LinuxTerminalHost::new();
        let created = host
            .createOrGetSession("linux_visible_ai")
            .expect("create visible terminal session");
        let manual = host
            .startPtySession(
                "linux_visible_manual",
                TERMINAL,
                PRIMARY_TERMINAL_TYPE,
                &std::env::current_dir().unwrap().display().to_string(),
                24,
                80,
            )
            .expect("start manual terminal session");

        let sessions = host.listSessions().expect("list terminal sessions");
        let createdEntry = sessions
            .iter()
            .find(|entry| entry.sessionId == created.sessionId)
            .expect("created terminal listed");
        let manualEntry = sessions
            .iter()
            .find(|entry| entry.sessionId == manual)
            .expect("manual terminal listed");

        assert_eq!(createdEntry.sessionKind, "pty");
        assert_eq!(createdEntry.terminalType, PRIMARY_TERMINAL_TYPE);
        assert_eq!(manualEntry.sessionKind, "pty");
        assert_eq!(manualEntry.terminalType, PRIMARY_TERMINAL_TYPE);
    }

    #[test]
    fn linux_pty_session_preserves_working_directory() {
        let host = LinuxTerminalHost::new();
        let session = host
            .createOrGetSession("linux_terminal_cwd")
            .expect("create terminal session");

        let cdResult = host
            .executeInSession(&session.sessionId, "cd /tmp", 3000)
            .expect("cd in terminal session");
        let pwdResult = host
            .executeInSession(&session.sessionId, "pwd", 3000)
            .expect("pwd in terminal session");

        assert!(!cdResult.timedOut);
        assert_eq!(cdResult.exitCode, 0);
        assert_eq!(pwdResult.output, "/tmp");
        assert_eq!(pwdResult.exitCode, 0);
    }
}
