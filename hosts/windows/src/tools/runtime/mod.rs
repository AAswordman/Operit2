use crate::process::background_command;

mod codex_desktop;

use std::env;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use operit_host_api::{
    HostError, HostResult, ManagedRuntimeHost, ManagedRuntimeProcess, ManagedRuntimeProgram,
    RuntimeCommandOutput, RuntimePathAction, RuntimeProcessRequest,
};

#[path = "../../../../common/managed_runtime_process.rs"]
mod managed_runtime_process;
use managed_runtime_process::{
    ensureExecutablePath, findExecutable, runtimeCommand, NativeManagedRuntimeProcess,
};

#[derive(Clone, Default)]
pub struct WindowsManagedRuntimeHost;

impl WindowsManagedRuntimeHost {
    /// Creates a Windows managed runtime host.
    pub fn new() -> Self {
        Self
    }
}

impl ManagedRuntimeHost for WindowsManagedRuntimeHost {
    fn codex_desktop(&self) -> HostResult<std::sync::Arc<dyn operit_host_api::AgentDesktopWindow>> {
        codex_desktop::bind()
    }

    /// Launches external file, editor and terminal intents without constructing shell commands.
    fn openPath(&self, path: &str, action: RuntimePathAction) -> HostResult<()> {
        use std::os::windows::process::CommandExt;
        let is_terminal = matches!(&action, RuntimePathAction::Terminal);
        let target = Path::new(path);
        let directory = if target.is_dir() {
            target
        } else {
            target
                .parent()
                .ok_or_else(|| HostError::new("The target has no parent directory"))?
        };
        let mut command = match action {
            RuntimePathAction::Reveal => {
                let mut command = background_command("explorer.exe");
                let native = path.replace('/', "\\");
                if target.is_dir() {
                    command.arg(native);
                } else {
                    // Explorer only parses /select when the Windows-separated path
                    // is attached to it; a separate argument opens the default root.
                    command.raw_arg(format!("/select,\"{native}\""));
                }
                command
            }
            RuntimePathAction::Terminal => {
                let mut command = std::process::Command::new("cmd.exe");
                command
                    .arg("/k")
                    .current_dir(directory)
                    .creation_flags(0x00000010);
                command
            }
            RuntimePathAction::Application { program, args } => {
                let executable =
                    self.resolveRuntimeExecutable(ManagedRuntimeProgram::Command(program), None)?;
                let mut command = background_command(executable);
                command.args(args).arg(path).current_dir(directory);
                command
            }
        };
        if is_terminal {
            command.spawn()?;
        } else {
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
        }
        Ok(())
    }

    /// Returns the persistent Windows managed runtime workspace directory.
    fn runtimeWorkspaceDir(&self) -> HostResult<String> {
        let localAppData = env::var_os("LOCALAPPDATA").ok_or_else(|| {
            HostError::new("LOCALAPPDATA is required for managed runtime storage")
        })?;
        let dir = PathBuf::from(localAppData)
            .join("app.operit")
            .join(super::storage::app_storage_name())
            .join("managed-runtime");
        std::fs::create_dir_all(&dir)?;
        Ok(dir.to_string_lossy().to_string())
    }

    /// Resolves a managed runtime executable from explicit path or PATH.
    fn resolveRuntimeExecutable(
        &self,
        program: ManagedRuntimeProgram,
        executablePath: Option<&str>,
    ) -> HostResult<String> {
        if let Some(path) = executablePath {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                return ensureExecutablePath(trimmed);
            }
        }

        let names = match program {
            ManagedRuntimeProgram::Node => vec!["node.exe"],
            ManagedRuntimeProgram::Python => vec!["python.exe"],
            ManagedRuntimeProgram::Uv => vec!["uv.exe"],
            ManagedRuntimeProgram::Pnpm => vec!["pnpm.cmd"],
            ManagedRuntimeProgram::Command(ref name) => vec![name.as_str()],
        };
        findExecutable(&names).ok_or_else(|| {
            HostError::new(format!(
                "Managed runtime executable not found for {:?}",
                program
            ))
        })
    }

    /// Starts a persistent managed runtime subprocess with piped stdio.
    fn startRuntimeProcess(
        &self,
        request: RuntimeProcessRequest,
    ) -> HostResult<Box<dyn ManagedRuntimeProcess>> {
        // npm puts a POSIX script called "codex" next to codex.cmd.
        // Own the actual stdio child without changing other command launches.
        let executable = if request.executablePath.is_none()
            && matches!(&request.program, ManagedRuntimeProgram::Command(name) if name == "codex")
            && request.args == ["app-server", "--listen", "stdio://"]
        {
            codex_executable()?
        } else {
            self.resolveRuntimeExecutable(request.program.clone(), request.executablePath.as_deref())?
        };
        let mut command = runtimeCommand(executable, request);
        command.stdin(Stdio::piped());
        command.stdout(Stdio::piped());
        command.stderr(Stdio::piped());

        NativeManagedRuntimeProcess::start(command.spawn()?)
    }

    /// Runs a one-shot managed runtime command and captures output.
    fn runRuntimeCommand(
        &self,
        request: RuntimeProcessRequest,
    ) -> HostResult<RuntimeCommandOutput> {
        let executable = self
            .resolveRuntimeExecutable(request.program.clone(), request.executablePath.as_deref())?;
        let command = runtimeCommand(executable, request);
        NativeManagedRuntimeProcess::run(command)
    }
}

fn codex_executable() -> HostResult<String> {
    let entry = findExecutable(&["codex.exe", "codex.cmd"])
        .ok_or_else(|| HostError::new("Codex CLI is not installed on PATH"))?;
    let path = Path::new(&entry);
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        return Ok(entry);
    }
    let (package, target) = match env::consts::ARCH {
        "x86_64" => ("codex-win32-x64", "x86_64-pc-windows-msvc"),
        "aarch64" => ("codex-win32-arm64", "aarch64-pc-windows-msvc"),
        _ => return Err(HostError::new("Unsupported Windows Codex architecture")),
    };
    let binary = path.with_file_name("node_modules").join("@openai/codex/node_modules/@openai")
        .join(package).join("vendor").join(target).join("bin/codex.exe");
    if !binary.is_file() {
        return Err(HostError::new("The installed Codex CLI has no matching native executable"));
    }
    Ok(binary.to_string_lossy().into_owned())
}
