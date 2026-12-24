import { sha256 } from "@noble/hashes/sha2.js";
import { base64urlnopad, hex } from "@scure/base";

const PLATFORM = "https://platform.deepseek.com";
const API = "https://api.deepseek.com";
const MESSAGES = `${API}/anthropic/v1/messages`;
const AUTH_METHOD = "deepseek_account";
const VERSION = "1.0.0";
const USER_AGENT = `Operit2-DeepSeek-Account/${VERSION}`;

interface AuthSession {
  verifier: string;
  state: string;
  redirectUri: string;
}

interface PlatformResult {
  code: number;
  data: { biz_code: number; biz_data: Record<string, unknown> };
}

/** Registers the optional account provider using Operit's existing browser-auth dialog. */
export function registerToolPkg(): boolean {
  ToolPkg.registerAiProvider({
    id: "deepseek_account",
    displayName: "DeepSeek Account",
    displayNames: { zh: "DeepSeek 账号登录", en: "DeepSeek Account Sign-In" },
    category: "vendor",
    defaultEndpoint: MESSAGES,
    authMethods: [{
      id: AUTH_METHOD,
      kind: "oauth",
      label: "Sign in to DeepSeek",
      labels: { zh: "登录 DeepSeek", en: "Sign in to DeepSeek" },
      start: { function: startAuth },
      complete: { function: completeAuth },
    }],
    listModels: { function: listModels },
    testConnection: { function: testConnection },
    sendMessage: { function: sendMessage },
    calculateInputTokens: { function: calculateInputTokens },
  });
  return true;
}

/** Disables redirects and connection retries for requests carrying account credentials. */
function client(readTimeoutMs = 30_000) {
  return OkHttp.newBuilder().readTimeout(readTimeoutMs)
    .followRedirects(false).retryOnConnectionFailure(false).build();
}

/** Binds this provider and its credentials to the official inference endpoint. */
function requireEndpoint(endpoint: string): void {
  if (endpoint !== MESSAGES) throw new Error("DeepSeek Account requires the official Messages endpoint.");
}

/** Calls the Platform sign-in protocol without exposing response bodies in errors. */
async function platformAuth(method: "auth_init" | "auth_exchange", body: Record<string, unknown>) {
  const response = await client().newRequest().url(`${PLATFORM}/auth-api/v0/dsh/${method}`)
    .method("POST").headers({
      "Content-Type": "application/json",
      "User-Agent": USER_AGENT,
      "x-client-bundle-id": "",
      "x-client-platform": "web",
      "x-client-version": VERSION,
      "x-client-locale": "en_US",
      "x-client-timezone-offset": String(-new Date().getTimezoneOffset() * 60),
    }).body(body, "json").build().execute();
  if (!response.isSuccessful()) throw new Error(`DeepSeek ${method} failed (HTTP ${response.statusCode}).`);
  const result = response.json() as PlatformResult;
  if (result?.code !== 0 || result.data?.biz_code !== 0 || !result.data.biz_data) {
    throw new Error(`DeepSeek rejected ${method}.`);
  }
  return result.data.biz_data;
}

