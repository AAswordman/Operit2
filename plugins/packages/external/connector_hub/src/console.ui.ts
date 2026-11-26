import type { ComposeDslContext, ComposeNode, ComposePickedFile } from "../../../../types/compose-dsl";
import { CHANNELS, type Channel, type Conversation, type History, type Media } from "./api.js";
import { IPC, type ConsoleAttachment, type ConsoleDashboard, type ConsoleRequest, type Manage, type ManagementStatus } from "./service.js";
import { consoleLayout, platformName, platformSettings, platformShort } from "./console-layout.js";
import qr from "./vendor/qrcode.js";

type View = "overview" | "conversations" | Channel;
const tabs: readonly View[] = ["overview", "conversations", ...CHANNELS];

/** User-facing console text in [zh, en] order; the Chinese entry matches the original wording. */
const labels = {
  overview: ["总览", "Overview"],
  conversations: ["会话", "Conversations"],
  mediaImage: ["图片", "Image"],
  mediaAudio: ["语音", "Audio"],
  mediaFile: ["文件", "File"],
  mediaVideo: ["视频", "Video"],
  save: ["保存", "Save"],
  attachment: ["附件", "Attachment"],
  attachmentSaved: ["附件已保存", "Attachment saved"],
  connectionVerified: ["连接校验通过", "Connection verified"],
  sceneGroup: ["群聊", "Group"],
  sceneDirect: ["私聊", "Direct"],
  backToList: ["返回会话列表", "Back to conversations"],
  loadEarlier: ["加载更早消息", "Load earlier messages"],
  noRecent: ["暂无近期消息", "No recent messages"],
  bot: ["机器人", "Bot"],
  receivedMessage: ["收到的消息", "Received message"],
  deliveryRejected: ["平台拒绝", "Rejected by platform"],
  deliveryUnknown: ["发送结果未知", "Delivery uncertain"],
  deliveryAccepted: ["平台已接受", "Accepted by platform"],
  cancelQuote: ["取消引用", "Cancel quote"],
  replyWithQuote: ["引用回复", "Reply with quote"],
  restoreDraft: ["恢复为草稿", "Restore as draft"],
  quotedSelected: ["已选择引用消息", "Quoted message selected"],
  replyPlaceholder: ["回复内容", "Reply text"],
  messagePlaceholder: ["消息内容", "Message text"],
  selected: ["已选择", "Selected"],
  changeCover: ["更换封面", "Change cover"],
  addCover: ["添加封面（可选）", "Add cover (optional)"],
  removeAttachment: ["移除附件", "Remove attachment"],
  addAttachment: ["添加附件", "Add attachment"],
  sendAttachment: ["发送附件", "Send attachment"],
  send: ["发送", "Send"],
  sentRefreshFailed: ["已发送，消息记录刷新失败", "Sent, but failed to refresh the message history"],
  view: ["查看", "View"],
  manage: ["管理", "Manage"],
  connect: ["连接", "Connect"],
  sessionsCount: ["{0} 个会话", "{0} conversations"],
  bots: ["机器人", "Bots"],
  recentConversations: ["最近会话", "Recent conversations"],
  allConversations: ["全部会话", "All conversations"],
  noMessagesYet: ["还没有收到消息", "No messages yet"],
  conversationsFailed: ["会话读取失败", "Failed to load conversations"],
  loadingConversations: ["正在读取会话", "Loading conversations"],
  searchConversations: ["搜索会话", "Search conversations"],
  all: ["全部", "All"],
  noMatchingConversations: ["没有匹配的会话", "No matching conversations"],
  viewConversations: ["查看会话", "View conversations"],
  advancedSettings: ["高级设置", "Advanced settings"],
  openPackageManager: ["打开包管理", "Open package manager"],
  connection: ["连接", "Connection"],
  newQrCode: ["重新获取二维码", "Get a new QR code"],
  getLoginQrCode: ["获取登录二维码", "Get login QR code"],
  needVerifyCode: ["需要验证码", "Verification code required"],
  scannedWaiting: ["已扫码，等待微信确认", "Scanned; waiting for WeChat confirmation"],
  waitingForScan: ["等待扫码", "Waiting for scan"],
  cancelQr: ["取消扫码", "Cancel QR login"],
  wechatVerifyCode: ["微信验证码", "WeChat verification code"],
  submitCode: ["提交验证码", "Submit code"],
  scanAgain: ["重新扫码", "Scan again"],
  confirmLogout: ["确认退出登录", "Confirm sign out"],
  logout: ["退出登录", "Sign out"],
  verifyAndConnect: ["校验并连接", "Verify and connect"],
  cancel: ["取消", "Cancel"],
  changeCredentials: ["更换应用凭据", "Change credentials"],
  stopListening: ["停止监听", "Stop listening"],
  startListening: ["启动监听", "Start listening"],
  testConnection: ["测试连接", "Test connection"],
  autoReply: ["自动回复", "Auto-reply"],
  autoReplyDirect: ["AI 自动回复（私聊）", "AI auto-reply (direct messages)"],
  autoReplyPlain: ["AI 自动回复", "AI auto-reply"],
  groupReplyMentioned: ["群聊仅被 @ 时回复", "Reply in groups only when mentioned"],
  groupReplyAll: ["群聊回复所有消息", "Reply to all group messages"],
  groupReplyAi: ["群聊由 AI 判断是否接话", "Let the AI decide when to reply in groups"],
  groupReplyOff: ["群聊回复关闭", "Group replies off"],
  directRepliesOn: ["私聊回复开启", "Direct replies on"],
  directRepliesOff: ["私聊回复关闭", "Direct replies off"],
  runActivity: ["本次运行收到 {0} 条 · 已回复 {1} 条", "Received {0} · replied {1} this run"],
  waitingForListener: ["自动回复等待监听恢复", "Auto-reply is waiting for the listener to resume"],
  failedReplies: ["{0} 条回复未完成，可在高级设置的诊断信息中查看。", "{0} replies were not completed; check the diagnostics in advanced settings."],
  autoReplyGroup: ["AI 自动回复（群内 @ Bot）", "AI auto-reply (when @mentioned in groups)"],
  refresh: ["刷新", "Refresh"],
  overviewStatus: ["{0} 个在线 · {1} 个会话", "{0} online · {1} conversations"],
  loadingConnection: ["正在读取连接状态", "Loading connection status"],
  title: ["外部连接器", "External Connectors"],
  mediaLine: ["{0}：{1}", "{0}: {1}"],
} as const;

