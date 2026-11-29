import type { ComposeDslContext, ComposeNode } from "../../../../../types/compose-dsl";
import { copy, type ToolDefinition, type ToolParameterSchema, type Workflow, type WorkflowNode, type Value, type Trigger } from "../model";
import { parseNode } from "../validation";

/**
 * Picks the text for the host language.
 *
 * These forms are plain functions rather than components, so they cannot read
 * a Compose state cell; `getLang` is the same source `main.ts` uses for its
 * manifest strings. Keeping the lookup in one place means a new label only has
 * to supply its two texts.
 */
function en(english: string, chinese: string): string {
  return getLang().toLowerCase().startsWith("en") ? english : chinese;
}

/** Creates a keyed, controlled text field. */
export function field(ctx: ComposeDslContext, key: string, label: string, value: string, change: (value: string) => void, multiline = false): ComposeNode {
  return ctx.UI.OutlinedTextField({ key, label, value, onValueChange: change, singleLine: !multiline, minLines: multiline ? 3 : 1, maxLines: multiline ? 5 : 1, fillMaxWidth: true });
}

/** Presents the outlined dropdown used by the Kotlin node dialogs. */
export function choose(ctx: ComposeDslContext, key: string, label: string, value: string, options: { value: string; label: string }[], change: (value: string) => void): ComposeNode {
  const option = options.find(item => item.value === value);
  return ctx.UI.DropdownMenu({ key, label, text: option === undefined ? value : option.label,
    fillMaxWidth: true, onClick: (index: number) => change(options[index].value),
  }, options.map(item => ctx.UI.Text({ text: item.label, paddingVertical: 8 })));
}

/** Builds choices whose values and labels are identical. */
export function options(values: string[]): { value: string; label: string }[] { return values.map(value => ({ value, label: value })); }

/** Edits a literal value or an exact upstream-node reference. */
function parameterField(ctx: ComposeDslContext, key: string, label: string, value: Value, workflow: Workflow, self: string, change: (value: Value) => void): ComposeNode {
  const referenced = "nodeId" in value;
  return ctx.UI.Column({ fillMaxWidth: true, spacing: 6 }, [
    ctx.UI.Row({ verticalAlignment: "center", spacing: 8 }, [ctx.UI.Text({ text: label, weight: 1 }), ctx.UI.Text({ text: en("Node reference", "引用节点"), style: "labelSmall" }),
      ctx.UI.Switch({ checked: referenced, onCheckedChange: checked => {
        if (checked) {
          const source = workflow.nodes.find(node => node.id !== self);
          if (source === undefined) { void ctx.showToast(en("Create an upstream node first", "请先创建上游节点")); return; }
          change({ nodeId: source.id });
        } else change({ value: "" });
      } })]),
    referenced ? choose(ctx, key, en("Source", "来源"), value.nodeId, workflow.nodes.filter(node => node.id !== self).map(node => ({ value: node.id, label: `${node.name} · ${node.id.slice(-6)}` })), nodeId => change({ nodeId }))
      : field(ctx, key, en("Static value", "静态值"), value.value, text => change({ value: text }), true),
  ]);
}

/** Renders one tool parameter using its declared type and an upstream reference switch. */
function toolParameterField(ctx: ComposeDslContext, key: string, schema: ToolParameterSchema, value: Value, workflow: Workflow, self: string, change: (value: Value) => void): ComposeNode {
  const type = schema.type.trim().toLowerCase();
  const referenced = "nodeId" in value;
  const referenceToggle = ctx.UI.Row({ verticalAlignment: "center", spacing: 8 }, [
    ctx.UI.Text({ text: schema.name + (schema.required ? en(" · required", " · 必填") : en(" · optional", " · 可选")), weight: 1 }),
    ctx.UI.Switch({ checked: referenced, onCheckedChange: checked => {
      if (checked) {
        const source = workflow.nodes.find(node => node.id !== self);
        if (source === undefined) { void ctx.showToast(en("Create an upstream node first", "请先创建上游节点")); return; }
        change({ nodeId: source.id });
      } else change({ value: schema.default ?? "" });
    } }),
    ctx.UI.Text({ text: referenced ? en("Node reference", "引用节点") : en("Fixed value", "固定值"), style: "labelSmall" }),
  ]);
  const input = referenced
    ? choose(ctx, key + ":source", en("Source", "来源"), value.nodeId, workflow.nodes.filter(node => node.id !== self).map(node => ({ value: node.id, label: `${node.name} · ${node.id.slice(-6)}` })), nodeId => change({ nodeId }))
    : ["bool", "boolean"].includes(type)
      ? ctx.UI.Row({ verticalAlignment: "center", spacing: 8 }, [
        ctx.UI.Text({ text: value.value === "true" ? en("On", "开启") : en("Off", "关闭"), weight: 1 }),
        ctx.UI.Switch({ checked: value.value === "true", onCheckedChange: checked => change({ value: String(checked) }) }),
      ])
      : field(ctx, key, schema.description || schema.name, value.value, text => change({ value: text }), ["array", "object", "json"].includes(type));
  return ctx.UI.Column({ fillMaxWidth: true, spacing: 5 }, [
    referenceToggle,
    ...(schema.description ? [ctx.UI.Text({ text: schema.description, style: "bodySmall", color: "onSurfaceVariant" })] : []),
    input,
  ]);
}

