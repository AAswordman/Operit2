use std::sync::Arc;

use operit_host_api::{
    HostResult, ManagedRuntimeHost, ManagedRuntimeProcess, ManagedRuntimeProgram,
    RuntimeCommandOutput, RuntimeProcessRequest, RuntimeStorageHost, TerminalProfile,
    TerminalProfileSettings,
};

use crate::runtime_common::{
    buildAndroidProotCommand, requiredAndroidRuntimePath, PROOT_NO_SECCOMP,
};

#[path = "../../common/managed_runtime_process.rs"]
mod managed_runtime_process;
use managed_runtime_process::NativeManagedRuntimeProcess;

#[derive(Clone)]
pub struct AndroidManagedRuntimeHost {
    runtimeStorage: Arc<dyn RuntimeStorageHost>,
}

impl AndroidManagedRuntimeHost {
    /// Creates an Android managed runtime host using the device's terminal profile registry.
    pub fn new(runtimeStorage: Arc<dyn RuntimeStorageHost>) -> Self {
        Self { runtimeStorage }
    }

    /// Returns the preferred configured chroot, if one is valid and Root can launch it.
    fn configuredChrootProfile(&self) -> HostResult<Option<TerminalProfile>> {
        let path = operit_host_api::RuntimeStorageLayout::TERMINAL_PROFILES_PATH;
        if !self.runtimeStorage.exists(path)? {
            return Ok(None);
        }
        let settings = TerminalProfileSettings::fromBytes(&self.runtimeStorage.readBytes(path)?)?;
        settings.validate()?;
        let profile = settings
            .profiles
            .iter()
            .filter(|profile| profile.terminal == "chroot" && profile.terminalType == "bash")
            .min_by_key(|profile| profile.id != settings.defaultProfileId)
            .cloned();
        Ok(profile.filter(crate::terminal::androidChrootProfileAvailable))
    }

    /// Builds a managed command with chroot preferred and PRoot as the availability fallback.
    fn buildRuntimeCommand(
        &self,
        executable: &str,
        request: &RuntimeProcessRequest,
    ) -> HostResult<std::process::Command> {
        if let Some(profile) = self.configuredChrootProfile()? {
            crate::terminal::validateAndroidChrootExecutable(&profile, executable)?;
            return crate::terminal::buildAndroidChrootRuntimeCommand(
                &profile,
                executable,
                &request.args,
                request.cwd.as_deref(),
                &request.env,
            );
        }
        let mut command = buildAndroidProotCommand(executable, request.cwd.as_deref())?;
        command.args(&request.args);
        command.envs(&request.env);
        command.env_remove(PROOT_NO_SECCOMP);
        command.stdin(std::process::Stdio::piped());
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::piped());
        Ok(command)
    }
}

impl ManagedRuntimeHost for AndroidManagedRuntimeHost {
    /// Returns the persistent Android managed runtime workspace directory.
    fn runtimeWorkspaceDir(&self) -> HostResult<String> {
        let internalRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?;
        let dir = internalRoot.join("managed_runtime");
        std::fs::create_dir_all(&dir)?;
        Ok(dir.to_string_lossy().to_string())
    }

    /// Resolves a managed runtime executable inside the Android rootfs.
    fn resolveRuntimeExecutable(
        &self,
        program: ManagedRuntimeProgram,
        executablePath: Option<&str>,
    ) -> HostResult<String> {
        let executable = match executablePath.map(str::trim) {
            Some(value) if !value.is_empty() => value.to_string(),
            _ => match program {
                ManagedRuntimeProgram::Node => "/usr/bin/node".to_string(),
                ManagedRuntimeProgram::Python => "/usr/bin/python3".to_string(),
                ManagedRuntimeProgram::Uv => "/usr/bin/uv".to_string(),
                ManagedRuntimeProgram::Pnpm => "/usr/bin/pnpm".to_string(),
                ManagedRuntimeProgram::Command(name) => name,
            },
        };
        if let Some(profile) = self.configuredChrootProfile()? {
            crate::terminal::validateAndroidChrootExecutable(&profile, &executable)?;
        } else {
            crate::runtime_common::validateRootfsExecutable(&executable)?;
        }
        Ok(executable)
    }

    /// Starts a persistent managed runtime process in chroot when available, otherwise PRoot.
    fn startRuntimeProcess(
        &self,
        request: RuntimeProcessRequest,
    ) -> HostResult<Box<dyn ManagedRuntimeProcess>> {
        let executable = self
            .resolveRuntimeExecutable(request.program.clone(), request.executablePath.as_deref())?;
        let mut command = self.buildRuntimeCommand(&executable, &request)?;

        NativeManagedRuntimeProcess::start(command.spawn()?)
    }

    /// Runs a one-shot managed runtime command in chroot when available, otherwise PRoot.
    fn runRuntimeCommand(
        &self,
        request: RuntimeProcessRequest,
    ) -> HostResult<RuntimeCommandOutput> {
        let executable = self
            .resolveRuntimeExecutable(request.program.clone(), request.executablePath.as_deref())?;
        let command = self.buildRuntimeCommand(&executable, &request)?;
        NativeManagedRuntimeProcess::run(command)
    }
}
