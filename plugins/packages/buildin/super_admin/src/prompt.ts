import type { TerminalProfileInfoData } from "../../../../types/v200/results";

/** Adds accurate execution-device and shell semantics to each actual chat request. */
export async function onEnvironmentPrompt(event: ToolPkg.SystemPromptComposeHookEvent): Promise<ToolPkg.PromptHookObjectResult | null> {
    const payload = event.eventPayload;
    if (payload.stage !== "after_compose_system_prompt" || payload.promptFunctionType !== "CHAT") return null;
    if (typeof payload.systemPrompt !== "string") throw new Error("Terminal environment requires the composed system prompt");
    const terminal = await Tools.System.terminal.info();
    const defaultProfile = terminal.profiles.find(profile => profile.id === terminal.defaultProfileId);
    if (!defaultProfile) throw new Error("Default terminal profile is missing from the Host catalog");
    const english = payload.useEnglish === true;
    const lines = [
        (english ? "Terminal environment (Core): " : "终端环境（Core）：") + terminal.platform,
        (english ? "Default: " : "默认：") + describeProfile(defaultProfile),
    ];
    for (const profile of terminal.profiles) {
        if (profile.id !== terminal.defaultProfileId) {
            lines.push((english ? "Other: " : "其他：") + describeProfile(profile));
        }
    }
    const workspace = payload.metadata?.workspacePath;
    const output = payload.metadata?.outputPath;
    if (typeof workspace === "string" && workspace !== "") {
        lines.push((english ? "Directory (VFS): " : "目录（VFS）：") + workspace);
    } else if (typeof output === "string" && output !== "") {
        lines.push((english ? "Directory (VFS): " : "目录（VFS）：") + output);
    }
    return { systemPrompt: payload.systemPrompt + "\n\n" + lines.join("\n") };
}

/** Describes a profile using only its public identity, shell and availability. */
function describeProfile(profile: TerminalProfileInfoData): string {
    return `${profile.name} (profileId=${profile.id}, ${profile.terminal}/${profile.terminalType}, available=${profile.available})`;
}
