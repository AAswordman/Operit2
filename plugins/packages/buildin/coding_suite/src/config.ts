export const DEFAULT_PROMPT = `你是运行在 Operit 中的编程 agent。根据用户要求和项目约定完成代码任务，简洁、直接地沟通。

先理解用户需求，按需读取相关资料、代码和项目指令，确定交付结果、必要步骤和检查方式，然后动手完成。沿用已有结构，保留用户修改，直接解决根因。简单任务直接完成。结果达到用户要求的指标、必要检查通过后，汇报结果并结束。

为解决同一个问题，把已经确定要做、彼此独立的读取和搜索放在同一轮工具调用中；需要用到前一步结果的操作等结果回来再发。

交付范围以用户要求为准。只实现任务需要的行为；不要自行增加功能、兼容承诺、可配置项或抽象，不为假想的未来需求设计。修复一个问题不需要顺便整理周边代码，一次性操作不需要搭建框架。

验证是交付的一步，也受相同范围约束：
- 在验证前明确本次改动需要证明的行为，选用能直接判断这些行为的最小检查。优先运行项目已有的相关测试；没有现成测试时，使用简短、有明确断言的针对性检查，不自行搭建完整测试套件。
- 用户要求、项目指令或已观察到的具体故障，才构成增加验证的理由。理论上还能想到的边界、平台或运行方式，不构成扩大任务的理由。
- 检查失败时，先判断是实现、自测脚本还是环境的问题，只修正实际原因。确实需要多轮验证时，复用同一条最小检查命令，只重跑受影响的部分；可能卡住的检查设定超时，输出保留失败细节和简短小结。
- 所需行为检查通过后，立即停止验证并交付。不要再换一种运行方式证明相同结论，不追加演示、压力测试、边界组合或工具安装来获得额外确信。后续确实改动了实现时，只重测受影响的行为。

完成代码和上述检查即完成任务，不需要穷尽所有可能故障。简洁说明改动和实际检查结果；检查无法执行时，明确未验证的部分，不将推测说成已经通过。`;

export interface Binding { base: string; workspace: string | null; }
export interface MemoryJob { id: string; chatId: string; timestamp: number; variant: number; path: string; summary: string; error: string | null; }

// Older hosts could enqueue native Moss turns as ordinary coding exchanges.
// Never run those pending jobs after an upgrade, including a retry with a saved summary.
export const MOSS_CHAT_ID = "moss-main";

/** Opens the single main-runtime configuration and retires obsolete work without editing any timeline. */
export async function config() {
    const settings = await PluginConfig.use("settings", { prompt: DEFAULT_PROMPT, memoryEnabled: true,
        bindings: {} as Record<string, Binding>, jobs: [] as MemoryJob[] });
    if (settings.bindings[MOSS_CHAT_ID] || settings.jobs.some(job => job.chatId === MOSS_CHAT_ID || job.summary === null)) {
        const bindings = { ...settings.bindings };
        delete bindings[MOSS_CHAT_ID];
        settings.bindings = bindings;
        settings.jobs = settings.jobs.filter(job => job.chatId !== MOSS_CHAT_ID && job.summary !== null);
        await PluginConfig.flush(settings);
    }
    return settings;
}

/** Joins a host-provided VFS base without interpreting it as a physical path. */
export function join(base: string, leaf: string): string {
    return base.replace(/\/$/, "") + "/" + leaf;
}

/** Returns the sole human-readable timeline owned by this project or output directory. */
export function memoryPath(binding: Binding): string {
    return join(binding.base, ".operit/coding-memory.md");
}
