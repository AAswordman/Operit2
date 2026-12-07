import type { ComposeDslContext, ComposeNode } from "../../../../../types/v201/compose-dsl";
import { copy, type ToolDefinition, type ToolParameterSchema, type Workflow, type WorkflowNode, type Value, type Trigger } from "../model";
import { parseNode } from "../validation";
import { format, text } from "../lang.js";

/**
 * Picks the text for the host language.
 *
 * These forms are plain functions rather than components, so they cannot read
 * a Compose state cell; the shared `lang.ts` dictionary resolves text through
 * the same `getLang` source `main.ts` uses for its manifest strings.
 */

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
    ctx.UI.Row({ verticalAlignment: "center", spacing: 8 }, [ctx.UI.Text({ text: label, weight: 1 }), ctx.UI.Text({ text: text("nodeReference"), style: "labelSmall" }),
      ctx.UI.Switch({ checked: referenced, onCheckedChange: checked => {
        if (checked) {
          const source = workflow.nodes.find(node => node.id !== self);
          if (source === undefined) { void ctx.showToast(text("createUpstreamNodeFirst")); return; }
          change({ nodeId: source.id });
        } else change({ value: "" });
      } })]),
    referenced ? choose(ctx, key, text("source"), value.nodeId, workflow.nodes.filter(node => node.id !== self).map(node => ({ value: node.id, label: `${node.name} · ${node.id.slice(-6)}` })), nodeId => change({ nodeId }))
      : field(ctx, key, text("staticValue"), value.value, value => change({ value }), true),
  ]);
}

/** Renders one tool parameter using its declared type and an upstream reference switch. */
function toolParameterField(ctx: ComposeDslContext, key: string, schema: ToolParameterSchema, value: Value, workflow: Workflow, self: string, change: (value: Value) => void): ComposeNode {
  const type = schema.type.trim().toLowerCase();
  const referenced = "nodeId" in value;
  const referenceToggle = ctx.UI.Row({ verticalAlignment: "center", spacing: 8 }, [
    ctx.UI.Text({ text: schema.name + (schema.required ? text("required") : text("optional")), weight: 1 }),
    ctx.UI.Switch({ checked: referenced, onCheckedChange: checked => {
      if (checked) {
        const source = workflow.nodes.find(node => node.id !== self);
        if (source === undefined) { void ctx.showToast(text("createUpstreamNodeFirst")); return; }
        change({ nodeId: source.id });
      } else change({ value: schema.default ?? "" });
    } }),
    ctx.UI.Text({ text: referenced ? text("nodeReference") : text("fixedValue"), style: "labelSmall" }),
  ]);
  const input = referenced
    ? choose(ctx, key + ":source", text("source"), value.nodeId, workflow.nodes.filter(node => node.id !== self).map(node => ({ value: node.id, label: `${node.name} · ${node.id.slice(-6)}` })), nodeId => change({ nodeId }))
    : ["bool", "boolean"].includes(type)
      ? ctx.UI.Row({ verticalAlignment: "center", spacing: 8 }, [
        ctx.UI.Text({ text: value.value === "true" ? text("on") : text("off"), weight: 1 }),
        ctx.UI.Switch({ checked: value.value === "true", onCheckedChange: checked => change({ value: String(checked) }) }),
      ])
      : field(ctx, key, schema.description || schema.name, value.value, value => change({ value }), ["array", "object", "json"].includes(type));
  return ctx.UI.Column({ fillMaxWidth: true, spacing: 5 }, [
    referenceToggle,
    ...(schema.description ? [ctx.UI.Text({ text: schema.description, style: "bodySmall", color: "onSurfaceVariant" })] : []),
    input,
  ]);
}

/** Edits integral values with visible validation instead of silently coercing text. */
function integer(ctx: ComposeDslContext, key: string, label: string, value: number, change: (value: number) => void): ComposeNode {
  return field(ctx, key, label, String(value), raw => {
    if (!/^-?\d+$/.test(raw) || !Number.isSafeInteger(Number(raw))) { void ctx.showToast(text("enterCompleteInteger")); return; }
    change(Number(raw));
  });
}