/** Selects user-facing text using the host locale, defaulting to Chinese. */
function pick(pair: readonly [string, string]): string { return pair[getLang().startsWith("zh") ? 0 : 1]; }

/** Fills positional {0}, {1}… placeholders without treating values as replacement patterns. */
function format(pair: readonly [string, string], ...values: (string | number)[]): string {
  return values.reduce<string>((message, value, index) => message.replace(`{${index}}`, () => String(value)), pick(pair));
}

const label = (view: View) => view === "overview" ? pick(labels.overview) : view === "conversations" ? pick(labels.conversations) : platformShort(view);
const mediaLabel = { image: labels.mediaImage, audio: labels.mediaAudio, file: labels.mediaFile, video: labels.mediaVideo } as const;
const call = <T>(request: ConsoleRequest) => ToolPkg.ipc.call<ConsoleRequest, T>(IPC, request, { targetRuntime: "main" });
function filePayload(channel: Channel, file: ComposePickedFile): Media {
  const mime = file.mimeType ?? "";
  const audio = channel === "qq" || channel === "feishu" && /\.(opus|ogg)$/i.test(file.name ?? "");
  const video = channel !== "feishu" || /\.mp4$/i.test(file.name ?? "");
  const kind = mime.startsWith("image/") ? "image" : mime.startsWith("audio/") && audio ? "audio" : mime.startsWith("video/") && video ? "video" : "file";
  return { kind, source: file.path, fileName: file.name };
}

