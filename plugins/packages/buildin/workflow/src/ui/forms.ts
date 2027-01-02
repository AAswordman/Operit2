import type { ComposeDslContext, ComposeNode } from "../../../../../types/v201/compose-dsl";
import { copy, type ToolDefinition, type ToolParameterSchema, type Workflow, type WorkflowNode, type Value, type Trigger } from "../model";
import { parseNode } from "../validation";
import { format, text } from "../lang.js";

import { satin, kinds } from "./satin";

/** Shows a full-width Satin selector with a host-owned menu. */
export function choose(ctx: ComposeDslContext, key: string, label: string, value: string, options: { value: string; label: string }[], change: (value: string) => void): ComposeNode {
  const { UI } = ctx, ui = satin(ctx);
  const option = options.find(item => item.value === value);
  return UI.PopupMenu({ key, tooltip: label, fillMaxWidth: true, menuMaxWidth: 300, enabled: options.length > 0,
    items: options.map(item => ({ label: item.label, icon: item.value === value ? "Check" : "RadioButtonUnchecked" })),
    onSelected: index => { if (options[index].value !== value) change(options[index].value); },
  }, UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 8, paddingHorizontal: 12, paddingVertical: 9, ...ui.row() }, [
    UI.Column({ weight: 1, spacing: 2 }, [ui.hint(label), UI.Text({ text: option ? option.label : value, fontSize: 13, fontWeight: "500" })]),
    UI.Icon({ name: "ExpandMore", size: 17, tint: "onSurfaceVariant" }),
  ]));
}

/** Builds choices whose values and labels are identical. */
export function options(values: string[]): { value: string; label: string }[] { return values.map(value => ({ value, label: value })); }

/** Keeps tool defaults and literal or upstream inputs in one typed parameter row. */
function parameterField(ctx: ComposeDslContext, key: string, label: string, value: Value, workflow: Workflow, self: string,
    change: (value: Value) => void, schema?: ToolParameterSchema): ComposeNode {
  const { UI } = ctx, ui = satin(ctx), referenced = "nodeId" in value;
  const sources = workflow.nodes.filter(node => node.id !== self);
  const type = schema?.type.trim().toLowerCase();
  /** Changes input mode only after an upstream value can be selected. */
  function switchMode(): void {
    if (referenced) { change({ value: schema?.default ?? "" }); return; }
    if (!sources.length) { void ctx.showToast(text("createUpstreamNodeFirst")); return; }
    change({ nodeId: sources[0].id });
  }
  const control = referenced ? choose(ctx, key + ":source", text("source"), value.nodeId,
    sources.map(node => ({ value: node.id, label: node.name + " · " + node.id.slice(-6) })), nodeId => change({ nodeId }))
    : type === "bool" || type === "boolean"
      ? ui.toggle(key, "ToggleOn", value.value === "true" ? text("on") : text("off"), value.value === "true", checked => change({ value: String(checked) }))
      : ui.field(key, text("staticValue"), value.value, raw => change({ value: raw }),
          !schema || type === "array" || type === "object" || type === "json");
  return UI.Column({ key: key + ":group", fillMaxWidth: true, spacing: 6, ...ui.panel, padding: 10 }, [
    UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 6 }, [
      UI.Text({ text: label, fontSize: 12.5, fontWeight: "600", weight: 1 }),
      UI.Row({ key: key + ":reference", verticalAlignment: "center", padding: 6, spacing: 4, ...ui.row(referenced), onClick: switchMode }, [
        UI.Icon({ name: "Link", size: 14, tint: referenced ? "primary" : "onSurfaceVariant" }),
        ui.hint(text("nodeReference"), referenced ? "primary" : "onSurfaceVariant"),
      ]),
    ]),
    ...(schema?.description ? [ui.hint(schema.description)] : []), control,
  ]);
}

/** Edits integral values with visible validation instead of silently coercing text. */
function integer(ctx: ComposeDslContext, key: string, label: string, value: number, change: (value: number) => void): ComposeNode {
  return satin(ctx).field(key, label, String(value), raw => {
    if (!/^-?\d+$/.test(raw) || !Number.isSafeInteger(Number(raw))) { void ctx.showToast(text("enterCompleteInteger")); return; }
    change(Number(raw));
  });
}