/** Builds schedule-specific inputs using the original configuration names. */
export function scheduleForm(ctx: ComposeDslContext, node: Trigger, change: (node: WorkflowNode) => void): ComposeNode[] {
  const c = node.triggerConfig;
  /** Replaces one configured schedule field. */
  const set = (key: string, value: string): void => change({ ...node, triggerConfig: { ...c, [key]: value } });
  return [
    choose(ctx, `${node.id}:schedule`, text("scheduleType"), c.schedule_type, [{ value: "interval", label: text("interval") }, { value: "specific_time", label: text("specificTime") }, { value: "cron", label: text("cronExpression") }], value => {
      const config = { enabled: "true", repeat: "true", schedule_type: value };
      if (value === "interval") change({ ...node, triggerConfig: { ...config, interval_ms: "900000" } });
      if (value === "specific_time") change({ ...node, triggerConfig: { ...config, repeat: "false", specific_time: "2026-12-31 12:00:00" } });
      if (value === "cron") change({ ...node, triggerConfig: { ...config, cron_expression: "0 9 * * *" } });
    }),
    ...(c.schedule_type === "interval" ? [field(ctx, `${node.id}:interval`, text("intervalMsMinimum60000"), c.interval_ms, value => set("interval_ms", value))] : []),
    ...(c.schedule_type === "specific_time" ? [field(ctx, `${node.id}:time`, text("localTimeYyyyMmDdHhMmSs"), c.specific_time, value => set("specific_time", value))] : []),
    ...(c.schedule_type === "cron" ? [field(ctx, `${node.id}:cron`, text("cronMinuteHourDayMonthWeekday"), c.cron_expression, value => set("cron_expression", value)),
      choose(ctx, `${node.id}:presets`, text("commonSchedules"), c.cron_expression, [{ value: "0 9 * * *", label: text("everyDay0900") }, { value: "0 9 * * 1-5", label: text("weekdays0900") }, { value: "*/15 * * * *", label: text("every15Minutes") }], value => set("cron_expression", value))] : []),
    ctx.UI.Row({ spacing: 8, verticalAlignment: "center" }, [ctx.UI.Text({ text: text("repeat"), weight: 1 }), ctx.UI.Switch({ checked: c.repeat === "true", onCheckedChange: value => set("repeat", String(value)) })]),
    ctx.UI.Row({ spacing: 8, verticalAlignment: "center" }, [ctx.UI.Text({ text: text("enableSchedule"), weight: 1 }), ctx.UI.Switch({ checked: c.enabled === "true", onCheckedChange: value => set("enabled", String(value)) })]),
    ctx.UI.Text({ text: text("checkedAgainstHostLocalTimeOneMinutePrecisionBackgroundExecutionDependsHostLifecycle"), style: "bodySmall", color: "onSurfaceVariant" }),
  ];
}

