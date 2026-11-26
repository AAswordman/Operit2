import type { ComposeDslContext, ComposeNode } from "../../../../../types/compose-dsl";
import { call } from "../rpc.js";
import type { AutoReplyParams, ConfigureParams, GroupReplyMode, InboundEvent, ReplyRole, Status } from "../model.js";
import { errorText } from "../model.js";

type Section = "status" | "connection" | "reply" | "diagnostics";

const labels = {
  groupReplyMentioned: ["仅被 @ 时回复", "Reply only when mentioned"],
  groupReplyAll: ["回复所有收到的群消息", "Reply to all group messages"],
  groupReplyAi: ["AI 判断是否接话", "Let the AI decide when to reply"],

  appIdRequired: ["请先填写 QQ 机器人的 AppID。", "Enter the AppID of your QQ bot first."],
  appSecretRequired: ["请填写这个机器人的 AppSecret。", "Enter the AppSecret for this bot."],
  replyScopeRequired: ["请至少选择一种回复范围：私聊或群消息。", "Select at least one reply scope: direct messages or group messages."],
  replyTimeoutInvalid: ["回复等待时间请填写 1～600 秒。", "Enter a reply wait time between 1 and 600 seconds."],
  waifuProfileRequired: ["请填写回复效果配置，默认使用 default。", "Enter a reply effect profile; defaults to \"default\"."],

  verifyingConnection: ["正在验证连接…", "Verifying connection…"],
  connectionSaved: ["接入信息已保存，连接验证通过。", "Connection details saved; verification passed."],
  savingReplySettings: ["正在保存回复设置…", "Saving reply settings…"],
  replySettingsSaved: ["回复设置已保存。", "Reply settings saved."],
  startingBot: ["正在启动机器人…", "Starting the bot…"],
  botStarted: ["机器人已启动，可以在 QQ 中发消息试试。下次打开应用时会自动恢复运行。", "The bot is running. Try sending a message in QQ. It will resume automatically the next time the app opens."],

  readingStatus: ["正在读取状态…", "Reading status…"],
  notConnected: ["尚未接入 QQ", "QQ not connected yet"],
  botStopped: ["机器人已停止", "Bot stopped"],
  connectingQQ: ["正在连接 QQ…", "Connecting to QQ…"],
  botRunning: ["机器人运行中", "Bot running"],
  connectedIdle: ["QQ 已连接，自动回复未运行", "QQ connected; auto-reply is not running"],
  connectionFailed: ["QQ 连接失败", "QQ connection failed"],

  followCurrentRole: ["跟随当前角色", "Follow current character"],
  modelChat: ["模型对话", "Model chat"],
  savedRoleUnlisted: ["已保存的角色（不在当前列表中）", "Saved character (not in the current list)"],

  credentialsHint: ["从 QQ 开放平台的机器人管理页面获取 AppID 和 AppSecret。", "Get the AppID and AppSecret from the bot management page on the QQ Open Platform."],
  appIdLabel: ["AppID", "AppID"],
  appSecretSavedLabel: ["AppSecret（已保存，留空保留）", "AppSecret (saved; leave blank to keep)"],
  appSecretLabel: ["AppSecret", "AppSecret"],
  sandboxToggle: ["使用沙箱环境（测试机器人）", "Use sandbox environment (test bot)"],
  saveAndVerify: ["保存并验证", "Save and verify"],
  readingConnection: ["正在读取接入信息…", "Reading connection details…"],
  connectionSummary: ["AppID：{0} · {1} · 密钥已保存", "AppID: {0} · {1} · secret saved"],
  sandboxEnv: ["沙箱环境", "Sandbox"],
  productionEnv: ["正式环境", "Production"],
  connectionUnsaved: ["接入信息有未保存的修改，启动时会一起保存并验证。", "Connection details have unsaved changes; they will be saved and verified when you start."],
  editConnection: ["修改接入信息", "Edit connection details"],

  replyRoleLabel: ["回复角色", "Reply role"],
  replyRoleHint: ["每个私聊和群聊都有独立会话。更换角色用于新会话，已有会话会保留原来的角色。", "Each direct and group chat has its own conversation. Changing the role applies to new conversations; existing ones keep their original role."],
  reloadRoles: ["重新读取角色", "Reload roles"],
  replyC2c: ["回复私聊消息", "Reply to direct messages"],
  replyGroup: ["回复群消息", "Reply to group messages"],
  listenGroupMessages: ["记录群友普通消息", "Record ordinary group messages"],
  listenGroupMessagesHint: ["保存实际收到的群消息。AI 可读取最近 80 条，已绑定的聊天也会显示新消息。能否收到未 @ 消息取决于 QQ 开放平台授予的事件权限。", "Stores the group messages actually received. The AI can read the latest 80, and bound chats also show new messages. Whether you receive messages without an @ mention depends on the event permissions granted by the QQ Open Platform."],
  isolateMembers: ["按成员隔离群上下文", "Isolate group context per member"],
  groupContextShared: ["同群共享一个会话。触发自动回复的新消息会打断正在生成的回复。不同群和私聊互相独立。", "All members of a group share one conversation. A new message that triggers auto-reply interrupts the reply being generated. Different groups and direct chats are independent."],
  groupContextMember: ["每位成员使用独立 AI 会话。触发自动回复的新消息只会打断同一成员的回复，读取前文也只返回该成员的消息。", "Each member uses a separate AI conversation. A new message that triggers auto-reply only interrupts that member's reply, and reading history returns only that member's messages."],
  groupReplyModeLabel: ["群消息回复条件", "Group reply condition"],
  groupReplyModeHintAi: ["被 @ 时直接回复。普通群消息会先由模型结合近期文本判断。评估通过后才生成回复。", "Replies directly when mentioned. Ordinary group messages are first judged by the model using recent text; a reply is generated only if it passes."],
  collapseAdvanced: ["收起高级设置", "Hide advanced settings"],
  advancedSettings: ["高级设置", "Advanced settings"],
  replyDeadlineLabel: ["回复等待时间（秒，1～600）", "Reply wait time (seconds, 1–600)"],
  replyInstructionLabel: ["回复要求", "Reply instructions"],
  chatGroupLabel: ["聊天记录分组", "Chat history group"],
  waifuProfileLabel: ["回复效果配置", "Reply effect profile"],
  waifuProfileHint: ["默认使用 default。分句、表情等效果在 Waifu 插件中配置。", "Defaults to \"default\". Sentence splitting, emoji, and other effects are configured in the Waifu plugin."],
  saveReplySettings: ["保存回复设置", "Save reply settings"],
  replyUnsavedActive: ["修改尚未保存。保存后会用于后续回复。", "Changes are not saved yet. They will apply to future replies after saving."],
  replyUnsavedIdle: ["修改尚未保存。启动机器人时也会一起保存。", "Changes are not saved yet. They will also be saved when you start the bot."],
  stoppingBot: ["正在停止机器人…", "Stopping the bot…"],
  botStoppedPersistent: ["机器人已停止，下次打开应用时也会保持停止。", "The bot is stopped and will stay stopped the next time the app opens."],
  stopBot: ["停止机器人", "Stop bot"],
  saveAndStartBot: ["保存并启动机器人", "Save and start bot"],
  startBot: ["启动机器人", "Start bot"],

  repliedCount: ["已回复 {0} 条消息", "Replied to {0} messages"],
  statusHint: ["先完成接入和回复设置，再启动机器人。", "Finish the connection and reply settings, then start the bot."],
  connectionError: ["连接错误：{0}", "Connection error: {0}"],
  replyError: ["回复错误：{0}", "Reply error: {0}"],
  reloadConfig: ["重新读取配置", "Reload configuration"],
  refreshStatus: ["刷新状态", "Refresh status"],
  refreshingStatus: ["正在刷新状态…", "Refreshing status…"],

  connectionCardTitle: ["1. 接入 QQ", "1. Connect QQ"],
  replyCardTitle: ["2. 设置回复", "2. Set up replies"],
  pageTitle: ["QQ 机器人", "QQ Bot"],
  pageSubtitle: ["接入 QQ，选择一个角色，就能自动回复消息。", "Connect QQ and choose a character to reply automatically."],
  collapseDiagnostics: ["收起诊断信息", "Hide diagnostics"],
  diagnostics: ["诊断信息", "Diagnostics"],

  eventsSummary: ["收到事件：{0} · 待处理：{1}/{2}", "Events received: {0} · pending: {1}/{2}"],
  viewPending: ["查看待处理消息", "View pending messages"],
  readingMessages: ["正在读取消息…", "Reading messages…"],
  noPendingEvents: ["暂无待处理消息。自动回复已处理的消息可在聊天记录中查看。", "No pending messages. Messages already handled by auto-reply can be viewed in the chat history."],
  sceneC2c: ["私聊", "Direct"],
  sceneGroup: ["群消息", "Group"],
  nonTextMessage: ["[非文本消息]", "[non-text message]"],
  deliveryFailed: ["回复未完成 · 已发送 {0} 段\n{1}\n重试可能重复发送，请先核对 QQ 中的回复。", "Reply incomplete · {0} segment(s) sent\n{1}\nRetrying may send duplicates; check the reply in QQ first."],
  confirmRetry: ["确认后重试", "Retry after confirming"],
  recoveringReply: ["正在恢复回复…", "Recovering the reply…"],
  addedToQueue: ["已加入回复队列。", "Added to the reply queue."],
  skipReply: ["跳过这条回复", "Skip this reply"],
  skipping: ["正在跳过…", "Skipping…"],
  replySkipped: ["已跳过这条回复。", "This reply was skipped."],
  clearEvents: ["清空待处理事件", "Clear pending events"],
  clearingEvents: ["正在清空事件…", "Clearing events…"],
  clearedEvents: ["已清空 {0} 条待处理事件。", "Cleared {0} pending events."],
  readingConfig: ["正在读取配置…", "Reading configuration…"],
  statusReadFailed: ["状态读取失败：{0}", "Failed to read status: {0}"],
  roleListFailed: ["角色列表读取失败：{0}", "Failed to load the role list: {0}"],
  configReadFailed: ["配置读取失败：{0}", "Failed to read configuration: {0}"],
} as const;

type Label = keyof typeof labels;

/** Selects user-facing text using the host locale, defaulting to Chinese. */
function text(label: Label): string {
  return labels[label][getLang().startsWith("zh") ? 0 : 1];
}

/** Fills positional {0}, {1}… placeholders without treating values as replacement patterns. */
function format(label: Label, ...values: (string | number)[]): string {
  return values.reduce<string>((message, value, index) => message.replace(`{${index}}`, () => String(value)), text(label));
}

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