/** Builds schedule-specific inputs using the original configuration names. */
function scheduleForm(ctx: ComposeDslContext, node: Trigger, change: (node: WorkflowNode) => void): ComposeNode[] {
  const c = node.triggerConfig, ui = satin(ctx);
  /** Replaces one configured schedule field. */
  const set = (key: string, value: string): void => change({ ...node, triggerConfig: { ...c, [key]: value } });
  return [
    choose(ctx, `${node.id}:schedule`, text("scheduleType"), c.schedule_type, [{ value: "interval", label: text("interval") }, { value: "specific_time", label: text("specificTime") }, { value: "cron", label: text("cronExpression") }], value => {
      const config = { enabled: "true", repeat: "true", schedule_type: value };
      if (value === "interval") change({ ...node, triggerConfig: { ...config, interval_ms: "900000" } });
      if (value === "specific_time") change({ ...node, triggerConfig: { ...config, repeat: "false", specific_time: "" } });
      if (value === "cron") change({ ...node, triggerConfig: { ...config, cron_expression: "0 9 * * *" } });
    }),
    ...(c.schedule_type === "interval" ? [ui.field(`${node.id}:interval`, text("intervalMsMinimum60000"), c.interval_ms, value => set("interval_ms", value))] : []),
    ...(c.schedule_type === "specific_time" ? [ui.field(`${node.id}:time`, text("localTimeYyyyMmDdHhMmSs"), c.specific_time, value => set("specific_time", value))] : []),
    ...(c.schedule_type === "cron" ? [ui.field(`${node.id}:cron`, text("cronMinuteHourDayMonthWeekday"), c.cron_expression, value => set("cron_expression", value)),
      choose(ctx, `${node.id}:presets`, text("commonSchedules"), c.cron_expression, [{ value: "0 9 * * *", label: text("everyDay0900") }, { value: "0 9 * * 1-5", label: text("weekdays0900") }, { value: "*/15 * * * *", label: text("every15Minutes") }], value => set("cron_expression", value))] : []),
    ...(c.schedule_type === "specific_time" ? [] : [ui.toggle(node.id + ":repeat", "Repeat", text("repeat"), c.repeat === "true", value => set("repeat", String(value)))]),
    ui.toggle(node.id + ":enabled", "Schedule", text("enableSchedule"), c.enabled === "true", value => set("enabled", String(value))),
    ui.hint(text("checkedAgainstHostLocalTimeOneMinutePrecisionBackgroundExecutionDependsHostLifecycle")),
  ];
}