/** Renders all node-specific settings with typed parameter references. */
export function nodeForm(ctx: ComposeDslContext, workflow: Workflow, node: WorkflowNode, tools: ToolDefinition[], change: (node: WorkflowNode) => void, configureSchedule: () => void): ComposeNode[] {
  const UI = ctx.UI;
  const content: ComposeNode[] = [
    field(ctx, `${node.id}:name`, text("nodeName"), node.name, name => change({ ...node, name })),
    field(ctx, `${node.id}:description`, text("description"), node.description, description => change({ ...node, description })),
  ];
  if (node.type === "trigger") {
    content.push(choose(ctx, `${node.id}:trigger`, text("triggerType"), node.triggerType, [{ value: "manual", label: text("manual") }, { value: "schedule", label: text("schedule") }, { value: "app_open", label: text("appColdStart") }, { value: "event", label: text("hostEvent") }], value => {
      const next = copy(node);
      next.triggerType = value as Trigger["triggerType"];
      next.triggerConfig = value === "schedule" ? { schedule_type: "interval", interval_ms: "900000", enabled: "true", repeat: "true" } : value === "event" ? { topic: "app.lifecycle.resumed" } : {};
      change(next);
    }));
    if (node.triggerType === "schedule") content.push(UI.Button({ text: text("configureScheduledTrigger"), fillMaxWidth: true, onClick: configureSchedule }), UI.Text({ text: text("scheduledTriggerConfigured"), style: "bodySmall", color: "primary" }));
    if (node.triggerType === "app_open") content.push(UI.Text({ text: text("runsWorkflowOnceAppStarts"), style: "bodySmall", color: "onSurfaceVariant" }));
    if (node.triggerType === "event") content.push(choose(ctx, `${node.id}:topic`, text("event"), node.triggerConfig.topic,
      options(["app.lifecycle.resumed", "system.network.changed", "system.power.connected", "system.power.disconnected", "system.screen.on", "system.screen.off", "system.battery.low", "system.battery.okay"]), topic => change({ ...node, triggerConfig: { topic } })));
  }
  if (node.type === "execute") {
    const orderedTools = [...tools].sort((left, right) => left.name.localeCompare(right.name));
    const selectedTool = orderedTools.find(tool => tool.name === node.actionType);
    content.push(choose(ctx, `${node.id}:tools`, text("toolRun"), node.actionType, orderedTools.map(tool => ({ value: tool.name, label: tool.name })), actionType => {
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
      if (selectedTool.parameters.length === 0) content.push(UI.Text({ text: text("thisToolTakesNoParameters"), style: "bodySmall", color: "onSurfaceVariant" }));
    }
    content.push(UI.Row({ spacing: 8, verticalAlignment: "center" }, [UI.Text({ text: text("javascriptExecutionMode"), weight: 1 }), UI.Switch({ checked: node.jsCode !== null, onCheckedChange: value => change({ ...node, jsCode: value ? "return inputs;" : null }) })]));
    if (node.jsCode !== null) content.push(field(ctx, `${node.id}:js`, text("scriptReturnResultAwaitSupported"), node.jsCode, jsCode => change({ ...node, jsCode }), true), UI.Text({ text: text("inputsTriggerToolsToolcallAvailableScriptRunsInsidePluginEnvironment"), style: "bodySmall" }));
  }
  if (node.type === "condition") content.push(
    parameterField(ctx, `${node.id}:left`, text("leftValue"), node.left, workflow, node.id, left => change({ ...node, left })),
    choose(ctx, `${node.id}:operator`, text("comparison"), node.operator, [
      { value: "EQ", label: "=" }, { value: "NE", label: "≠" }, { value: "GT", label: ">" },
      { value: "GTE", label: "≥" }, { value: "LT", label: "<" }, { value: "LTE", label: "≤" },
      { value: "CONTAINS", label: text("contains") }, { value: "NOT_CONTAINS", label: text("doesNotContain") }, { value: "IN", label: text("isOne") }, { value: "NOT_IN", label: text("isNotOne") },
    ], operator => change(parseNode({ ...node, operator }))),
    parameterField(ctx, `${node.id}:right`, text("rightValueUseJsonArray"), node.right, workflow, node.id, right => change({ ...node, right })),
  );
  if (node.type === "logic") content.push(choose(ctx, `${node.id}:logic`, text("logicOperation"), node.operator, [{ value: "AND", label: text("and") }, { value: "OR", label: text("or") }], operator => change(parseNode({ ...node, operator }))), UI.Text({ text: text("combinesBooleanResultsSucceededIncomingConnections"), style: "bodySmall" }));
  if (node.type === "extract") {
    content.push(choose(ctx, `${node.id}:mode`, text("operationMode"), node.mode, [
      { value: "REGEX", label: text("regexExtract") }, { value: "JSON", label: text("jsonExtract") }, { value: "SUB", label: text("substring") },
      { value: "CONCAT", label: text("concatenate") }, { value: "RANDOM_INT", label: text("randomInteger") }, { value: "RANDOM_STRING", label: text("randomString") },
    ], mode => change(parseNode({ ...node, mode }))));
    if (node.mode !== "RANDOM_INT" && node.mode !== "RANDOM_STRING") content.push(parameterField(ctx, `${node.id}:source`, text("sourceData"), node.source, workflow, node.id, source => change({ ...node, source })));
    if (node.mode === "REGEX" || node.mode === "JSON") content.push(field(ctx, `${node.id}:expression`, node.mode === "JSON" ? text("jsonPathEGData0Name") : text("regularExpression"), node.expression, expression => change({ ...node, expression })));
    if (node.mode === "REGEX") content.push(integer(ctx, `${node.id}:group`, text("captureGroup0WholeMatch"), node.group, group => change({ ...node, group })));
    if (node.mode === "SUB") content.push(integer(ctx, `${node.id}:start`, text("start"), node.startIndex, startIndex => change({ ...node, startIndex })), integer(ctx, `${node.id}:length`, text("length1MeansEnd"), node.length, length => change({ ...node, length })));
    if (node.mode === "CONCAT") {
      node.others.forEach((value, index) => content.push(parameterField(ctx, `${node.id}:other:${index}`, format("valueN", index + 1), value, workflow, node.id, next => change({ ...node, others: node.others.map((item, i) => i === index ? next : item) }))));
      content.push(UI.Button({ text: text("addValue"), onClick: () => change({ ...node, others: [...node.others, { value: "" }] }) }), UI.Button({ text: text("removeLast"), enabled: node.others.length > 0, onClick: () => change({ ...node, others: node.others.slice(0, -1) }) }));
    }
    if (node.mode === "RANDOM_INT" || node.mode === "RANDOM_STRING") {
      content.push(UI.Row({ spacing: 8, verticalAlignment: "center" }, [UI.Text({ text: text("useFixedValue"), weight: 1 }), UI.Switch({ checked: node.useFixed, onCheckedChange: useFixed => change({ ...node, useFixed }) })]));
      if (node.useFixed) content.push(field(ctx, `${node.id}:fixed`, text("fixedValue"), node.fixedValue, fixedValue => change({ ...node, fixedValue })));
      else if (node.mode === "RANDOM_INT") content.push(integer(ctx, `${node.id}:min`, text("minimum"), node.randomMin, randomMin => change({ ...node, randomMin })), integer(ctx, `${node.id}:max`, text("maximumInclusive"), node.randomMax, randomMax => change({ ...node, randomMax })));
      else content.push(integer(ctx, `${node.id}:randomLength`, text("length"), node.randomStringLength, randomStringLength => change({ ...node, randomStringLength })), field(ctx, `${node.id}:charset`, text("characterSet"), node.randomStringCharset, randomStringCharset => change({ ...node, randomStringCharset })));
    }
  }
  return content;
}