/** Edits integral values with visible validation instead of silently coercing text. */
function integer(ctx: ComposeDslContext, key: string, label: string, value: number, change: (value: number) => void): ComposeNode {
  return field(ctx, key, label, String(value), text => {
    if (!/^-?\d+$/.test(text) || !Number.isSafeInteger(Number(text))) { void ctx.showToast(en("Enter a complete integer", "请输入完整整数")); return; }
    change(Number(text));
  });
}

/** Builds schedule-specific inputs using the original configuration names. */
export function scheduleForm(ctx: ComposeDslContext, node: Trigger, change: (node: WorkflowNode) => void): ComposeNode[] {
  const c = node.triggerConfig;
  /** Replaces one configured schedule field. */
  const set = (key: string, value: string): void => change({ ...node, triggerConfig: { ...c, [key]: value } });
  return [
    choose(ctx, `${node.id}:schedule`, en("Schedule type", "定时类型"), c.schedule_type, [{ value: "interval", label: en("Interval", "间隔执行") }, { value: "specific_time", label: en("Specific time", "指定时间") }, { value: "cron", label: en("Cron expression", "Cron 表达式") }], value => {
      const config = { enabled: "true", repeat: "true", schedule_type: value };
      if (value === "interval") change({ ...node, triggerConfig: { ...config, interval_ms: "900000" } });
      if (value === "specific_time") change({ ...node, triggerConfig: { ...config, repeat: "false", specific_time: "2026-12-31 12:00:00" } });
      if (value === "cron") change({ ...node, triggerConfig: { ...config, cron_expression: "0 9 * * *" } });
    }),
    ...(c.schedule_type === "interval" ? [field(ctx, `${node.id}:interval`, en("Interval (ms, minimum 60000)", "间隔（毫秒，最小 60000）"), c.interval_ms, value => set("interval_ms", value))] : []),
    ...(c.schedule_type === "specific_time" ? [field(ctx, `${node.id}:time`, en("Local time YYYY-MM-DD HH:mm:ss", "本地时间 YYYY-MM-DD HH:mm:ss"), c.specific_time, value => set("specific_time", value))] : []),
    ...(c.schedule_type === "cron" ? [field(ctx, `${node.id}:cron`, en("Cron: minute hour day month weekday", "Cron：分 时 日 月 周"), c.cron_expression, value => set("cron_expression", value)),
      choose(ctx, `${node.id}:presets`, en("Common schedules", "常用定时"), c.cron_expression, [{ value: "0 9 * * *", label: en("Every day 09:00", "每天 09:00") }, { value: "0 9 * * 1-5", label: en("Weekdays 09:00", "工作日 09:00") }, { value: "*/15 * * * *", label: en("Every 15 minutes", "每 15 分钟") }], value => set("cron_expression", value))] : []),
    ctx.UI.Row({ spacing: 8, verticalAlignment: "center" }, [ctx.UI.Text({ text: en("Repeat", "重复"), weight: 1 }), ctx.UI.Switch({ checked: c.repeat === "true", onCheckedChange: value => set("repeat", String(value)) })]),
    ctx.UI.Row({ spacing: 8, verticalAlignment: "center" }, [ctx.UI.Text({ text: en("Enable schedule", "启用定时"), weight: 1 }), ctx.UI.Switch({ checked: c.enabled === "true", onCheckedChange: value => set("enabled", String(value)) })]),
    ctx.UI.Text({ text: en("Checked against the host local time, with one-minute precision. Background execution depends on the host lifecycle.", "按宿主本地时间检查，精度为一分钟。后台运行能力取决于宿主生命周期。"), style: "bodySmall", color: "onSurfaceVariant" }),
  ];
}

