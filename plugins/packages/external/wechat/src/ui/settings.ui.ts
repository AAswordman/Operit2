import type {
  ComposeDslContext,
  ComposeNode,
} from "../../../../../types/v200/compose-dsl";
import qrcode from "../vendor/qrcode.js";
import { call } from "../rpc.js";
import {
  errorText,
  type AutoReplyParams,
  type ReplyRole,
  type Status,
} from "../model.js";
import { format, text } from "../lang.js";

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
      throw new Error(text("enterReplyWaitTimeBetween1600Seconds"));
    }
    if (profile.trim() === "") throw new Error(text("enterWaifuProfileName"));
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
    stopped: text("botStopped"),
    connecting: text("connectingWechat"),
    ready: text("wechatConnected"),
    error: text("wechatConnectionFailed"),
  };
  const state =
    status === null ? text("readingConfiguration") : labels[status.service.state];
  const choices = [
    { selection: "", name: text("followCurrentCharacter") },
    { selection: "model:chat", name: text("modelChat") },
    ...roles,
  ];
  if (!choices.some((role) => role.selection === selection))
    choices.push({ selection, name: text("savedCharacter") });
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
        ? format("signedAsBot0", status.account.botId)
        : text("getQrCodeThenScanConfirmWechat"),
    ),
    button(
      "login",
      status?.account ? text("scanQrAgainSign") : text("getLoginQrCode"),
      () =>
        operate(text("gettingQrCode"), async () => {
          await call({ action: "login_start" });
          return text("scanQrCodeWechatConfirm");
        }),
      true,
    ),
  ];
  if (qrSvg !== "")
    connection.push(
      ctx.UI.Svg({ key: "qrCode", source: qrSvg, width: 260, height: 260 }),
      description(
        status?.login.state === "scaned"
          ? text("scannedConfirmWechat")
          : text("waitingScanQrCodeValidAboutFiveMinutes"),
      ),
      field(
        "qrLink",
        text("loginQrPayloadCanBeCopiedAnotherDevice"),
        status!.login.qrContent,
        () => {},
      ),
      button("cancelLogin", text("cancelSign"), () =>
        operate(text("cancellingSign"), async () => {
          await call({ action: "login_cancel" });
          return text("qrSignCancelled");
        }),
      ),
    );
  if (status?.login.state === "need_verifycode")
    connection.push(
      field("verifyCode", text("verificationCodeShownWechat"), verifyCode, setVerifyCode),
      button(
        "verify",
        text("submitCode"),
        () =>
          operate(text("verifying"), async () => {
            await call({ action: "login_verify", code: verifyCode });
            setVerifyCode("");
            return text("verificationCodeSubmitted");
          }),
        true,
      ),
    );
  if (status?.login.error) connection.push(description(status.login.error));
  if (status?.account)
    connection.push(button("logout", text("signOut"), () => setConfirmLogout(true)));
  if (confirmLogout)
    connection.push(
      description(
        text("signingOutDeletesDeviceSCredentialsPendingMessagesExistingNativeChatsKept"),
      ),
      button("confirmLogout", text("confirmSignOut"), () =>
        operate(text("signingOut"), async () => {
          await call({ action: "logout" });
          setConfirmLogout(false);
          return text("signedOutWechat");
        }),
      ),
      button("keepAccount", text("cancel"), () => setConfirmLogout(false)),
    );

  const reply: ComposeNode[] = [
    ctx.UI.DropdownMenu(
      {
        key: "role",
        label: text("replyCharacter"),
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
      text("eachWechatUserHasTheirOwnNativeChatCharacterChangeAppliesNewConversationsExistingOnesKeepOriginalCharacterHistory"),
    ),
    ctx.UI.Row(
      { fillMaxWidth: true, verticalAlignment: "center", spacing: 12 },
      [
        ctx.UI.Text({ text: text("aiAutoReply"), weight: 1 }),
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
          description(format("failedLoadCharacters0", roleError)),
          button("reloadRoles", text("reloadCharacters"), loadRoles),
        ]
      : []),
    button("advanced", advanced ? text("hideAdvancedSettings") : text("advancedSettings"), () =>
      setAdvanced(!advanced),
    ),
  ];
  if (advanced)
    reply.push(
      field("deadline", text("replyWaitTimeSeconds"), deadline, setDeadline),
      field("instruction", text("replyInstructions"), instruction, setInstruction, true),
      field("chatGroup", text("chatHistoryGroup"), group, setGroup),
      field("waifuProfile", text("waifuProfileName"), profile, setProfile),
      description(text("sentenceSplittingTypingRhythmEmotionStickersSelfiesConfiguredWaifuPlugin")),
    );
  reply.push(
    button("saveReplies", text("saveReplySettings"), () =>
      operate(text("savingSettings"), async () => {
        await call({ action: "auto_configure", params: replies() });
        return text("replySettingsSaved");
      }),
    ),
  );
  if (status?.listenerEnabled && status.service.state !== "error")
    reply.push(
      button(
        "stop",
        text("stopBot"),
        () =>
          operate(text("stoppingBot"), async () => {
            await call({ action: "stop" });
            return text("theBotStoppedWillStayStoppedNextTimeAppOpens");
          }),
        true,
      ),
    );
  else
    reply.push(
      button(
        "start",
        text("saveStartBot"),
        () =>
          operate(text("startingBot"), async () => {
            await call({ action: "auto_configure", params: replies() });
            await call({ action: "start" });
            return text("theBotRunningTryMessagingWechat");
          }),
        true,
      ),
    );

  const children: ComposeNode[] = [
    ctx.UI.Text({ text: text("wechatBot"), style: "headlineMedium" }),
    description(text("scanConnectChooseCharacterChatOperitWechat")),
    card("statusCard", state, [
      description(
        format("pending0Replied1", status?.queue.size ?? 0, status?.autoReply.repliedCount ?? 0),
      ),
      ...(busy ? [description(busy)] : []),
      ...(status?.service.error
        ? [ctx.UI.Text({ text: status.service.error, color: colors.error })]
        : []),
      ...(error ? [ctx.UI.Text({ text: error, color: colors.error })] : []),
      ...(message ? [description(message)] : []),
      ctx.UI.TextButton({
        key: "refresh",
        text: text("refreshStatus"),
        enabled: busy === "",
        onClick: async () => {
          if (!initialized.current) await load();
          else
            await operate(text("refreshing"), async () => {
              await refresh();
              return "";
            });
        },
      }),
    ]),
    card("connectionCard", text("connectWechat"), connection),
    card("replyCard", text("replySettings"), reply),
  ];
  const deliveries = status?.autoReply.deliveries ?? (status?.autoReply.delivery ? [status.autoReply.delivery] : []);
  for (const [index, delivery] of deliveries.entries()) {
    children.push(
      card(`deliveryCard${index}`, text("replyStatus"), [
        description(format("user0Message12SegmentSSent", delivery.userId, delivery.messageId, delivery.delivered)),
        ctx.UI.Text({ text: delivery.error || text("replying"), color: colors.error }),
        ...(delivery.state === "failed" ? [
          description(text("furtherAutoRepliesUserPausedOtherUsersStillHandledRetryingWholeRequestMayResendContentWasAlreadySentSoCheckWechatFirst")),
          button(`retryDelivery${index}`, text("retryWholeRequest"), () =>
            operate(text("schedulingRetry"), async () => {
              await call({ action: "delivery_resolve", resolution: "retry", message_id: delivery.messageId, user_id: delivery.userId });
              return text("retryScheduled");
            })),
          button(`discardDelivery${index}`, text("skipReply"), () =>
            operate(text("skipping"), async () => {
              await call({ action: "delivery_resolve", resolution: "discard", message_id: delivery.messageId, user_id: delivery.userId });
              return text("failedReplySkipped");
            })),
        ] : []),
      ]),
    );
  }
  children.push(
    button("diagnostics", diagnostics ? text("hideDiagnostics") : text("diagnostics"), () =>
      setDiagnostics(!diagnostics),
    ),
  );
  if (diagnostics)
    children.push(
      card("diagnosticsCard", text("diagnostics"), [
        description(
          format("received01ChatBindingS", status?.service.receivedCount ?? 0, status?.autoReply.bindingCount ?? 0),
        ),
        description(
          text("theAppMustStayRunningCredentialsStoredOnlyDeviceNotSyncedSpaceStoppingSigningOutWaitCurrentNetworkRequestFinish"),
        ),
        button("peekEvents", text("viewPendingMessages"), () =>
          operate(text("readingMessages"), async () => {
            const result = await call({
              action: "receive",
              params: { limit: 10, consume: false },
            });
            if ("events" in result)
              setEvents(
                result.events
                  .map(
                    (event) => `${event.userId}: ${event.text || text("mediaMessage")}`,
                  )
                  .join("\n"),
              );
            return "";
          }),
        ),
        description(events || text("noMessagePreviewYet")),
        button("clearEvents", text("clearPendingMessages"), () =>
          operate(text("clearingMessages"), async () => {
            await call({ action: "clear" });
            setEvents("");
            return text("pendingMessagesCleared");
          }),
        ),
      ]),
    );
  return ctx.UI.LazyColumn(
    { fillMaxSize: true, padding: 16, spacing: 16, onLoad: load },
    children,
  );
}