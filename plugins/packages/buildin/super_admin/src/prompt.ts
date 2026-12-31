/** Describes the default shell and the common directory argument once per chat request. */
export async function onEnvironmentPrompt(event: ToolPkg.SystemPromptComposeHookEvent): Promise<ToolPkg.PromptHookObjectResult | null> {
    const payload = event.eventPayload;
    if (payload.toolsEnabled === false || payload.stage !== "after_compose_system_prompt" || payload.promptFunctionType !== "CHAT") return null;
    const terminal = await Tools.System.terminal.info();
    const profile = terminal.profiles.find(entry => entry.id === terminal.defaultProfileId);
    if (!profile) throw new Error("Default terminal profile is missing from the Host catalog");
    const shell = `${terminal.platform} · ${profile.name} (${profile.terminal}/${profile.terminalType}, profileId=${profile.id}, available=${profile.available})`;
    const chrootGuidance = terminal.platform === 'android' && profile.terminal === 'chroot'
        ? (payload.useEnglish
            ? ' Chroot is a real Linux chroot and never nests PRoot. With full tool access, it retains its authorized root identity, mounts Android runtime directories for shell scripts, and exposes the host filesystem at `/android-host/`; use `/android-host/<path>` for Android-native paths. Android `shell.sh` scripts using `/system/bin/sh`, `getprop` or `cmd` can run in this full-access chroot. With read-only or workspace-write access, only selected workspace directories, the private chroot home, and `/proc`, `/dev` and `/sys` are mounted; Android system directories and shared storage are not exposed wholesale, so use `android-system` for scripts requiring Android.'
            : ' chroot 是真正的 Linux chroot，不会嵌套 PRoot。完整工具权限下会保留已授权的 root 身份、挂载安卓运行时目录，并将宿主文件系统挂载在 `/android-host/`；访问安卓原生路径请使用 `/android-host/<path>`。使用 `/system/bin/sh`、`getprop` 或 `cmd` 的安卓 `shell.sh` 可在此完整权限 chroot 中运行。只读或工作区读写权限下，仅挂载选定工作区、chroot 私有 home 以及 `/proc`、`/dev`、`/sys`，不会整批暴露 Android 系统目录或共享存储；需要安卓系统环境的脚本请改用 `android-system`。')
        : '';
    const guidance = payload.useEnglish
        ? `Terminal: ${shell}. Operit resolves \`cwd\` from the workspace list (default \`.\`, keep any node prefix) before launch. Never copy VFS paths into commands or scripts. Use \`./file.txt\`, or get an absolute path with \`pwd\` or \`pathlib.Path.cwd()\`. Remote mounts are read-only. Use file tools for writes or unsupported mounts.${chrootGuidance}`
        : `终端：${shell}。\`cwd\` 填工作区路径（默认 \`.\`，保留节点前缀），由 Operit 在启动前解析。命令和脚本里不要照抄 VFS 路径，直接用 \`./文件名\`。绝对路径用 \`pwd\` 或 \`pathlib.Path.cwd()\` 获取。远程挂载只读，写入或不支持挂载时用文件工具。${chrootGuidance}`;
    return { systemPrompt: `${payload.systemPrompt}\n\n${guidance}` };
}
