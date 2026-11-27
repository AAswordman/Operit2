import type {
  ComposeDslContext,
  ComposeNode,
} from "../../../../../types/compose-dsl";
import qrcode from "../vendor/qrcode.js";
import { call } from "../rpc.js";
import {
  errorText,
  type AutoReplyParams,
  type ReplyRole,
  type Status,
} from "../model.js";

/** Selects user-facing text using the host locale; the Chinese entry keeps the original wording. */
function text(zh: string, en: string): string {
  return getLang().startsWith("zh") ? zh : en;
}

/** Renders native QR onboarding, role selection, lifecycle controls and delivery diagnostics. */
export default function settings(ctx: ComposeDslContext): ComposeNode {
  const initialized = ctx.useRef("initialized", false);
  const working = ctx.useRef("working", false);
  const [status, setStatus] = ctx.useState<Status | null>("status", null);
  const [busy, setBusy] = ctx.useState("busy", "");
  const [error, setError] = ctx.useState("error", "");
  const [message, setMessage] = ctx.useState("message", "");
  const [roles, setRoles] = ctx.useState<ReplyRole[]>("roles", []);
  const [roleError, setRoleError] = ctx.useState("roleError", "");
  const [selection, setSelection] = ctx.useState("selection", "");
  const [enabled, setEnabled] = ctx.useState("enabled", true);
  const [instruction, setInstruction] = ctx.useState("instruction", "");
  const [group, setGroup] = ctx.useState("group", "微信 Bot");
  const [profile, setProfile] = ctx.useState("profile", "default");
  const [deadline, setDeadline] = ctx.useState("deadline", "120");
  const [verifyCode, setVerifyCode] = ctx.useState("verifyCode", "");
  const [advanced, setAdvanced] = ctx.useState("advanced", false);
  const [diagnostics, setDiagnostics] = ctx.useState("diagnostics", false);
  const [events, setEvents] = ctx.useState<string>("events", "");
  const [confirmLogout, setConfirmLogout] = ctx.useState(
    "confirmLogout",
    false,
  );
  const colors = ctx.MaterialTheme.colorScheme;

  /** Reads live state without replacing any unsaved form fields. */
  async function refresh(): Promise<void> {
    const result = await call({ action: "status" });
    if (!("status" in result)) throw new Error("微信状态返回格式错误。");
    setStatus(result.status);
  }

  /** Loads role choices independently so a dependency error does not hide login controls. */
  async function loadRoles(): Promise<void> {
    try {
      const result = await call({ action: "reply_roles" });
      if ("roles" in result) setRoles(result.roles);
      setRoleError("");
    } catch (failure) {
      setRoleError(errorText(failure));
    }
  }

  /** Initializes saved reply drafts once while keeping failed loads retryable. */
  async function load(): Promise<void> {
    if (initialized.current || working.current) return;
    working.current = true;
    try {
      const result = await call({ action: "status" });
      if (!("status" in result)) throw new Error("微信状态返回格式错误。");
      const config = result.status.autoReply.config;
      setStatus(result.status);
      setSelection(config.characterSelection);
      setEnabled(config.enabled);
      setInstruction(config.assistantInstruction);
      setGroup(config.chatGroup);
      setProfile(config.waifuProfile);
      setDeadline(String(config.aiTimeoutMs / 1000));
      initialized.current = true;
      setError("");
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      working.current = false;
    }
    await loadRoles();
  }

  /** Serializes visible actions and reports real errors without overwriting drafts. */
  async function operate(
    label: string,
    operation: () => Promise<string>,
  ): Promise<void> {
    if (working.current) return;
    working.current = true;
    setBusy(label);
    setError("");
    setMessage("");
    try {
      setMessage(await operation());
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      try {
        await refresh();
      } catch (failure) {
        setError(errorText(failure));
      }
      working.current = false;
      setBusy("");
    }
  }

  /** Validates user-facing seconds and returns the exact reply settings patch. */
  function replies(): AutoReplyParams {
    if (
      !/^\d+(?:\.\d{1,3})?$/.test(deadline) ||
      Number(deadline) < 1 ||
      Number(deadline) > 600
    ) {
      throw new Error(text("回复等待时间请填写 1～600 秒。", "Enter a reply wait time between 1 and 600 seconds."));
    }
    if (profile.trim() === "") throw new Error(text("请填写 Waifu 配置名称。", "Enter a Waifu profile name."));
    return {
      enabled,
      character_selection: selection,
      assistant_instruction: instruction,
      chat_group: group.trim(),
      waifu_profile: profile.trim(),
      ai_timeout_ms: Math.round(Number(deadline) * 1000),
    };
  }

  /** Draws supporting text with the active host theme. */
  function description(value: string): ComposeNode {
    return ctx.UI.Text({
      text: value,
      style: "bodySmall",
      color: colors.onSurfaceVariant,
    });
  }

  /** Creates an action that cannot fire twice during one pending operation. */
  function button(
    key: string,
    label: string,
    onClick: () => void | Promise<void>,
    primary = false,
  ): ComposeNode {
    return ctx.UI[primary ? "Button" : "TextButton"]({
      key,
      text: label,
      onClick,
      enabled: busy === "" && status !== null,
      fillMaxWidth: primary,
    });
  }

  /** Builds one stable editable field without coupling it to status refreshes. */
  function field(
    key: string,
    label: string,
    value: string,
    update: (value: string) => void,
    multiline = false,
  ): ComposeNode {
    return ctx.UI.OutlinedTextField({
      key,
      label,
      value,
      onValueChange: update,
      fillMaxWidth: true,
      enabled: busy === "",
      singleLine: !multiline,
      minLines: multiline ? 3 : 1,
      maxLines: multiline ? 6 : 1,
    });
  }

  /** Groups controls into a native Material surface. */
  function card(
    key: string,
    title: string,
    children: ComposeNode[],
  ): ComposeNode {
    return ctx.UI.Card(
      {
        key,
        fillMaxWidth: true,
        containerColor: colors.surfaceContainerLow,
        shape: { cornerRadius: 16 },
      },
      ctx.UI.Column({ fillMaxWidth: true, padding: 16, spacing: 12 }, [
        ctx.UI.Text({ text: title, style: "titleMedium" }),
        ...children,
      ]),
    );
  }

  ctx.useEffect(
    "statusPoll",
    () => {
      let disposed = false;
      let timer: number | null = null;
      /** Observes QR progress and runtime state only while this settings screen exists. */
      async function tick(): Promise<void> {
        try {
          if (!working.current && initialized.current) {
            const result = await call({ action: "status" });
            if (!disposed && "status" in result) setStatus(result.status);
          }
        } catch (failure) {
          if (!disposed) setError(errorText(failure));
        } finally {
          if (!disposed)
            timer = setTimeout(() => {
              void tick();
            }, 1500);
        }
      }
      timer = setTimeout(() => {
        void tick();
      }, 1500);
      return () => {
        disposed = true;
        if (timer !== null) clearTimeout(timer);
      };
    },
    [],
  );

  const labels = {
    stopped: text("机器人已停止", "Bot stopped"),
    connecting: text("正在连接微信…", "Connecting to WeChat…"),
    ready: text("微信已连接", "WeChat connected"),
    error: text("微信连接失败", "WeChat connection failed"),
  };
  const state =
    status === null ? text("正在读取配置…", "Reading configuration…") : labels[status.service.state];
  const choices = [
    { selection: "", name: text("跟随当前角色", "Follow current character") },
    { selection: "model:chat", name: text("模型对话", "Model chat") },
    ...roles,
  ];
  if (!choices.some((role) => role.selection === selection))
    choices.push({ selection, name: text("已保存的角色", "Saved character") });
  const qrSvg = ctx.useMemo(
    "qr",
    () => {
      if (!status?.login.qrContent) return "";
      const code = qrcode(0, "M");
      code.addData(status.login.qrContent, "Byte");
      code.make();
      return code.createSvgTag({ cellSize: 4, margin: 16, scalable: true });
    },
    [status?.login.qrContent],
  );

  const connection: ComposeNode[] = [
    description(
      status?.account
        ? text(`已登录 Bot：${status.account.botId}`, `Signed in as bot: ${status.account.botId}`)
        : text("点击获取二维码，用微信扫码并确认。", "Get a QR code, then scan and confirm it in WeChat."),
    ),
    button(
      "login",
      status?.account ? text("重新扫码登录", "Scan QR again to sign in") : text("获取登录二维码", "Get login QR code"),
      () =>
        operate(text("正在获取二维码…", "Getting QR code…"), async () => {
          await call({ action: "login_start" });
          return text("请用微信扫描二维码并确认。", "Scan the QR code in WeChat and confirm.");
        }),
      true,
    ),
  ];
  if (qrSvg !== "")
    connection.push(
      ctx.UI.Svg({ key: "qrCode", source: qrSvg, width: 260, height: 260 }),
      description(
        status?.login.state === "scaned"
          ? text("已扫码，请在微信中确认。", "Scanned; confirm in WeChat.")
          : text("等待扫码；二维码有效期约五分钟。", "Waiting for scan; the QR code is valid for about five minutes."),
      ),
      field(
        "qrLink",
        text("登录二维码内容（可复制到另一台设备）", "Login QR payload (can be copied to another device)"),
        status!.login.qrContent,
        () => {},
      ),
      button("cancelLogin", text("取消本次登录", "Cancel this sign-in"), () =>
        operate(text("正在取消登录…", "Cancelling sign-in…"), async () => {
          await call({ action: "login_cancel" });
          return text("已取消扫码登录。", "QR sign-in cancelled.");
        }),
      ),
    );
  if (status?.login.state === "need_verifycode")
    connection.push(
      field("verifyCode", text("微信显示的验证码", "Verification code shown in WeChat"), verifyCode, setVerifyCode),
      button(
        "verify",
        text("提交验证码", "Submit code"),
        () =>
          operate(text("正在验证…", "Verifying…"), async () => {
            await call({ action: "login_verify", code: verifyCode });
            setVerifyCode("");
            return text("验证码已提交。", "Verification code submitted.");
          }),
        true,
      ),
    );
  if (status?.login.error) connection.push(description(status.login.error));
  if (status?.account)
    connection.push(button("logout", text("退出登录", "Sign out"), () => setConfirmLogout(true)));
  if (confirmLogout)
    connection.push(
      description(
        text("退出后会删除本设备登录凭据和待处理消息，已有原生聊天记录保留。", "Signing out deletes this device's credentials and pending messages; existing native chats are kept."),
      ),
      button("confirmLogout", text("确认退出登录", "Confirm sign out"), () =>
        operate(text("正在退出登录…", "Signing out…"), async () => {
          await call({ action: "logout" });
          setConfirmLogout(false);
          return text("已退出微信登录。", "Signed out of WeChat.");
        }),
      ),
      button("keepAccount", text("取消", "Cancel"), () => setConfirmLogout(false)),
    );

  const reply: ComposeNode[] = [
    ctx.UI.DropdownMenu(
      {
        key: "role",
        label: text("回复角色", "Reply character"),
        text: choices.find((role) => role.selection === selection)!.name,
        enabled: busy === "",
        fillMaxWidth: true,
        onClick: (index) => setSelection(choices[index].selection),
      },
      choices.map((role) =>
        ctx.UI.Text({ text: role.name, paddingVertical: 8 }),
      ),
    ),
    description(
      text("每位微信用户都有独立的原生聊天。角色变更用于新会话，旧会话保留原角色和历史。", "Each WeChat user has their own native chat. A character change applies to new conversations; existing ones keep the original character and history."),
    ),
    ctx.UI.Row(
      { fillMaxWidth: true, verticalAlignment: "center", spacing: 12 },
      [
        ctx.UI.Text({ text: text("AI 自动回复", "AI auto-reply"), weight: 1 }),
        ctx.UI.Switch({
          key: "autoReply",
          checked: enabled,
          onCheckedChange: setEnabled,
          enabled: busy === "",
        }),
      ],
    ),
    ...(roleError
      ? [
          description(text(`角色列表读取失败：${roleError}`, `Failed to load characters: ${roleError}`)),
          button("reloadRoles", text("重新读取角色", "Reload characters"), loadRoles),
        ]
      : []),
    button("advanced", advanced ? text("收起高级设置", "Hide advanced settings") : text("高级设置", "Advanced settings"), () =>
      setAdvanced(!advanced),
    ),
  ];
  if (advanced)
    reply.push(
      field("deadline", text("回复等待时间（秒）", "Reply wait time (seconds)"), deadline, setDeadline),
      field("instruction", text("回复要求", "Reply instructions"), instruction, setInstruction, true),
      field("chatGroup", text("聊天记录分组", "Chat history group"), group, setGroup),
      field("waifuProfile", text("Waifu 配置名称", "Waifu profile name"), profile, setProfile),
      description(text("分句、打字节奏、情绪表情和自拍效果在 Waifu 插件中配置。", "Sentence splitting, typing rhythm, emotion stickers and selfies are configured in the Waifu plugin.")),
    );
  reply.push(
    button("saveReplies", text("保存回复设置", "Save reply settings"), () =>
      operate(text("正在保存设置…", "Saving settings…"), async () => {
        await call({ action: "auto_configure", params: replies() });
        return text("回复设置已保存。", "Reply settings saved.");
      }),
    ),
  );
  if (status?.listenerEnabled && status.service.state !== "error")
    reply.push(
      button(
        "stop",
        text("停止机器人", "Stop bot"),
        () =>
          operate(text("正在停止机器人…", "Stopping bot…"), async () => {
            await call({ action: "stop" });
            return text("机器人已停止，下次启动应用也会保持停止。", "The bot is stopped and will stay stopped the next time the app opens.");
          }),
        true,
      ),
    );
  else
    reply.push(
      button(
        "start",
        text("保存并启动机器人", "Save and start bot"),
        () =>
          operate(text("正在启动机器人…", "Starting bot…"), async () => {
            await call({ action: "auto_configure", params: replies() });
            await call({ action: "start" });
            return text("机器人已启动，可以在微信中发消息。", "The bot is running; try messaging it in WeChat.");
          }),
        true,
      ),
    );

  const children: ComposeNode[] = [
    ctx.UI.Text({ text: text("微信机器人", "WeChat Bot"), style: "headlineMedium" }),
    description(text("扫码连接，选择角色，在微信中与你的 Operit 对话。", "Scan to connect, choose a character, and chat with your Operit in WeChat.")),
    card("statusCard", state, [
      description(
        text(`待处理 ${status?.queue.size ?? 0} 条 · 已回复 ${status?.autoReply.repliedCount ?? 0} 条`, `Pending ${status?.queue.size ?? 0} · replied ${status?.autoReply.repliedCount ?? 0}`),
      ),
      ...(busy ? [description(busy)] : []),
      ...(status?.service.error
        ? [ctx.UI.Text({ text: status.service.error, color: colors.error })]
        : []),
      ...(error ? [ctx.UI.Text({ text: error, color: colors.error })] : []),
      ...(message ? [description(message)] : []),
      ctx.UI.TextButton({
        key: "refresh",
        text: text("刷新状态", "Refresh status"),
        enabled: busy === "",
        onClick: async () => {
          if (!initialized.current) await load();
          else
            await operate(text("正在刷新…", "Refreshing…"), async () => {
              await refresh();
              return "";
            });
        },
      }),
    ]),
    card("connectionCard", text("接入微信", "Connect WeChat"), connection),
    card("replyCard", text("回复设置", "Reply settings"), reply),
  ];
  const deliveries = status?.autoReply.deliveries ?? (status?.autoReply.delivery ? [status.autoReply.delivery] : []);
  for (const [index, delivery] of deliveries.entries()) {
    children.push(
      card(`deliveryCard${index}`, text("回复状态", "Reply status"), [
        description(text(`用户 ${delivery.userId} · 消息 ${delivery.messageId} · 已发送 ${delivery.delivered} 段`, `User ${delivery.userId} · message ${delivery.messageId} · ${delivery.delivered} segment(s) sent`)),
        ctx.UI.Text({ text: delivery.error || text("正在回复…", "Replying…"), color: colors.error }),
        ...(delivery.state === "failed" ? [
          description(text("该用户的后续自动回复已暂停，其他用户仍可处理。重试整个请求可能重复已发送的内容，请先在微信中核对。", "Further auto-replies to this user are paused; other users are still handled. Retrying the whole request may resend content that was already sent, so check WeChat first.")),
          button(`retryDelivery${index}`, text("重试整个请求", "Retry the whole request"), () =>
            operate(text("正在安排重试…", "Scheduling retry…"), async () => {
              await call({ action: "delivery_resolve", resolution: "retry", message_id: delivery.messageId, user_id: delivery.userId });
              return text("已安排重试。", "Retry scheduled.");
            })),
          button(`discardDelivery${index}`, text("跳过这条回复", "Skip this reply"), () =>
            operate(text("正在跳过…", "Skipping…"), async () => {
              await call({ action: "delivery_resolve", resolution: "discard", message_id: delivery.messageId, user_id: delivery.userId });
              return text("已跳过失败回复。", "Failed reply skipped.");
            })),
        ] : []),
      ]),
    );
  }
  children.push(
    button("diagnostics", diagnostics ? text("收起诊断信息", "Hide diagnostics") : text("诊断信息", "Diagnostics"), () =>
      setDiagnostics(!diagnostics),
    ),
  );
  if (diagnostics)
    children.push(
      card("diagnosticsCard", text("诊断信息", "Diagnostics"), [
        description(
          text(`已接收 ${status?.service.receivedCount ?? 0} 条 · 会话绑定 ${status?.autoReply.bindingCount ?? 0} 个`, `Received ${status?.service.receivedCount ?? 0} · ${status?.autoReply.bindingCount ?? 0} chat binding(s)`),
        ),
        description(
          text("应用需保持运行。登录凭据只保存在本设备，不随空间同步。停止和退出会等待当前网络请求结束。", "The app must stay running. Credentials are stored only on this device and are not synced with the space. Stopping and signing out wait for the current network request to finish."),
        ),
        button("peekEvents", text("查看待处理消息", "View pending messages"), () =>
          operate(text("正在读取消息…", "Reading messages…"), async () => {
            const result = await call({
              action: "receive",
              params: { limit: 10, consume: false },
            });
            if ("events" in result)
              setEvents(
                result.events
                  .map(
                    (event) => `${event.userId}: ${event.text || text("[媒体消息]", "[media message]")}`,
                  )
                  .join("\n"),
              );
            return "";
          }),
        ),
        description(events || text("暂无消息预览。", "No message preview yet.")),
        button("clearEvents", text("清空待处理消息", "Clear pending messages"), () =>
          operate(text("正在清空消息…", "Clearing messages…"), async () => {
            await call({ action: "clear" });
            setEvents("");
            return text("待处理消息已清空。", "Pending messages cleared.");
          }),
        ),
      ]),
    );
  return ctx.UI.LazyColumn(
    { fillMaxSize: true, padding: 16, spacing: 16, onLoad: load },
    children,
  );
}
