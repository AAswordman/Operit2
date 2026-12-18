/** Describes the default shell and the common directory argument once per chat request. */
export async function onEnvironmentPrompt(event: ToolPkg.SystemPromptComposeHookEvent): Promise<ToolPkg.PromptHookObjectResult | null> {
    const payload = event.eventPayload;
    if (payload.stage !== "after_compose_system_prompt" || payload.promptFunctionType !== "CHAT") return null;
    // Headless nodes can share this plugin without providing a terminal host.
    const terminal = await Tools.System.terminal.info().catch((error: unknown) => {
        if (String(error).includes("TerminalHost is not registered for this runtime")) return null;
        throw error;
    });
    if (!terminal) return null;
    const profile = terminal.profiles.find(entry => entry.id === terminal.defaultProfileId);
    if (!profile) throw new Error("Default terminal profile is missing from the Host catalog");
    const shell = `${terminal.platform} · ${profile.name} (${profile.terminal}/${profile.terminalType}, profileId=${profile.id}, available=${profile.available})`;
    const guidance = payload.useEnglish
        ? `Terminal: ${shell}. Operit resolves \`cwd\` from the workspace list (default \`.\`, keep any node prefix) before launch. Never copy VFS paths into commands or scripts. Use \`./file.txt\`, or get an absolute path with \`pwd\` or \`pathlib.Path.cwd()\`. Remote mounts are read-only. Use file tools for writes or unsupported mounts.`
        : `终端：${shell}。\`cwd\` 填工作区路径（默认 \`.\`，保留节点前缀），由 Operit 在启动前解析。命令和脚本里不要照抄 VFS 路径，直接用 \`./文件名\`。绝对路径用 \`pwd\` 或 \`pathlib.Path.cwd()\` 获取。远程挂载只读，写入或不支持挂载时用文件工具。`;
    return { systemPrompt: `${payload.systemPrompt}\n\n${guidance}` };
}
