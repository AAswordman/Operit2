import { text, format } from "../lang.js";
export { text, format, type Label } from "../lang.js";

import type { ComposeDslContext, ComposeNode } from "../../../../../types/v200/compose-dsl";
import { call } from "../rpc.js";
import type { AutoReplyParams, ConfigureParams, GroupReplyMode, InboundEvent, ReplyRole, Status } from "../model.js";
import { errorText } from "../model.js";

type Section = "status" | "connection" | "reply" | "diagnostics";

/** Fills positional {0}, {1}… placeholders without treating values as replacement patterns. */

function groupReplyOptions(): { mode: GroupReplyMode; label: string }[] {
  return [
    { mode: "mentioned", label: text("groupReplyMentioned") },
    { mode: "all", label: text("groupReplyAll") },
    { mode: "ai", label: text("groupReplyAi") },
  ];
}

/** Guides setup around connecting QQ, choosing a role and starting the bot. */
export default function settings(ctx: ComposeDslContext): ComposeNode {
  const [width, setWidth] = ctx.useState("layoutWidth", 0);
  const measure = ctx.Modifier.onSizeChanged(size => {
    if (size.width !== width) setWidth(size.width);
  });
  const initialized = ctx.useRef("initialized", false);
  const working = ctx.useRef("working", false);
  const [busy, setBusy] = ctx.useState("busy", "");
  const [status, setStatus] = ctx.useState<Status | null>("status", null);
  const [errors, setErrors] = ctx.useState<Record<string, string>>("errors", {});
  const [messages, setMessages] = ctx.useState<Record<string, string>>("messages", {});
  const [roles, setRoles] = ctx.useState<ReplyRole[]>("roles", []);
  const [roleError, setRoleError] = ctx.useState("roleError", "");
  const [events, setEvents] = ctx.useState<InboundEvent[] | null>("events", null);
  const [editConnection, setEditConnection] = ctx.useState("editConnection", false);
  const [advanced, setAdvanced] = ctx.useState("advanced", false);
  const [diagnostics, setDiagnostics] = ctx.useState("diagnostics", false);
  const [appId, setAppId] = ctx.useState("appId", "");
  const [secret, setSecret] = ctx.useState("secret", "");
  const [sandbox, setSandbox] = ctx.useState("sandbox", false);
  const [c2c, setC2c] = ctx.useState("c2c", true);
  const [group, setGroup] = ctx.useState("group", true);
  const [groupContext, setGroupContext] = ctx.useState<"shared" | "member">("groupContext", "shared");
  const [groupReplyMode, setGroupReplyMode] = ctx.useState<GroupReplyMode>("groupReplyMode", "mentioned");
  const [listenGroupMessages, setListenGroupMessages] = ctx.useState("listenGroupMessages", true);
  const [selection, setSelection] = ctx.useState("selection", "");
  const [instruction, setInstruction] = ctx.useState("instruction", "");
  const [chatGroup, setChatGroup] = ctx.useState("chatGroup", "QQ Bot");
  const [waifuProfile, setWaifuProfile] = ctx.useState("waifuProfile", "default");
  const [deadline, setDeadline] = ctx.useState("deadline", "120");
  const colors = ctx.MaterialTheme.colorScheme;

  /** Populates drafts only on first load; subsequent status reads never replace edits. */
  function initialize(value: Status): void {
    setStatus(value); setAppId(value.appId); setSandbox(value.useSandbox);
    setC2c(value.autoReply.config.c2cEnabled); setGroup(value.autoReply.config.groupEnabled);
    setGroupContext(value.autoReply.config.groupContext); setGroupReplyMode(value.autoReply.config.groupReplyMode);
    setListenGroupMessages(value.autoReply.config.listenGroupMessages);
    setSelection(value.autoReply.config.characterSelection); setInstruction(value.autoReply.config.assistantInstruction);
    setChatGroup(value.autoReply.config.chatGroup); setDeadline(String(value.autoReply.config.aiTimeoutMs / 1000));
    setWaifuProfile(value.waifuProfile);
  }

  /** Reads runtime state independently from all editable fields. */
  async function refresh(): Promise<void> {
    const result = await call({ action: "status" });
    if ("status" in result) setStatus(result.status);
  }

  /** Keeps outcomes beside their controls and rejects duplicate actions before a re-render. */
  async function operate(section: Section, label: string, operation: () => Promise<string>): Promise<void> {
    if (working.current) return;
    working.current = true; setBusy(label);
    setErrors({ ...errors, [section]: "" });
    setMessages({ ...messages, [section]: "" });
    let failureMessage = "";
    try {
      const message = await operation();
      setMessages({ ...messages, [section]: message });
    } catch (failure) {
      console.error("[qqbot.ui]", failure);
      failureMessage = errorText(failure);
      setErrors({ ...errors, [section]: failureMessage });
    } finally {
      try { await refresh(); }
      catch (failure) { setErrors({ ...errors, [section]: failureMessage || format("statusReadFailed", errorText(failure)) }); }
      working.current = false; setBusy("");
    }
  }

  /** Requires usable current credentials without ever returning the saved secret to the UI. */
  function credentials(): ConfigureParams {
    if (appId.trim() === "") throw new Error(text("appIdRequired"));
    if (secret.trim() === "" && (!status?.configured || appId.trim() !== status.appId)) throw new Error(text("appSecretRequired"));
    return { app_id: appId.trim(), use_sandbox: sandbox, ...(secret.trim() === "" ? {} : { app_secret: secret.trim() }) };
  }

  /** Converts user-facing seconds once and validates all reply settings before saving. */
  function replies(): AutoReplyParams {
    if (!c2c && !group) throw new Error(text("replyScopeRequired"));
    const seconds = Number(deadline);
    if (deadline.trim() === "" || !Number.isFinite(seconds) || !/^\d+(?:\.\d{1,3})?$/.test(deadline.trim()) || seconds < 1 || seconds > 600) throw new Error(text("replyTimeoutInvalid"));
    if (waifuProfile.trim() === "") throw new Error(text("waifuProfileRequired"));
    return { c2c_enabled: c2c, group_enabled: group, group_context: groupContext, group_reply_mode: groupReplyMode, listen_group_messages: listenGroupMessages, character_selection: selection, assistant_instruction: instruction,
      chat_group: chatGroup.trim(), waifu_profile: waifuProfile.trim(), ai_timeout_ms: Math.round(seconds * 1000) };
  }

  /** Saves and verifies the values currently visible in the connection form. */
  async function connect(): Promise<void> {
    await operate("connection", text("verifyingConnection"), async () => {
      await call({ action: "configure", params: { ...credentials(), test_connection: true } });
      setSecret(""); setEditConnection(false);
      return text("connectionSaved");
    });
  }

  /** Saves reply edits without enabling a stopped bot. */
  async function saveReplies(): Promise<void> {
    await operate("reply", text("savingReplySettings"), async () => {
      await call({ action: "auto_configure", params: { ...replies(), start_now: status?.autoReply.running === true } });
      return text("replySettingsSaved");
    });
  }

  /** Starts with the current drafts; the backend owns persistence and authenticated startup. */
  async function start(): Promise<void> {
    await operate("reply", text("startingBot"), async () => {
      const connection = credentials(), reply = replies();
      await call({ action: "auto_configure", params: { ...reply, enabled: true, start_now: false } });
      await call({ action: "configure", params: { ...connection, listener_enabled: true, test_connection: true } });
      setSecret(""); setEditConnection(false);
      return text("botStarted");
    });
  }

  /** Loads human-readable role choices through the declared character dependency. */
  async function loadRoles(): Promise<void> {
    setRoleError("");
    try {
      const result = await call({ action: "reply_roles" });
      if ("roles" in result) setRoles(result.roles);
    } catch (failure) { setRoleError(format("roleListFailed", errorText(failure))); }
  }

  function description(text: string): ComposeNode {
    return ctx.UI.Text({ text, style: "bodySmall", color: colors.onSurfaceVariant });
  }

  function field(key: string, label: string, value: string, update: (value: string) => void, options: { sensitive?: boolean; multiline?: boolean } = {}): ComposeNode {
    return ctx.UI.OutlinedTextField({ key, label, value, onValueChange: update, enabled: busy === "" && status !== null,
      singleLine: !options.multiline, minLines: options.multiline ? 3 : 1, maxLines: options.multiline ? 6 : 1,
      isPassword: options.sensitive === true, fillMaxWidth: true });
  }

  function toggle(key: string, label: string, checked: boolean, update: (value: boolean) => void): ComposeNode {
    return ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 12 }, [
      ctx.UI.Text({ text: label, weight: 1 }), ctx.UI.Switch({ key, checked, onCheckedChange: update, enabled: busy === "" && status !== null }),
    ]);
  }

  function button(key: string, label: string, onClick: () => void | Promise<void>, primary = false): ComposeNode {
    return ctx.UI[primary ? "Button" : "TextButton"]({ key, text: label, onClick, enabled: busy === "" && status !== null, ...(primary ? { fillMaxWidth: true } : {}) });
  }

  function feedback(section: Section): ComposeNode[] {
    return [
      ...(errors[section] ? [ctx.UI.Text({ text: errors[section], color: colors.error, style: "bodyMedium" })] : []),
      ...(messages[section] ? [description(messages[section])] : []),
    ];
  }

  function card(key: string, title: string, children: ComposeNode[], highlight = false): ComposeNode {
    return ctx.UI.Card({ key, fillMaxWidth: true, containerColor: highlight ? colors.secondaryContainer : colors.surfaceContainerLow, shape: { cornerRadius: 16 } },
      ctx.UI.Column({ fillMaxWidth: true, padding: 16, spacing: 12 }, [ctx.UI.Text({ text: title, style: "titleMedium" }), ...children]));
  }

  const connectionChanged = status !== null && (appId.trim() !== status.appId || secret !== "" || sandbox !== status.useSandbox);
  const saved = status?.autoReply.config;
  const replyChanged = saved !== undefined && (c2c !== saved.c2cEnabled || group !== saved.groupEnabled || groupContext !== saved.groupContext || groupReplyMode !== saved.groupReplyMode || listenGroupMessages !== saved.listenGroupMessages || selection !== saved.characterSelection || instruction !== saved.assistantInstruction
    || chatGroup.trim() !== saved.chatGroup || waifuProfile.trim() !== status?.waifuProfile || Number(deadline) * 1000 !== saved.aiTimeoutMs);
  const active = status !== null && (status.service.status === "ready" || status.service.status === "connecting" || status.autoReply.running);
  const state = status === null ? text("readingStatus") : !status.configured ? text("notConnected") : {
    stopped: text("botStopped"), connecting: text("connectingQQ"), ready: status.autoReply.running ? text("botRunning") : text("connectedIdle"), error: text("connectionFailed"),
  }[status.service.status];
  const choices: ReplyRole[] = [{ selection: "", name: text("followCurrentRole") }, { selection: "model:chat", name: text("modelChat") }, ...roles];
  if (!choices.some(role => role.selection === selection)) choices.push({ selection, name: text("savedRoleUnlisted") });
  const connectionFields: ComposeNode[] = status !== null && (editConnection || !status.configured) ? [
    description(text("credentialsHint")),
    field("appId", text("appIdLabel"), appId, setAppId),
    field("secret", status.configured && appId.trim() === status.appId ? text("appSecretSavedLabel") : text("appSecretLabel"), secret, setSecret, { sensitive: true }),
    toggle("sandbox", text("sandboxToggle"), sandbox, setSandbox),
    button("connect", text("saveAndVerify"), connect, true),
  ] : [
    description(status === null ? text("readingConnection") : format("connectionSummary", status.appId, status.useSandbox ? text("sandboxEnv") : text("productionEnv"))),
    ...(connectionChanged ? [description(text("connectionUnsaved"))] : []),
    button("editConnection", text("editConnection"), () => setEditConnection(true)),
  ];

  const replyFields: ComposeNode[] = [
    ctx.UI.DropdownMenu({ key: "role", label: text("replyRoleLabel"), text: choices.find(role => role.selection === selection)!.name,
      enabled: busy === "" && status !== null, fillMaxWidth: true, onClick: index => setSelection(choices[index].selection) },
      choices.map(role => ctx.UI.Text({ text: role.name, paddingVertical: 8 }))),
    description(text("replyRoleHint")),
    ...(roleError ? [ctx.UI.Text({ text: roleError, color: colors.error }), button("reloadRoles", text("reloadRoles"), loadRoles)] : []),
    toggle("c2c", text("replyC2c"), c2c, setC2c),
    toggle("group", text("replyGroup"), group, setGroup),
    toggle("listenGroupMessages", text("listenGroupMessages"), listenGroupMessages, setListenGroupMessages),
    description(text("listenGroupMessagesHint")),
    toggle("isolateMembers", text("isolateMembers"), groupContext === "member", enabled => setGroupContext(enabled ? "member" : "shared")),
    description(groupContext === "shared" ? text("groupContextShared") : text("groupContextMember")),
    ctx.UI.DropdownMenu({ key: "groupReplyMode", label: text("groupReplyModeLabel"),
      text: groupReplyOptions().find(option => option.mode === groupReplyMode)?.label ?? groupReplyOptions()[0].label,
      enabled: busy === "" && status !== null, fillMaxWidth: true,
      onClick: index => { const option = groupReplyOptions()[index]; if (option) setGroupReplyMode(option.mode); } },
      groupReplyOptions().map(option => ctx.UI.Text({ text: option.label, paddingVertical: 8 }))),
    ...(groupReplyMode === "ai" ? [description(text("groupReplyModeHintAi"))] : []),
    button("advanced", advanced ? text("collapseAdvanced") : text("advancedSettings"), () => setAdvanced(!advanced)),
  ];
  if (advanced) replyFields.push(
    field("deadline", text("replyDeadlineLabel"), deadline, setDeadline),
    field("instruction", text("replyInstructionLabel"), instruction, setInstruction, { multiline: true }),
    field("chatGroup", text("chatGroupLabel"), chatGroup, setChatGroup),
    field("waifuProfile", text("waifuProfileLabel"), waifuProfile, setWaifuProfile),
    description(text("waifuProfileHint")),
  );
  if (replyChanged) replyFields.push(button("saveReplies", text("saveReplySettings"), saveReplies), description(active ? text("replyUnsavedActive") : text("replyUnsavedIdle")));
  const stop = () => operate("reply", text("stoppingBot"), async () => {
    await call({ action: "stop" });
    return text("botStoppedPersistent");
  });
  if (status?.autoReply.running || status?.service.status === "connecting") replyFields.push(button("stop", text("stopBot"), stop, true));
  else {
    replyFields.push(button("start", connectionChanged || replyChanged ? text("saveAndStartBot") : text("startBot"), start, true));
    if (active) replyFields.push(button("stop", text("stopBot"), stop));
  }
  replyFields.push(...feedback("reply"));

  const statusCard = card("statusCard", state, [
      description(status?.autoReply.running ? format("repliedCount", status.autoReply.repliedCount) : text("statusHint")),
      ...(busy ? [description(busy)] : []),
      ...(status?.service.lastError ? [ctx.UI.Text({ text: format("connectionError", status.service.lastError), color: colors.error })] : []),
      ...(status?.autoReply.lastError ? [ctx.UI.Text({ text: format("replyError", status.autoReply.lastError), color: colors.error })] : []),
      ctx.UI.TextButton({ key: "refresh", text: status === null ? text("reloadConfig") : text("refreshStatus"), enabled: busy === "", onClick: async () => {
        if (status === null) { initialized.current = false; await load(); }
        else await operate("status", text("refreshingStatus"), async () => { await refresh(); return ""; });
      } }),
      ...feedback("status"),
    ], status?.autoReply.running === true);
  const connectionCard = card("connectionCard", text("connectionCardTitle"), [...connectionFields, ...feedback("connection")]);
  const replyCard = card("replyCard", text("replyCardTitle"), replyFields);
  const children: ComposeNode[] = [
    ctx.UI.Text({ text: text("pageTitle"), style: "headlineMedium" }),
    description(text("pageSubtitle")),
    width >= 900
      ? ctx.UI.Row({ key: "qqbot-panes", fillMaxWidth: true, spacing: 20, verticalAlignment: "start" }, [
        ctx.UI.Column({ weight: 1, spacing: 16 }, [statusCard, connectionCard]),
        ctx.UI.Column({ weight: 1 }, [replyCard]),
      ])
      : ctx.UI.Column({ key: "qqbot-panes", fillMaxWidth: true, spacing: 16 }, [statusCard, connectionCard, replyCard]),
    button("diagnostics", diagnostics ? text("collapseDiagnostics") : text("diagnostics"), () => setDiagnostics(!diagnostics)),
  ];
  if (diagnostics) children.push(card("diagnosticsCard", text("diagnostics"), [
    description(format("eventsSummary", status?.service.receivedCount ?? 0, status?.queue.size ?? 0, status?.queue.capacity ?? 200)),
    button("recentEvents", text("viewPending"), () => operate("diagnostics", text("readingMessages"), async () => {
      const result = await call({ action: "receive", params: { limit: 10, consume: false } });
      if ("events" in result) setEvents(result.events);
      return "";
    })),
    ...(events === null ? [] : events.length === 0 ? [description(text("noPendingEvents"))] : events.map(event =>
      description(`${event.scene === "c2c" ? text("sceneC2c") : event.scene === "group" ? text("sceneGroup") : event.eventType} · ${event.timestamp || event.receivedAt}\n${event.content || text("nonTextMessage")}`))),
    ...(status?.autoReply.deliveries ?? []).filter(item => item.state === "failed").flatMap(item => [
      description(format("deliveryFailed", item.delivered, item.error)),
      button(`retry:${item.key}`, text("confirmRetry"), () => operate("diagnostics", text("recoveringReply"), async () => { await call({ action: "retry_delivery", key: item.key }); return text("addedToQueue"); })),
      button(`skip:${item.key}`, text("skipReply"), () => operate("diagnostics", text("skipping"), async () => { await call({ action: "retry_delivery", key: item.key, skip: true }); return text("replySkipped"); })),
    ]),
    ...feedback("diagnostics"),
    button("clearEvents", text("clearEvents"), () => operate("diagnostics", text("clearingEvents"), async () => {
      const result = await call({ action: "clear" }); setEvents([]);
      return "clearedCount" in result ? format("clearedEvents", result.clearedCount) : "";
    })),
  ]));

  /** Loads drafts once, leaving a failed initial load available for an explicit retry. */
  async function load(): Promise<void> {
    if (initialized.current || working.current) return;
    initialized.current = true; working.current = true; setBusy(text("readingConfig"));
    try {
      const result = await call({ action: "status" });
      if ("status" in result) initialize(result.status);
      setErrors({ ...errors, status: "" });
    } catch (failure) { initialized.current = false; setErrors({ ...errors, status: format("configReadFailed", errorText(failure)) }); }
    finally { working.current = false; setBusy(""); }
    await loadRoles();
  }

  return ctx.UI.LazyColumn({ fillMaxSize: true, modifier: measure, padding: 16, spacing: 16, onLoad: load }, children);
}