/** Renders all node-specific settings with typed parameter references. */
export function nodeForm(ctx: ComposeDslContext, workflow: Workflow, node: WorkflowNode, tools: ToolDefinition[], change: (node: WorkflowNode) => void, configureSchedule: () => void): ComposeNode[] {
  const UI = ctx.UI;
  const content: ComposeNode[] = [
    field(ctx, `${node.id}:name`, en("Node name", "节点名称"), node.name, name => change({ ...node, name })),
    field(ctx, `${node.id}:description`, en("Description", "说明"), node.description, description => change({ ...node, description })),
  ];
  if (node.type === "trigger") {
    content.push(choose(ctx, `${node.id}:trigger`, en("Trigger type", "触发方式"), node.triggerType, [{ value: "manual", label: en("Manual", "手动") }, { value: "schedule", label: en("Schedule", "定时") }, { value: "app_open", label: en("App cold start", "应用冷启动") }, { value: "event", label: en("Host event", "宿主事件") }], value => {
      const next = copy(node);
      next.triggerType = value as Trigger["triggerType"];
      next.triggerConfig = value === "schedule" ? { schedule_type: "interval", interval_ms: "900000", enabled: "true", repeat: "true" } : value === "event" ? { topic: "app.lifecycle.resumed" } : {};
      change(next);
    }));
    if (node.triggerType === "schedule") content.push(UI.Button({ text: en("Configure scheduled trigger", "配置定时触发"), fillMaxWidth: true, onClick: configureSchedule }), UI.Text({ text: en("Scheduled trigger configured", "已配置定时触发"), style: "bodySmall", color: "primary" }));
    if (node.triggerType === "app_open") content.push(UI.Text({ text: en("Runs this workflow once the app starts.", "应用启动后自动触发此工作流。"), style: "bodySmall", color: "onSurfaceVariant" }));
    if (node.triggerType === "event") content.push(choose(ctx, `${node.id}:topic`, en("Event", "事件"), node.triggerConfig.topic,
      options(["app.lifecycle.resumed", "system.network.changed", "system.power.connected", "system.power.disconnected", "system.screen.on", "system.screen.off", "system.battery.low", "system.battery.okay"]), topic => change({ ...node, triggerConfig: { topic } })));
  }
  if (node.type === "execute") {
    const orderedTools = [...tools].sort((left, right) => left.name.localeCompare(right.name));
    const selectedTool = orderedTools.find(tool => tool.name === node.actionType);
    content.push(choose(ctx, `${node.id}:tools`, en("Tool to run", "执行工具"), node.actionType, orderedTools.map(tool => ({ value: tool.name, label: tool.name })), actionType => {
      const tool = orderedTools.find(item => item.name === actionType);
      if (tool === undefined) throw new Error(`工具元数据不存在：${actionType}`);
      const actionConfig = Object.fromEntries(tool.parameters.map(parameter => [parameter.name, node.actionConfig[parameter.name] ?? { value: parameter.default ?? "" }]));
      change({ ...node, actionType, actionConfig });
    }));
    if (selectedTool?.description) content.push(UI.Text({ text: selectedTool.description, style: "bodySmall", color: "onSurfaceVariant" }));
    if (selectedTool) {
      for (const schema of selectedTool.parameters) {
        content.push(toolParameterField(ctx, `${node.id}:param:${schema.name}`, schema, node.actionConfig[schema.name] ?? { value: schema.default ?? "" }, workflow, node.id,
          next => change({ ...node, actionConfig: { ...node.actionConfig, [schema.name]: next } })));
      }
      if (selectedTool.parameters.length === 0) content.push(UI.Text({ text: en("This tool takes no parameters", "此工具不需要参数"), style: "bodySmall", color: "onSurfaceVariant" }));
    }
    content.push(UI.Row({ spacing: 8, verticalAlignment: "center" }, [UI.Text({ text: en("JavaScript execution mode", "JavaScript 执行模式"), weight: 1 }), UI.Switch({ checked: node.jsCode !== null, onCheckedChange: value => change({ ...node, jsCode: value ? "return inputs;" : null }) })]));
    if (node.jsCode !== null) content.push(field(ctx, `${node.id}:js`, en("Script (return the result, await is supported)", "脚本（return 返回结果，支持 await）"), node.jsCode, jsCode => change({ ...node, jsCode }), true), UI.Text({ text: en("inputs, trigger, Tools and toolCall are available. The script runs inside the plugin environment.", "可用 inputs、trigger、Tools 和 toolCall。脚本直接运行在插件环境中。"), style: "bodySmall" }));
  }
  if (node.type === "condition") content.push(
    parameterField(ctx, `${node.id}:left`, en("Left value", "左值"), node.left, workflow, node.id, left => change({ ...node, left })),
    choose(ctx, `${node.id}:operator`, en("Comparison", "比较方式"), node.operator, [
      { value: "EQ", label: "=" }, { value: "NE", label: "≠" }, { value: "GT", label: ">" },
      { value: "GTE", label: "≥" }, { value: "LT", label: "<" }, { value: "LTE", label: "≤" },
      { value: "CONTAINS", label: en("contains", "包含") }, { value: "NOT_CONTAINS", label: en("does not contain", "不包含") }, { value: "IN", label: en("is one of", "属于") }, { value: "NOT_IN", label: en("is not one of", "不属于") },
    ], operator => change(parseNode({ ...node, operator }))),
    parameterField(ctx, `${node.id}:right`, en("Right value (use a JSON array for IN)", "右值（IN 使用 JSON 数组）"), node.right, workflow, node.id, right => change({ ...node, right })),
  );
  if (node.type === "logic") content.push(choose(ctx, `${node.id}:logic`, en("Logic operation", "逻辑运算"), node.operator, [{ value: "AND", label: en("and", "且") }, { value: "OR", label: en("or", "或") }], operator => change(parseNode({ ...node, operator }))), UI.Text({ text: en("Combines the boolean results that succeeded on the incoming connections.", "对输入连线中成功完成的布尔结果运算。"), style: "bodySmall" }));
  if (node.type === "extract") {
    content.push(choose(ctx, `${node.id}:mode`, en("Operation mode", "运算模式"), node.mode, [
      { value: "REGEX", label: en("Regex extract", "正则提取") }, { value: "JSON", label: en("JSON extract", "JSON 提取") }, { value: "SUB", label: en("Substring", "截取字符串") },
      { value: "CONCAT", label: en("Concatenate", "拼接字符串") }, { value: "RANDOM_INT", label: en("Random integer", "随机整数") }, { value: "RANDOM_STRING", label: en("Random string", "随机字符串") },
    ], mode => change(parseNode({ ...node, mode }))));
    if (node.mode !== "RANDOM_INT" && node.mode !== "RANDOM_STRING") content.push(parameterField(ctx, `${node.id}:source`, en("Source data", "源数据"), node.source, workflow, node.id, source => change({ ...node, source })));
    if (node.mode === "REGEX" || node.mode === "JSON") content.push(field(ctx, `${node.id}:expression`, node.mode === "JSON" ? en("JSON path, e.g. $.data[0].name", "JSON 路径，例如 $.data[0].name") : en("Regular expression", "正则表达式"), node.expression, expression => change({ ...node, expression })));
    if (node.mode === "REGEX") content.push(integer(ctx, `${node.id}:group`, en("Capture group (0 is the whole match)", "捕获组（0 表示整个匹配）"), node.group, group => change({ ...node, group })));
    if (node.mode === "SUB") content.push(integer(ctx, `${node.id}:start`, en("Start", "起点"), node.startIndex, startIndex => change({ ...node, startIndex })), integer(ctx, `${node.id}:length`, en("Length (-1 means to the end)", "长度（-1 表示到结尾）"), node.length, length => change({ ...node, length })));
    if (node.mode === "CONCAT") {
      node.others.forEach((value, index) => content.push(parameterField(ctx, `${node.id}:other:${index}`, en(`Value ${index + 1}`, `拼接值 ${index + 1}`), value, workflow, node.id, next => change({ ...node, others: node.others.map((item, i) => i === index ? next : item) }))));
      content.push(UI.Button({ text: en("Add value", "添加拼接值"), onClick: () => change({ ...node, others: [...node.others, { value: "" }] }) }), UI.Button({ text: en("Remove last", "移除最后一项"), enabled: node.others.length > 0, onClick: () => change({ ...node, others: node.others.slice(0, -1) }) }));
    }
    if (node.mode === "RANDOM_INT" || node.mode === "RANDOM_STRING") {
      content.push(UI.Row({ spacing: 8, verticalAlignment: "center" }, [UI.Text({ text: en("Use a fixed value", "使用固定值"), weight: 1 }), UI.Switch({ checked: node.useFixed, onCheckedChange: useFixed => change({ ...node, useFixed }) })]));
      if (node.useFixed) content.push(field(ctx, `${node.id}:fixed`, en("Fixed value", "固定值"), node.fixedValue, fixedValue => change({ ...node, fixedValue })));
      else if (node.mode === "RANDOM_INT") content.push(integer(ctx, `${node.id}:min`, en("Minimum", "最小值"), node.randomMin, randomMin => change({ ...node, randomMin })), integer(ctx, `${node.id}:max`, en("Maximum (inclusive)", "最大值（包含）"), node.randomMax, randomMax => change({ ...node, randomMax })));
      else content.push(integer(ctx, `${node.id}:randomLength`, en("Length", "长度"), node.randomStringLength, randomStringLength => change({ ...node, randomStringLength })), field(ctx, `${node.id}:charset`, en("Character set", "字符集"), node.randomStringCharset, randomStringCharset => change({ ...node, randomStringCharset })));
    }
  }
  return content;
}