/** Renders all node-specific settings with typed parameter references. */
export function nodeForm(ctx: ComposeDslContext, workflow: Workflow, node: WorkflowNode, tools: ToolDefinition[], change: (node: WorkflowNode) => void, chooseTool: () => void): ComposeNode[] {
  const UI = ctx.UI, ui = satin(ctx);
  const content: ComposeNode[] = [
    ui.field(`${node.id}:name`, text("nodeName"), node.name, name => change({ ...node, name })),
    ui.field(`${node.id}:description`, text("description"), node.description, description => change({ ...node, description })),
    ui.heading(kinds[node.type].icon, text("configure")),
  ];
  if (node.type === "trigger") {
    content.push(choose(ctx, `${node.id}:trigger`, text("triggerType"), node.triggerType, [{ value: "manual", label: text("manual") }, { value: "schedule", label: text("schedule") }, { value: "app_open", label: text("appColdStart") }, { value: "event", label: text("hostEvent") }], value => {
      const next = copy(node);
      next.triggerType = value as Trigger["triggerType"];
      next.triggerConfig = value === "schedule" ? { schedule_type: "interval", interval_ms: "900000", enabled: "true", repeat: "true" } : value === "event" ? { topic: "app.lifecycle.resumed" } : {};
      change(next);
    }));
    if (node.triggerType === "schedule") content.push(...scheduleForm(ctx, node, change));
    if (node.triggerType === "app_open") content.push(ui.hint(text("runsWorkflowOnceAppStarts")));
    if (node.triggerType === "event") content.push(choose(ctx, `${node.id}:topic`, text("event"), node.triggerConfig.topic,
      options(["app.lifecycle.resumed", "system.network.changed", "system.power.connected", "system.power.disconnected", "system.screen.on", "system.screen.off", "system.battery.low", "system.battery.okay"]), topic => change({ ...node, triggerConfig: { topic } })));
  }
  if (node.type === "execute") {
    const tool = tools.find(item => item.name === node.actionType);
    content.push(ui.tile(node.id + ":tools", "Build", node.actionType || text("chooseTool"), tool ? tool.description : "", chooseTool, false,
      [UI.Icon({ name: "ChevronRight", size: 18, tint: "onSurfaceVariant" })]));
    if (tool) {
      for (const schema of tool.parameters) {
        content.push(parameterField(ctx, node.id + ":param:" + schema.name, schema.name + (schema.required ? text("required") : text("optional")),
          node.actionConfig[schema.name] ?? { value: schema.default ?? "" }, workflow, node.id,
          next => change({ ...node, actionConfig: { ...node.actionConfig, [schema.name]: next } }), schema));
      }
      if (!tool.parameters.length) content.push(ui.hint(text("thisToolTakesNoParameters")));
    }
    content.push(ui.toggle(node.id + ":script", "Code", text("javascriptExecutionMode"), node.jsCode !== null,
      value => change({ ...node, jsCode: value ? "return inputs;" : null })));
    if (node.jsCode !== null) content.push(ui.field(node.id + ":js", text("scriptReturnResultAwaitSupported"), node.jsCode,
      jsCode => change({ ...node, jsCode }), true), ui.hint(text("inputsTriggerToolsToolcallAvailableScriptRunsInsidePluginEnvironment")));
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
  if (node.type === "logic") content.push(choose(ctx, `${node.id}:logic`, text("logicOperation"), node.operator, [{ value: "AND", label: text("and") }, { value: "OR", label: text("or") }], operator => change(parseNode({ ...node, operator }))), UI.Text({ text: text("combinesBooleanResultsSucceededIncomingConnections"), fontSize: 11.5 }));
  if (node.type === "extract") {
    content.push(choose(ctx, `${node.id}:mode`, text("operationMode"), node.mode, [
      { value: "REGEX", label: text("regexExtract") }, { value: "JSON", label: text("jsonExtract") }, { value: "SUB", label: text("substring") },
      { value: "CONCAT", label: text("concatenate") }, { value: "RANDOM_INT", label: text("randomInteger") }, { value: "RANDOM_STRING", label: text("randomString") },
    ], mode => change(parseNode({ ...node, mode }))));
    if (node.mode !== "RANDOM_INT" && node.mode !== "RANDOM_STRING") content.push(parameterField(ctx, `${node.id}:source`, text("sourceData"), node.source, workflow, node.id, source => change({ ...node, source })));
    if (node.mode === "REGEX" || node.mode === "JSON") content.push(ui.field(`${node.id}:expression`, node.mode === "JSON" ? text("jsonPathEGData0Name") : text("regularExpression"), node.expression, expression => change({ ...node, expression })));
    if (node.mode === "REGEX") content.push(integer(ctx, `${node.id}:group`, text("captureGroup0WholeMatch"), node.group, group => change({ ...node, group })));
    if (node.mode === "SUB") content.push(integer(ctx, `${node.id}:start`, text("start"), node.startIndex, startIndex => change({ ...node, startIndex })), integer(ctx, `${node.id}:length`, text("length1MeansEnd"), node.length, length => change({ ...node, length })));
    if (node.mode === "CONCAT") {
      node.others.forEach((value, index) => content.push(parameterField(ctx, `${node.id}:other:${index}`, format("valueN", index + 1), value, workflow, node.id, next => change({ ...node, others: node.others.map((item, i) => i === index ? next : item) }))));
      content.push(UI.TextButton({ compact: true, text: text("addValue"), onClick: () => change({ ...node, others: [...node.others, { value: "" }] }) }), UI.TextButton({ compact: true, text: text("removeLast"), enabled: node.others.length > 0, onClick: () => change({ ...node, others: node.others.slice(0, -1) }) }));
    }
    if (node.mode === "RANDOM_INT" || node.mode === "RANDOM_STRING") {
      content.push(ui.toggle(node.id + ":fixed-mode", "Pin", text("useFixedValue"), node.useFixed, useFixed => change({ ...node, useFixed })));
      if (node.useFixed) content.push(ui.field(`${node.id}:fixed`, text("fixedValue"), node.fixedValue, fixedValue => change({ ...node, fixedValue })));
      else if (node.mode === "RANDOM_INT") content.push(integer(ctx, `${node.id}:min`, text("minimum"), node.randomMin, randomMin => change({ ...node, randomMin })), integer(ctx, `${node.id}:max`, text("maximumInclusive"), node.randomMax, randomMax => change({ ...node, randomMax })));
      else content.push(integer(ctx, `${node.id}:randomLength`, text("length"), node.randomStringLength, randomStringLength => change({ ...node, randomStringLength })), ui.field(`${node.id}:charset`, text("characterSet"), node.randomStringCharset, randomStringCharset => change({ ...node, randomStringCharset })));
    }
  }
  return content;
}