export default function consoleScreen(ctx: ComposeDslContext): ComposeNode {
  const ui = ctx.UI;
  const [data, setData] = ctx.useState<ConsoleDashboard | null>("dashboard", null);
  const [view, setView] = ctx.useState<View>("view", "overview");
  const [width, setWidth] = ctx.useState("width", 0);
  const [changingAccount, setChangingAccount] = ctx.useState("changingAccount", false);
  const [confirmLogout, setConfirmLogout] = ctx.useState("confirmLogout", false);
  const [login, setLogin] = ctx.useState<NonNullable<ManagementStatus["login"]> | null>("login", null);
  const [appId, setAppId] = ctx.useState("appId", "");
  const [secret, setSecret] = ctx.useState("secret", "");
  const [code, setCode] = ctx.useState("code", "");
  const [query, setQuery] = ctx.useState("query", "");
  const [filter, setFilter] = ctx.useState<Channel | null>("filter", null);
  const [selected, select] = ctx.useState<Conversation | null>("selected", null);
  const [history, setHistory] = ctx.useState<History | null>("history", null);
  const [reply, setReply] = ctx.useState<string | null>("reply", null);
  const [draft, setDraft] = ctx.useState("draft", "");
  const [media, setMedia] = ctx.useState<Media | null>("media", null);
  const [notice, setNotice] = ctx.useState("notice", "");
  const [error, setError] = ctx.useState("error", "");
  const [busy, setBusy] = ctx.useState("busy", false);
  const working = ctx.useRef("working", false);

  async function refresh(): Promise<void> { setData(await call<ConsoleDashboard>({ action: "dashboard" })); }
  async function run(work: () => Promise<void>): Promise<void> {
    if (working.current) return;
    working.current = true; setBusy(true); setNotice(""); setError("");
    try { await work(); }
    catch (error) { setError(error instanceof Error ? error.message : String(error)); }
    finally { working.current = false; setBusy(false); }
  }
  async function load(conversation: Conversation, before?: number): Promise<void> {
    const next = await call<History>({ action: "history", channel: conversation.channel, conversationKey: conversation.key, limit: 20, before });
    setHistory(before === undefined ? next : { ...next, messages: [...next.messages, ...(history?.messages ?? [])].slice(0, 100) });
  }
  async function manage(command: Manage): Promise<void> {
    const status = await call<ManagementStatus>(command);
    if (status.login) setLogin(status.login);
    if (command.command === "connect") { setSecret(""); setAppId(""); setChangingAccount(false); }
    if (command.command === "logout") setConfirmLogout(false);
    if (command.command === "login_verify") setCode("");
    await refresh();
    if (command.command === "test") setNotice(pick(labels.connectionVerified));
  }
  async function show(next: View): Promise<void> {
    if (working.current || next === view) return;
    setView(next); setNotice(""); setError("");
    setAppId(""); setSecret(""); setCode(""); setLogin(null); setChangingAccount(false); setConfirmLogout(false);
    if (next === "wechat" && data?.connectors.some(connector => connector.channel === next && connector.available)) {
      await run(async () => setLogin((await call<ManagementStatus>({ action: "manage", channel: next, command: "login_status" })).login ?? null));
    }
  }
  ctx.useEffect("refresh", () => {
    let active = true;
    let timer: number | null = null;
    const tick = async () => {
      try {
        if (!working.current) {
          if (view === "wechat" && login && ["wait", "scaned", "scaned_but_redirect", "need_verifycode"].includes(login.state)) {
            const result = await call<ManagementStatus>({ action: "manage", channel: "wechat", command: "login_status" });
            if (active && !working.current && result.login) setLogin(result.login);
          }
          const next = await call<ConsoleDashboard>({ action: "dashboard" });
          if (active && !working.current) setData(next);
        }
      } catch (error) { if (active && !working.current) setError(error instanceof Error ? error.message : String(error)); }
      finally { if (active) timer = setTimeout(() => void tick(), view === "wechat" && login?.qrContent ? 1800 : 6000); }
    };
    timer = setTimeout(() => void tick(), 1500);
    return () => { active = false; if (timer !== null) clearTimeout(timer); };
  }, [view, login?.state, login?.qrContent]);

  const { colors, shape, logo, text, muted: sub, icon, row, flow, stack: column, badge, tile, status: stateBadge, button, card, empty } = consoleLayout(ctx, busy);
  const field = (key: string, label: string, value: string, onValueChange: (val: string) => void, options: { isPassword?: boolean; singleLine?: boolean } = {}) =>
    ui.OutlinedTextField({ key, label, value, onValueChange, fillMaxWidth: true, enabled: !busy, singleLine: true, ...options });
  const heading = (value: string) => text(value, "titleMedium");
  const formatTime = (ms: number) => !Number.isFinite(ms) || ms <= 0 ? "" : new Date(ms).toLocaleString();
  const qrSvg = ctx.useMemo("qr", () => {
    if (!login?.qrContent) return "";
    try { const matrix = qr(0, "M"); matrix.addData(login.qrContent, "Byte"); matrix.make(); return matrix.createSvgTag({ cellSize: 4, margin: 16, scalable: true }); }
    catch { return ""; }
  }, [login?.qrContent]);

  const nodes: ComposeNode[] = [];
  const closeConversation = () => { select(null); setHistory(null); setReply(null); setDraft(""); setMedia(null); setNotice(""); setError(""); };
  const conversations = data?.conversations ?? [];
  const connectorFor = (channel: Channel) => data?.connectors.find(connector => connector.channel === channel);
  const openConversation = (item: Conversation) => run(async () => {
    await load(item); select(item); setReply(null); setDraft(""); setMedia(null); setView("conversations");
  });
  const openList = (channel: Channel | null) => { closeConversation(); setQuery(""); setFilter(channel); return show("conversations"); };
  const sessionRow = (item: Conversation) => ui.Surface({ key: `open-${item.key}`, fillMaxWidth: true, shape,
    containerColor: colors.surfaceContainerLow, ...(busy ? {} : { onClick: () => openConversation(item) }) },
  ui.Column({ padding: { horizontal: 12, vertical: 10 }, fillMaxWidth: true }, row(`session-${item.key}`, [tile(item.channel, 32),
    ui.Column({ weight: 1, spacing: 4 }, [text(item.title, "titleSmall", { maxLines: 1, overflow: "ellipsis" }),
      sub([platformShort(item.channel), item.scene === "group" ? pick(labels.sceneGroup) : pick(labels.sceneDirect), formatTime(item.lastMessageAt)].filter(Boolean).join(" · "))]),
    icon("ChevronRight", 18, colors.onSurfaceVariant)])));

  if (view === "conversations" && selected) {
    const target = selected.channel === "qq" ? reply
      : reply ?? history?.latestReplyKey ?? [...(history?.messages ?? [])].reverse().find(item => item.replyKey)?.replyKey;
    const canSend = !!target || selected.channel !== "wechat";
    nodes.push(row("conversation-title", [ui.IconButton({ key: "back", icon: "ArrowBack", tooltip: pick(labels.backToList), enabled: !busy, onClick: closeConversation }),
      ui.Column({ weight: 1, spacing: 3 }, [text(selected.title, "titleLarge", { maxLines: 2, overflow: "ellipsis" }), sub(platformName(selected.channel))])]));
    if (history?.truncated && history.messages.length < 100 && history.messages[0]) nodes.push(flow("older-actions", [button("older", pick(labels.loadEarlier), () => run(() => load(selected, history.messages[0].receivedAt)), "text", true, "History")]));
    if (!history?.messages.length) nodes.push(empty("empty-history", "ChatBubbleOutline", pick(labels.noRecent)));
    for (const message of history?.messages ?? []) {
      const outgoing = message.direction === "outgoing";
      const sender = message.authorName || (outgoing ? pick(labels.bot) : pick(labels.receivedMessage));
      const delivery = !outgoing ? null : message.delivery === "rejected" ? badge(pick(labels.deliveryRejected), colors.onErrorContainer, colors.errorContainer) :
        message.delivery === "unknown" ? badge(pick(labels.deliveryUnknown)) : badge(pick(labels.deliveryAccepted));
      const attachments = (message.media ?? []).map((value, index) => {
        const label = value.name || pick(mediaLabel[value.kind]);
        if (message.direction === "outgoing" || !value.downloadable) return sub(label);
        return flow(`attachment-${message.messageId}-${index}`, [sub(label), button(`save-${message.messageId}-${index}`, `${pick(labels.save)}${pick(mediaLabel[value.kind])}`, () => run(async () => {
          const { fileName, mimeType, contentBase64 } = await call<ConsoleAttachment>({ action: "attachment", channel: selected.channel,
            conversationKey: selected.key, messageId: message.messageId, index });
          const suggestedName = fileName && fileName !== "." && fileName !== ".." ? fileName : pick(labels.attachment);
          const extension = /\.([a-z0-9]{1,12})$/i.exec(suggestedName)?.[1];
          const result = await ctx.saveFile({suggestedName, mimeType, contentBase64, extensions: extension ? [extension] : []});
          if (!result.cancelled) setNotice(pick(labels.attachmentSaved));
        }), "text", true, "Download")]);
      });
      const quoted = !!reply && reply === message.replyKey;
      nodes.push(ui.Box({ key: `message-${message.messageId}`, fillMaxWidth: true, contentAlignment: outgoing ? "end" : "start" },
        ui.Column({ modifier: ctx.Modifier.widthIn({ maxWidth: 680 }), padding: 12, spacing: 6, backgroundShape: shape,
          background: outgoing ? colors.secondaryContainer : colors.surfaceContainerLow }, [
        flow(`metadata-${message.messageId}`, [text(sender, "labelLarge", { maxLines: 1, overflow: "ellipsis" }), sub(formatTime(message.receivedAt)), ...(delivery ? [delivery] : [])]),
        ...(message.text ? [text(message.text)] : []), ...attachments,
        ...(message.replyKey ? [button(`reply-${message.messageId}`, quoted ? pick(labels.cancelQuote) : pick(labels.replyWithQuote), () => setReply(quoted ? null : message.replyKey!), quoted ? "tonal" : "text", true, "Reply")] : []),
        ...(message.delivery === "rejected" && message.text && !message.media?.length && !message.text.startsWith("[") && !draft && !media ?
          [button(`draft-${message.messageId}`, pick(labels.restoreDraft), () => setDraft(message.text))] : [])])));
    }
    if (canSend) {
      const quoted = reply ? history?.messages.find(message => message.replyKey === reply) : undefined;
      const composer: ComposeNode[] = [];
      if (reply) composer.push(flow("quote", [icon("Reply", 16), text(quoted?.text || pick(labels.quotedSelected), "bodySmall", { maxLines: 1, overflow: "ellipsis" }), button("clear-quote", pick(labels.cancelQuote), () => setReply(null))]));
      composer.push(field("draft", target ? pick(labels.replyPlaceholder) : pick(labels.messagePlaceholder), draft, setDraft, { singleLine: false }));
      if (media) composer.push(sub(format(labels.mediaLine, pick(mediaLabel[media.kind]), media.fileName ?? pick(labels.selected))));
      if (media?.kind === "video" && selected.channel === "feishu") composer.push(button("cover", media.cover ? pick(labels.changeCover) : pick(labels.addCover), () => run(async () => {
        const picked = await ctx.openFilePicker({ picker: "image" }); if (picked.files[0]) setMedia({ ...media, cover: picked.files[0].path });
      })));
      composer.push(flow("send-actions", [button("attachment", media ? pick(labels.removeAttachment) : pick(labels.addAttachment), () => run(async () => {
        if (media) { setMedia(null); return; }
        const picked = await ctx.openFilePicker({ picker: "document" });
        if (picked.files[0]) setMedia(filePayload(selected.channel, picked.files[0]));
      }), "text", true, media ? "Close" : "AttachFile"), button("send", media ? pick(labels.sendAttachment) : pick(labels.send), () => run(async () => {
        const fields = media ? { media } : { text: draft.trim() };
        try {
          await call(target ? { action: "console_reply", channel: selected.channel, conversationKey: selected.key, key: target, ...fields }
            : { action: "send", channel: selected.channel, conversationKey: selected.key, ...fields });
        } catch (error) {
          try { await load(selected); } catch { /* Preserve the original send error. */ }
          throw error;
        }
        setReply(null); if (media) setMedia(null); else setDraft("");
        setNotice(pick(labels.deliveryAccepted));
        try { await load(selected); } catch { setNotice(pick(labels.sentRefreshFailed)); }
      }), "primary", !!(media || draft.trim()), "Send")]));
      nodes.push(card("composer", composer));
    }
  } else if (view === "overview") {
    const wide = width >= 720;
    const cards = CHANNELS.map(channel => {
      const connector = connectorFor(channel);
      const count = conversations.filter(item => item.channel === channel).length;
      const action = button(`settings-${channel}`, !connector?.available ? pick(labels.view) : connector.status?.configured ? pick(labels.manage) : pick(labels.connect),
        () => show(channel), connector?.available && !connector.status?.configured ? "primary" : "tonal");
      return card(`channel-${channel}`, [row(`connector-${channel}`, [tile(channel),
        ui.Column({ weight: 1, spacing: 4 }, [text(platformName(channel), "titleSmall", { fontWeight: "bold" }), sub(format(labels.sessionsCount, count))]),
        ...(!wide ? [action] : [])]),
        flow(`status-${channel}`, [stateBadge(connector, !!data), ...(wide ? [action] : [])])]);
    });
    nodes.push(text(pick(labels.bots), "titleMedium"));
    if (wide) nodes.push(row("channel-grid", cards.map((item, index) => ui.Box({ key: CHANNELS[index], weight: 1 }, item))));
    else nodes.push(...cards);
    nodes.push(row("recent-heading", [text(pick(labels.recentConversations), "titleMedium", { weight: 1 }),
      button("all-conversations", pick(labels.allConversations), () => openList(null), "text", true, "ChevronRight")]));
    if (conversations.length) nodes.push(...conversations.slice(0, 5).map(sessionRow));
    else nodes.push(empty("no-recent-conversations", "Inbox", data ? pick(labels.noMessagesYet) : error ? pick(labels.conversationsFailed) : pick(labels.loadingConversations)));
  } else if (view === "conversations") {
    const search = query.trim().toLocaleLowerCase();
    const visible = conversations.filter(item => (!filter || item.channel === filter) && item.title.toLocaleLowerCase().includes(search)).slice(0, 100);
    nodes.push(text(pick(labels.conversations), "titleLarge"), field("search", pick(labels.searchConversations), query, setQuery),
      ui.SegmentedControl({ key: "filters", value: filter ?? "all", enabled: !busy,
        options: [{ value: "all", label: pick(labels.all) }, ...CHANNELS.map(value => ({ value, label: platformShort(value) }))],
        onValueChange: (value: string) => setFilter(CHANNELS.find(channel => channel === value) ?? null) }));
    if (!visible.length) nodes.push(empty("no-conversations", search ? "Search" : "Inbox", !data ? error ? pick(labels.conversationsFailed) : pick(labels.loadingConversations) : search ? pick(labels.noMatchingConversations) : pick(labels.noMessagesYet)));
    else nodes.push(...visible.map(sessionRow));
  } else {
    const channel = view;
    const nativeSettings = platformSettings(channel);
    const name = platformName(channel);
    const connector = connectorFor(channel);
    const status = connector?.status;
    const panels: ComposeNode[] = [];
    nodes.push(row("bot-title", [tile(channel), ui.Column({ weight: 1, spacing: 4 }, [text(name, "titleLarge"), stateBadge(connector, !!data)])]));
    const shortcuts: ComposeNode[] = [button(`conversations-${channel}`, pick(labels.viewConversations), () => openList(channel), "tonal", true, "Forum")];
    if (nativeSettings && connector?.available) shortcuts.push(button(`native-${channel}`, pick(labels.advancedSettings), () => run(async () => { await ctx.navigate(nativeSettings); }), "text", true, "Settings"));
    if (data && !connector?.available) shortcuts.push(button("extensions", pick(labels.openPackageManager), () => run(async () => { await ctx.navigate("native.package_manager"); }), "text", true, "Extension"));
    nodes.push(flow("platform-shortcuts", shortcuts));
    if (connector?.issue || status?.error) nodes.push(sub(connector?.issue || status?.error || ""));
    if (status && connector?.available) {
      const controls: ComposeNode[] = [heading(pick(labels.connection))];
      if (channel === "wechat") {
        if (!status.configured || (login && !["idle", "confirmed"].includes(login.state))) {
          controls.push(button("qr-start", qrSvg ? pick(labels.newQrCode) : pick(labels.getLoginQrCode), () => run(() => manage({ action: "manage", channel, command: "login_start" })), "primary", true, "QrCode"));
          if (qrSvg) controls.push(ui.Svg({ key: "qr", source: qrSvg, width: 204, height: 204 }),
            sub(login?.state === "need_verifycode" ? pick(labels.needVerifyCode) : login?.state === "scaned" ? pick(labels.scannedWaiting) : pick(labels.waitingForScan)),
            button("qr-cancel", pick(labels.cancelQr), () => run(() => manage({ action: "manage", channel, command: "login_cancel" }))));
          if (login?.state === "need_verifycode") controls.push(field("verify", pick(labels.wechatVerifyCode), code, setCode, { isPassword: true }),
            button("submit-code", pick(labels.submitCode), () => run(() => manage({ action: "manage", channel, command: "login_verify", code })), "primary", !!code.trim()));
          if (login?.error) controls.push(sub(login.error));
        } else {
          controls.push(flow("wechat-account", [button("qr-renew", pick(labels.scanAgain), () => run(() => manage({ action: "manage", channel, command: "login_start" }))),
            button("logout", confirmLogout ? pick(labels.confirmLogout) : pick(labels.logout), () => confirmLogout ? run(() => manage({ action: "manage", channel, command: "logout" })) : setConfirmLogout(true))]));
        }
      } else if (!status.configured || changingAccount) {
        controls.push(field("app-id", "App ID", appId, setAppId), field("secret", "App Secret", secret, setSecret, { isPassword: true }),
          button("connect", pick(labels.verifyAndConnect), () => run(() => manage({ action: "manage", channel, command: "connect", appId, appSecret: secret })), "primary", !!(appId.trim() && secret.trim()), "Link"));
        if (changingAccount) controls.push(button("cancel-change", pick(labels.cancel), () => { setChangingAccount(false); setAppId(""); setSecret(""); }));
      } else controls.push(button("change-account", pick(labels.changeCredentials), () => setChangingAccount(true)));
      if (status.configured) controls.push(flow("controls", [
        button("toggle", status.listenerEnabled ? pick(labels.stopListening) : pick(labels.startListening), () => run(() => manage({ action: "manage", channel, command: status.listenerEnabled ? "stop" : "start" })), "tonal"),
        button("test", pick(labels.testConnection), () => run(() => manage({ action: "manage", channel, command: "test" })))]));
      panels.push(card("connection-controls", [column(`settings-${channel}-body`, controls, 12)]));
      if (status.configured) {
        const replies: ComposeNode[] = [heading(pick(labels.autoReply)),
          row("auto", [text(channel === "feishu" ? pick(labels.autoReplyDirect) : pick(labels.autoReplyPlain), "bodyMedium", { weight: 1 }), ui.Switch({ checked: status.autoReplyEnabled === true,
            enabled: !busy && status.listenerEnabled === true, onCheckedChange: enabled => { void run(() => manage({ action: "manage", channel, command: "start", autoReply: enabled })); } })])];
        if (channel === "qq" && status.replyActivity) {
          const activity = status.replyActivity;
          const group = {
            mentioned: pick(labels.groupReplyMentioned), all: pick(labels.groupReplyAll), ai: pick(labels.groupReplyAi), off: pick(labels.groupReplyOff),
          }[activity.groupMode];
          replies.push(sub(`${activity.directEnabled ? pick(labels.directRepliesOn) : pick(labels.directRepliesOff)} · ${group}`),
            sub(format(labels.runActivity, activity.received, activity.replied)));
          if (status.autoReplyEnabled && !activity.running) replies.push(sub(pick(labels.waitingForListener)));
          if (activity.failed) replies.push(sub(format(labels.failedReplies, activity.failed)));
        }
        if (channel === "feishu" && typeof status.groupAutoReplyEnabled === "boolean") {
          replies.push(row("group-auto", [text(pick(labels.autoReplyGroup), "bodyMedium", { weight: 1 }), ui.Switch({ checked: status.groupAutoReplyEnabled,
            enabled: !busy, onCheckedChange: enabled => { void run(() => manage({ action: "manage", channel, command: "group_auto_reply", enabled })); } })]));
          if (status.groupAutoReplyIssue) replies.push(sub(status.groupAutoReplyIssue));
        }
        panels.push(card("reply-controls", [column("reply-settings", replies)]));
      }
    }
    if (width >= 760 && panels.length > 1 && !(channel === "wechat" && login?.qrContent)) {
      nodes.push(ui.Row({ key: "bot-panels", fillMaxWidth: true, verticalAlignment: "start", spacing: 12 },
        panels.map((panel, index) => ui.Box({ key: index === 0 ? "connection" : "reply", weight: 1 }, panel))));
    } else {
      nodes.push(...panels);
    }
  }
  const refreshControl = ui.IconButton({ key: "refresh", content: icon("Refresh", 20, "#DCE7FF"), tooltip: pick(labels.refresh), enabled: !busy,
    onClick: () => run(async () => { await refresh(); if (view === "conversations" && selected) await load(selected); }) });
  const feedback = error || notice;
  const page = view === "conversations" && selected ? `thread-${selected.key}` : view;
  const inset = { horizontal: 18, vertical: 14 };
  const online = data?.connectors.filter(connector => connector.available && connector.status?.service === "ready").length ?? 0;
  const overviewStatus = data ? format(labels.overviewStatus, online, conversations.length) : pick(labels.loadingConnection);
  return ui.Column({ fillMaxSize: true, horizontalAlignment: "center", onLoad: () => run(refresh) }, [
    ui.Box({ fillMaxWidth: true, modifier: ctx.Modifier.widthIn({ maxWidth: 1040 }), padding: { horizontal: 16, vertical: 10 } },
      ui.Column({ fillMaxWidth: true, padding: inset, background: "#17264D", backgroundShape: { cornerRadius: 18 } }, [
        row("title", [logo(44), ui.Column({ weight: 1, spacing: 4 }, [
          text(pick(labels.title), "titleLarge", { color: "#F4F7FF", fontWeight: "bold" }),
          text(overviewStatus, "bodySmall", { color: "#C0D0F5" }),
        ]), ...(busy ? [ui.CircularProgressIndicator({ width: 16, height: 16, strokeWidth: 2, color: "#77E7C3" })] : []), refreshControl]),
      ])),
    ui[width > 0 && width < 320 ? "SecondaryScrollableTabRow" : "SecondaryTabRow"]({ key: "navigation",
      fillMaxWidth: true, modifier: ctx.Modifier.widthIn({ maxWidth: 1024 }), selectedTabIndex: tabs.indexOf(view),
      tabs: tabs.map(tab => ui.Tab({ key: `tab-${tab}`, selected: view === tab, enabled: !busy, onClick: () => show(tab) },
        ui.Text({ text: label(tab), inheritStyle: true, maxLines: 1, overflow: "ellipsis", letterSpacing: 0 }))),
    }),
    ...(feedback ? [ui.Column({ fillMaxWidth: true, padding: inset, background: error ? colors.errorContainer : colors.secondaryContainer,
      modifier: ctx.Modifier.widthIn({ maxWidth: 1024 }) }, [text(feedback, "bodySmall", { color: error ? colors.onErrorContainer : colors.onSecondaryContainer })])] : []),
    ui.LazyColumn({ key: page, fillMaxWidth: true, weight: 1, padding: { horizontal: 16 }, contentPadding: { vertical: 12 }, spacing: 10,
      modifier: ctx.Modifier.widthIn({ maxWidth: 1024 }).onSizeChanged(size => { if (size.width !== width) setWidth(size.width); }) }, nodes),
  ]);
}