/** Creates a PKCE challenge and keeps the verifier and callback state in Core. */
export async function startAuth({ eventPayload }: Parameters<ToolPkg.AiProviderAuthStartHandler>[0]): Promise<ToolPkg.AiProviderAuthStartResult> {
  requireEndpoint(eventPayload.endpoint);
  const verifier = base64urlnopad.encode(hex.decode(CryptoJS.binary.randomHex(32)));
  const state = base64urlnopad.encode(hex.decode(CryptoJS.binary.randomHex(32)));
  const port = 49152 + (parseInt(CryptoJS.binary.randomHex(2), 16) & 0x3fff);
  const redirectUri = `http://localhost:${port}/oauth/callback`;
  const result = await platformAuth("auth_init", {
    code_challenge: base64urlnopad.encode(sha256(Uint8Array.from(verifier, char => char.charCodeAt(0)))), code_challenge_method: "S256",
    state, redirect_uri: redirectUri, login_source: "web", locale: "en_US",
  });
  const url = result.authorize_url;
  const ttl = result.expires_in;
  if (typeof url !== "string" || !/^https:\/\/platform\.deepseek\.com\/dsh\/authorize\?[^#\s\\]+$/.test(url)
    || typeof ttl !== "number" || !Number.isFinite(ttl) || ttl < 1) {
    throw new Error("DeepSeek returned an invalid sign-in session.");
  }
  return {
    url,
    state: JSON.stringify({ verifier, state, redirectUri } satisfies AuthSession),
    expiresInSeconds: Math.min(600, Math.floor(ttl)),
    instructions: "授权后，复制浏览器地址栏里的完整 localhost 回调地址并粘贴到下方，即使浏览器显示页面无法连接。\nAfter approving, paste the full localhost callback URL from the address bar, even if the browser cannot load the page.",
  };
}

/** Validates the exact loopback URI and matches the returned state before using the code. */
function callbackCode(callback: string | null, session: AuthSession): string {
  const prefix = `${session.redirectUri}?`;
  if (!callback?.startsWith(prefix) || /[#\s\\]/.test(callback)) {
    throw new Error("Paste the full DeepSeek localhost callback URL.");
  }
  const values = new Map<string, string>();
  for (const pair of callback.slice(prefix.length).split("&")) {
    const separator = pair.indexOf("=");
    if (separator < 1) throw new Error("Invalid DeepSeek callback URL.");
    const key = decodeURIComponent(pair.slice(0, separator));
    if (values.has(key)) throw new Error("Invalid DeepSeek callback URL.");
    values.set(key, decodeURIComponent(pair.slice(separator + 1).replace(/\+/g, " ")));
  }
  const code = values.get("code");
  if (!code || values.has("error") || values.get("state") !== session.state) {
    throw new Error("DeepSeek did not authorize this sign-in session.");
  }
  return code;
}

/** Supplies the UUID-shaped client identifier required in the account exchange. */
function deviceId(): string {
  const hex = CryptoJS.binary.randomHex(16);
  const variant = ((parseInt(hex[16], 16) & 3) | 8).toString(16);
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-${variant}${hex.slice(17, 20)}-${hex.slice(20)}`;
}

/** Exchanges a validated one-time code and hands the token to Core's credential store. */
export async function completeAuth({ eventPayload }: Parameters<ToolPkg.AiProviderAuthCompleteHandler>[0]): Promise<ToolPkg.AiProviderAuthAuthorizedResult> {
  requireEndpoint(eventPayload.endpoint);
  if (!eventPayload.state) throw new Error("DeepSeek sign-in session expired.");
  const session = JSON.parse(eventPayload.state) as AuthSession;
  const result = await platformAuth("auth_exchange", {
    code: callbackCode(eventPayload.code, session), code_verifier: session.verifier,
    redirect_uri: session.redirectUri, device_id: deviceId(), device_model: "Operit2", os_version: "unknown",
  });
  const token = result.token;
  if (typeof token !== "string" || !/^[\x21-\x7e]+$/.test(token)) throw new Error("DeepSeek returned an invalid account token.");
  const user = result.user as { id_profile?: { name?: unknown } } | undefined;
  const name = user?.id_profile?.name;
  return { status: "authorized", accessToken: token, ...(typeof name === "string" && name.trim() ? { accountLabel: name.trim() } : {}) };
}

/** Obtains signed-in headers without forwarding API keys or user-supplied headers. */
function accountHeaders({ config, auth }: ToolPkg.AiProviderBaseEventPayload): Record<string, string> {
  requireEndpoint(config.apiEndpoint);
  if (auth?.authMethodId !== AUTH_METHOD || typeof config.apiKey !== "string" || !/^[\x21-\x7e]+$/.test(config.apiKey)) {
    throw new Error("Sign in to your DeepSeek account first.");
  }
  return { "x-dsh-auth-token": config.apiKey, "User-Agent": USER_AGENT };
}

/** Reports account rejection without including credentials or remote payloads in errors. */
function checkResponse(response: OkHttpResponse): void {
  if (response.statusCode === 401) throw new Error("DeepSeek rejected this account session. Sign in again.");
  if (!response.isSuccessful()) throw new Error(`DeepSeek request failed (HTTP ${response.statusCode}).`);
}

/** Reads the account's live model catalog without substituting API-key models. */
export async function listModels({ eventPayload }: ToolPkg.AiProviderListModelsEvent): Promise<ToolPkg.AiProviderListModelsResult> {
  const response = await client().get(`${API}/models`, accountHeaders(eventPayload));
  checkResponse(response);
  const { data } = response.json() as { data?: Array<{
    id?: string; name?: string; input_modalities?: string[]; context_window?: number; max_output_tokens?: number;
  }> };
  if (!Array.isArray(data)) throw new Error("DeepSeek returned an invalid model list.");
  const models: ToolPkg.AiProviderModelOption[] = [];
  for (const model of data) {
    if (typeof model?.id !== "string" || !model.id || (model.input_modalities && !model.input_modalities.includes("text"))) continue;
    models.push({
      id: model.id, name: model.name?.trim() || model.id,
      contextTokens: model.context_window, outputTokens: model.max_output_tokens,
      capabilities: { imageInput: false, toolCall: false },
    });
  }
  return { models };
}

/** Probes the same authenticated endpoint used for discovery. */
export async function testConnection({ eventPayload }: ToolPkg.AiProviderTestConnectionEvent): Promise<ToolPkg.AiProviderTestConnectionResult> {
  const response = await client().get(`${API}/models`, accountHeaders(eventPayload));
  checkResponse(response);
  return { success: true };
}

/** Collects authored text and text-mode tool history, excluding reasoning and status. */
function turnText(turn: ToolPkg.PromptTurn): string {
  const parts = (turn.parts ?? []).filter(part => part.kind !== "thinking" && part.kind !== "status");
  return [turn.content, ...parts.map(part => part.content)].filter(Boolean).join("\n\n");
}

/** Maps history to the DeepSeek Messages text protocol. */
function messageHistory(history: ToolPkg.PromptTurn[]) {
  const system: string[] = [];
  const messages: Array<{ role: "user" | "assistant"; content: string }> = [];
  for (const turn of history) {
    const content = turnText(turn);
    if (!content) continue;
    if (turn.kind === "SYSTEM" || turn.kind === "SUMMARY") {
      system.push(content);
      continue;
    }
    const role = turn.kind === "ASSISTANT" || turn.kind === "TOOL_CALL" ? "assistant" : "user";
    const previous = messages[messages.length - 1];
    if (previous?.role === role) previous.content += `\n\n${content}`;
    else messages.push({ role, content });
  }
  return { messages, ...(system.length ? { system: system.join("\n\n") } : {}) };
}

interface MessagesUsage {
  input_tokens?: number;
  cache_read_input_tokens?: number;
  cache_creation_input_tokens?: number;
  output_tokens?: number;
}

interface MessagesEvent {
  type: string;
  delta?: { type?: string; text?: string; stop_reason?: string };
  content_block?: { type?: string; text?: string };
  message?: { usage?: MessagesUsage };
  usage?: MessagesUsage;
}

/** Streams text and collects the usage fields from DeepSeek's Messages events. */
export async function sendMessage({ eventPayload }: ToolPkg.AiProviderSendMessageEvent): Promise<ToolPkg.AiProviderSendMessageResult> {
  const headers = accountHeaders(eventPayload);
  const { config, chatHistory, enableThinking, stream } = eventPayload;
  const maxTokens = eventPayload.modelParameters?.find(parameter => parameter.apiName === "max_tokens" && parameter.isEnabled === true)?.currentValue;
  const request = client(300_000).newRequest().url(MESSAGES).method("POST").headers({
    ...headers, Accept: "text/event-stream", "Content-Type": "application/json", "anthropic-version": "2023-06-01",
  }).body({
    ...messageHistory(chatHistory), model: config.modelId, stream: true,
    max_tokens: typeof maxTokens === "number" && Number.isSafeInteger(maxTokens) && maxTokens > 0 ? maxTokens : 4096,
    thinking: { type: enableThinking ? "enabled" : "disabled" },
    ...(enableThinking ? { output_config: { effort: "high" } } : {}),
  }, "json").build();

  let buffer = "";
  let text = "";
  let started = false;
  let finished = false;
  let usage: MessagesUsage = {};
  const response = await request.execute({ onIntermediateResult(event) {
    if (event.type === "response_started") {
      started = event.statusCode !== undefined && event.statusCode >= 200 && event.statusCode < 300;
      return;
    }
    if (!started || !event.chunk) return;
    buffer += event.chunk;
    for (let separator; (separator = /\r?\n\r?\n/.exec(buffer)); ) {
      const frame = buffer.slice(0, separator.index);
      buffer = buffer.slice(separator.index + separator[0].length);
      const data = frame.split(/\r?\n/).filter(line => line.startsWith("data:")).map(line => line.slice(5).trimStart()).join("\n");
      if (!data) continue;
      const value = JSON.parse(data) as MessagesEvent;
      if (value.type === "error" || value.delta?.stop_reason === "refusal") throw new Error("DeepSeek did not complete the response.");
      if (value.type === "message_start") usage = { ...value.message?.usage };
      if (value.type === "message_delta") usage = { ...usage, ...value.usage };
      if (value.type === "message_stop") finished = true;
      const chunk = value.type === "content_block_start" && value.content_block?.type === "text"
        ? value.content_block.text
        : value.type === "content_block_delta" && value.delta?.type === "text_delta" ? value.delta.text : undefined;
      if (chunk) {
        text += chunk;
        if (stream) sendIntermediateResult({ chunk });
      }
    }
  } });
  checkResponse(response);
  if (!finished) throw new Error("DeepSeek ended the response stream early.");
  const cachedInput = usage.cache_read_input_tokens ?? 0;
  return {
    text,
    usage: {
      input: (usage.input_tokens ?? 0) + (usage.cache_creation_input_tokens ?? 0) + cachedInput,
      cachedInput, output: usage.output_tokens,
    },
  };
}

/** Estimates input tokens locally; DeepSeek supplies exact usage after generation. */
export function calculateInputTokens({ eventPayload }: ToolPkg.AiProviderCalculateInputTokensEvent): ToolPkg.AiProviderCalculateInputTokensResult {
  const chars = eventPayload.chatHistory.reduce((sum, turn) => sum + turnText(turn).length, 0);
  return { tokens: Math.ceil(chars / 4) };
}
