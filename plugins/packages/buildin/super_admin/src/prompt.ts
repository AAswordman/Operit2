import type { TerminalProfileInfoData } from "../../../../types/v200/results";

/** Adds accurate execution-device and shell semantics to each actual chat request. */
export async function onEnvironmentPrompt(event: ToolPkg.SystemPromptComposeHookEvent): Promise<ToolPkg.PromptHookObjectResult | null> {
    const payload = event.eventPayload;
    if (payload.stage !== "after_compose_system_prompt" || payload.promptFunctionType !== "CHAT") return null;
    const systemPrompt = payload.systemPrompt!;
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
    const metadata = payload.metadata as TerminalPromptMetadata | undefined;
    const mappings = metadata?.terminalPathMappings;
    if (mappings !== undefined) {
        const descriptions = mappings
            .map(mapping => describeProfilePathMapping(mapping, english));
        if (descriptions.length > 0) {
            lines.push(english ? "Terminal directory mappings:" : "终端目录映射：", ...descriptions);
            lines.push(english
                ? "Terminal commands start in `.` for the selected profile. Use only paths listed for that profile. When selecting another profile, pass its `profileId` to the terminal tool. To enter another listed folder, use that profile's terminal path with `cd`, then use relative paths. File-tool VFS paths are not shell paths. If a mapping is unavailable, do not guess a path."
                : "终端命令在所选配置的 `.` 中启动。只使用该配置对应的路径。切换配置时，给终端工具传入对应的 `profileId`。进入其他目录时，使用该配置列出的终端路径执行 `cd`，之后使用相对路径。文件工具的 VFS 路径不是 Shell 路径。映射不可用时不要猜路径。");
        }
    }
    return { systemPrompt: systemPrompt + "\n\n" + lines.join("\n") };
}

type ProfilePathMapping = {
    profileId: string;
    profileName: string;
    terminalType: string;
    filePath: string;
    terminalPath:
        | { kind: "resolved"; available: true; path: string }
        | { kind: "unavailable"; available: false; error: string }
        | { kind: "remote_node"; available: false; ownerNodeId: string };
};

type TerminalPromptMetadata = ToolPkg.HookMetadata & {
    terminalPathMappings?: ProfilePathMapping[];
};

/** Pairs one workspace directory with the path resolved for the exact profile. */
function describeProfilePathMapping(mapping: ProfilePathMapping, english: boolean): string {
    const target = mapping.terminalPath.kind === "resolved"
        ? (english ? `terminal path \`${mapping.terminalPath.path}\`` : `终端路径 \`${mapping.terminalPath.path}\``)
        : mapping.terminalPath.kind === "unavailable"
            ? (english ? `unavailable: ${mapping.terminalPath.error}` : `不可用：${mapping.terminalPath.error}`)
            : (english ? `owned by Core ${mapping.terminalPath.ownerNodeId}` : `属于 Core 节点 ${mapping.terminalPath.ownerNodeId}`);
    return english
        ? `- ${mapping.profileName} (profileId=${mapping.profileId}), file-tool path \`${mapping.filePath}\` → ${target}`
        : `- ${mapping.profileName}（profileId=${mapping.profileId}），文件工具路径 \`${mapping.filePath}\` → ${target}`;
}

/** Describes a profile using only its public identity, shell and availability. */
function describeProfile(profile: TerminalProfileInfoData): string {
    return `${profile.name} (profileId=${profile.id}, ${profile.terminal}/${profile.terminalType}, available=${profile.available})`;
}
