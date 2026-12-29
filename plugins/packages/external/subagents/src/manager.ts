import type { Chat } from "../../../../types/v200/chat.js";
import type { ChatSendMessageResultData, ChatMessageInfo } from "../../../../types/v200/results.js";
import type { AgentRepository } from "./storage.js";
import { ownedForegroundTerminals } from "./terminal-cleanup.js";
import {
  DEFAULT_SETTINGS, MAX_ACTIVE_AGENTS, MODEL_IDLE_TIMEOUT_MS, TOOL_IDLE_TIMEOUT_MS, WATCHDOG_INTERVAL_MS,
  CANCEL_SETTLE_GRACE_MS, CLOSE_IDLE_TIMEOUT_MS,
  concurrencyLimit, errorText, isActive, parseSettings, requireText, diagnostics,
  type Agent, type AgentSettings, type AgentSummary, type Capacity, type ParentSnapshot, type Request, type Response, type WaitResult, type TerminalCleanupResult,
} from "./model.js";

/** Supplies only current public Chat capabilities; tests control the actual admission and terminal boundaries. */
export interface ChatPort {
  /** Creates an independent conversation using the explicit source's configuration hooks. */
  create(parentChatId: string): Promise<string>;
  /** Resolves the exact native receipt after the send has settled. */
  send(request: Chat.SendRequest): Promise<ChatSendMessageResultData>;
  /** Reads one committed revision without observing the generation a second time. */
  revision(chatId: string, messageTimestamp: number, variantIndex: number): Promise<ChatMessageInfo & { parts: Chat.MessagePart[] }>;
  /** Requests cancellation of this package's active send in the named chat. */
  cancel(chatId: string): Promise<{ chatId: string; cancelRequested: boolean }>;
  /** Reads the host's structured processing state without inferring completion from message text. */
  isProcessing(chatId: string): Promise<boolean>;
  /** Reads the latest persisted message/part signature to detect a turn producing no progress. */
  latestActivity(chatId: string): Promise<{ key: string; kind: string | null }>;
  /** Host atomically checks ownership and idleness before closing. */
  closeIdleTerminal(sessionId: string, sessionName: string): Promise<void>;
}

/** Defines removable timers so each wait releases its resources after either completion or timeout. */
export interface Clock {
  /** Reads the host-backed wall clock used in persisted status records. */
  now(): number;
  /** Schedules one callback and returns its exact cancellation function. */
  schedule(callback: () => void, milliseconds: number): () => void;
  /** Yields while native admission or acknowledged cancellation is still in progress. */
  delay(milliseconds: number): Promise<void>;
}

/** Correlates cancellation and completion with one immutable turn number. */
interface Execution {
  agentId: string;
  runNumber: number;
  settled: boolean;
  failure: unknown | null;
  done: Promise<Agent>;
  /** Resolves `done` immediately when the watchdog force-settles a hung turn. */
  forceResolve: (agent: Agent) => void;
}

/** Retains only live wait subscriptions, each tied to the turns observed when the wait began. */
interface Waiter {
  targets: Map<string, number>;
  observed: Map<string, AgentSummary>;
  resolve: (result: WaitResult) => void;
  reject: (error: unknown) => void;
  cancelTimer: () => void;
}

/** Runs one space's child conversations independently of tool invocation and UI lifetimes. */
export class AgentManager {
  private initialization: Promise<void> | null = null;
  private readonly agents = new Map<string, Agent>();
  private readonly executions = new Map<string, Execution>();
  private readonly commands = new Set<string>();
  private readonly waiters = new Set<Waiter>();
  private pendingStarts = 0;
  private readonly unobserved = new Set<string>();
  private limit = MAX_ACTIVE_AGENTS;
  private settings: AgentSettings = { ...DEFAULT_SETTINGS };
  private settingsWrites: Promise<void> = Promise.resolve();
  private readonly creatingChildren = new Map<string, number>();

  /** Binds durable storage, native Chat operations, clocks and explicit background diagnostics. */
  constructor(
    private readonly repository: AgentRepository,
    private readonly chat: ChatPort,
    private readonly clock: Clock,
    private readonly reportError: (error: unknown) => void,
  ) {}

  /** Loads records once and truthfully marks observations lost through a runtime restart. */
  private ready(): Promise<void> {
    if (this.initialization === null) this.initialization = this.initialize();
    return this.initialization;
  }

  /** Preserves history while exposing lost ownership instead of claiming that a native turn finished. */
  private async initialize(): Promise<void> {
    this.limit = concurrencyLimit(await this.repository.loadLimit());
    this.settings = parseSettings(await this.repository.loadSettings());
    for (const saved of await this.repository.load()) {
      if (this.agents.has(saved.id)) throw new Error("Duplicate subagent identity");
      const agent: Agent = isActive(saved.status)
        ? { ...saved, status: "interrupted", updatedAt: this.clock.now(), error: "Plugin runtime restarted; the previous turn's observation was lost. Native execution may still be active." }
        : saved;
      this.agents.set(agent.id, agent);
      if (isActive(saved.status) || saved.status === "interrupted") this.unobserved.add(saved.chatId);
      if (agent !== saved) await this.repository.save(agent);
    }
  }

  /** Reports space-wide occupancy, including starts reserved before native creation. */
  async capacity(): Promise<Capacity> {
    await this.ready();
    await this.refreshUnobserved();
    const active = this.activeCount();
    return { limit: this.limit, active, available: Math.max(0, this.limit - active) };
  }

  /** Counts live observations, in-flight admissions, and still-running turns from a previous runtime. */
  private activeCount(): number {
    return [...this.executions.values()].filter(execution => !execution.settled).length + this.pendingStarts + this.unobserved.size;
  }

  /** Releases a recovered reservation only after the host reports its conversation idle. */
  private async refreshUnobserved(): Promise<void> {
    for (const chatId of [...this.unobserved]) if (!await this.chat.isProcessing(chatId)) this.unobserved.delete(chatId);
  }

  /** Serializes settings changes and applies each only after its durable write succeeds. */
  async setLimit(value: unknown): Promise<Capacity> {
    const limit = concurrencyLimit(value);
    await this.ready();
    const write = this.settingsWrites.then(async () => { await this.repository.saveLimit(limit); this.limit = limit; });
    this.settingsWrites = write.catch(() => {});
    await write;
    return this.capacity();
  }

  /** Returns the durable behavior preferences used by tools and UI. */
  async getSettings(): Promise<AgentSettings> { await this.ready(); return { ...this.settings }; }

  /** Serializes preference writes with the concurrency setting. */
  async setSettings(value: unknown): Promise<AgentSettings> {
    const settings = parseSettings(value);
    await this.ready();
    const write = this.settingsWrites.then(async () => { await this.repository.saveSettings(settings); this.settings = settings; });
    this.settingsWrites = write.catch(() => {});
    await write;
    return { ...settings };
  }

  /** Dispatches the same explicit operations for model tools and composer controls. */
  async request(request: Request): Promise<Response> {
    await this.ready();
    requireText(request.parentChatId, "parentChatId");
    if (request.action !== "spawn" || this.agents.has(request.parentChatId)) await this.refreshMembership();
    switch (request.action) {
      case "spawn": return this.spawn(request);
      case "list": return this.list(request.parentChatId);
      case "wait": return this.waitWithReceipts(request.parentChatId, request.agentIds, request.timeoutMs);
      case "send": return this.command(request.parentChatId, request.agentId, () => this.sendInput(request));
      case "close": return this.command(request.parentChatId, request.agentId, () => this.close(request.parentChatId, request.agentId));
      case "close_if_completed": return this.command(request.parentChatId, request.agentId, () => this.closeIfCompleted(request.parentChatId, request.agentId));
      case "release_idle_terminals": return this.command(request.parentChatId, request.agentId, () => this.releaseIdleTerminals(request.parentChatId, request.agentId));
      default: throw new Error("Unknown subagent operation");
    }
  }

  /** Reconciles native moves and deletions before authorizing task controls. */
  private async refreshMembership(): Promise<void> {
    const before = new Map(this.agents);
    const records = await this.repository.load();
    for (const record of records) {
      const prior = before.get(record.id);
      before.delete(record.id);
      if (this.agents.get(record.id) !== prior) continue;
      if (!prior) this.agents.set(record.id, record);
      else if (record.parentChatId !== prior.parentChatId) this.agents.set(record.id, { ...prior, parentChatId: record.parentChatId });
    }
    for (const [id, prior] of before) {
      if (this.agents.get(id) !== prior) continue;
      this.agents.delete(id);
      this.unobserved.delete(id);
      const execution = this.executions.get(id);
      if (execution && !execution.settled) this.failWaiters(execution, new Error("Subagent no longer belongs to its parent"));
    }
  }

  /** Rejects foreign IDs before any wait, cancellation or conversation mutation. */
  private owned(parentChatId: string, agentId: string): Agent {
    requireText(agentId, "agentId");
    const agent = this.agents.get(agentId);
    if (agent === undefined || agent.parentChatId !== parentChatId) throw new Error("Subagent does not belong to this conversation: " + agentId);
    return agent;
  }

  /** Returns one exact current agent; a disappeared record is an internal state error. */
  private current(agentId: string): Agent {
    const agent = this.agents.get(agentId);
    if (agent === undefined) throw new Error("Missing managed subagent: " + agentId);
    return agent;
  }

  /** Publishes immutable snapshots; persistence failures remain failures of the originating operation. */
  private async save(agent: Agent): Promise<void> {
    await this.repository.save(agent);
    this.agents.set(agent.id, agent);
    if (isActive(agent.status)) this.publish(agent);
  }

  /** Lists both active and retained finished children of the selected parent. */
  private list(parentChatId: string): ParentSnapshot {
    return { schemaVersion: 1, agents: [...this.agents.values()].filter(agent => agent.parentChatId === parentChatId) };
  }

  /** Reserves creation capacity and protects active parent controls without locking retained closed conversations. */
  private async spawn(request: Extract<Request, { action: "spawn" }>): Promise<AgentSummary> {
    requireText(request.task, "task");
    requireText(request.name, "name");
    if (request.participantId !== null) requireText(request.participantId, "participantId");
    await this.reserveStart();
    const managedParent = this.agents.get(request.parentChatId);
    if (managedParent !== undefined && !this.settings.allowNested) {
      this.pendingStarts--;
      throw new Error("Nested subagents are disabled in subagent settings");
    }
    if (managedParent !== undefined && (managedParent.status === "closing" || managedParent.recoveryFence === true || this.commands.has(managedParent.id))) {
      this.pendingStarts--;
      throw new Error("The parent subagent is closing or has a control operation in progress");
    }
    const creating = this.creatingChildren.get(request.parentChatId);
    this.creatingChildren.set(request.parentChatId, creating === undefined ? 1 : creating + 1);
    try {
      const chatId = requireText(await this.chat.create(request.parentChatId), "created chatId");
      if (this.agents.has(chatId) || chatId === request.parentChatId) throw new Error("Native creation returned a reused conversation identity");
      const now = this.clock.now();
      const agent: Agent = {
        schemaVersion: 1, id: chatId, chatId, parentChatId: request.parentChatId,
        name: request.name, task: request.task, participantId: request.participantId,
        status: "running", runNumber: 1, lastInput: request.task,
        createdAt: now, updatedAt: now, error: null, result: null,
      };
      await this.save(agent);
      this.launch(agent);
      return agent;
    } finally {
      this.pendingStarts--;
      const count = this.creatingChildren.get(request.parentChatId);
      if (count === undefined) throw new Error("Missing child creation reservation");
      if (count === 1) this.creatingChildren.delete(request.parentChatId);
      else this.creatingChildren.set(request.parentChatId, count - 1);
    }
  }

  /** Reserves global capacity for both creation and follow-up sends before their first await. */
  private async reserveStart(): Promise<void> {
    await this.refreshUnobserved();
    if (this.activeCount() >= this.limit) throw new Error("Subagent concurrency limit reached (" + this.limit + "); wait for a running agent to finish before starting another");
    this.pendingStarts++;
  }

  /** Prevents competing interrupt and close requests from scheduling overlapping turns. */
  private async command<T>(parentChatId: string, agentId: string, operation: () => Promise<T>): Promise<T> {
    this.owned(parentChatId, agentId);
    if (this.commands.has(agentId)) throw new Error("Another control operation is still in progress for this subagent");
    this.commands.add(agentId);
    try { return await operation(); }
    finally { this.commands.delete(agentId); }
  }

  /** Starts generation without holding the caller's tool or composer action open. */
  private launch(agent: Agent): void {
    let resolveDone!: (agent: Agent) => void;
    let rejectDone!: (error: unknown) => void;
    const done = new Promise<Agent>((resolve, reject) => { resolveDone = resolve; rejectDone = reject; });
    const execution: Execution = {
      agentId: agent.id, runNumber: agent.runNumber, settled: false, failure: null, done,
      forceResolve: (finished) => { resolveDone(finished); rejectDone = () => {}; },
    };
    this.executions.set(agent.id, execution);
    void this.execute(execution).then(resolveDone, rejectDone);
    void done.catch(error => {
      this.failWaiters(execution, error);
      this.reportError(error);
    });
  }

  /**
   * Awaits the original native send under an inactivity watchdog.
   * A turn that stops producing persisted parts is first cancelled through native Chat; if the
   * native send still refuses to settle within the grace period, it is forced to `failed` so
   * capacity, waiters and close/send commands are never held hostage by a hung turn.
   */
  private async execute(execution: Execution): Promise<Agent> {
    const agent = this.current(execution.agentId);
    const request: Chat.SendRequest = {
      kind: "submit", chatId: agent.chatId, runtime: "main", notifyReply: false,
      input: { text: agent.lastInput, attachments: [], replyToMessageTimestamp: null },
      turn: agent.participantId === null ? { kind: "execute" } : { kind: "execute", participantId: agent.participantId },
    };
    const cancelWatchdog = this.startWatchdog(execution, message => {
      void this.forceSettle(execution, message).catch(error => this.reportError(error));
    });
    try {
      let receipt;
      try {
        receipt = await this.chat.send(request);
      } catch (error) {
        if (execution.settled) return this.current(execution.agentId);
        return await this.finishFailure(execution, errorText(error));
      }
      if (execution.settled) return this.current(execution.agentId);
      if (receipt.chatId !== agent.chatId) return await this.finishFailure(execution, "Native completion names a different conversation");
      const outcome = { ...receipt.outcome };
      let status: Agent["status"];
      let error: string | null = null;
      switch (outcome.type) {
        case "committed": case "not_persisted":
          if (outcome.status !== "completed" && outcome.status !== "cancelled") return await this.finishFailure(execution, "Native completion has an invalid status");
          status = outcome.status;
          break;
        case "blocked": status = "failed"; error = outcome.message === undefined ? "The chat input hook blocked this task" : outcome.message; break;
        case "consumed": status = "failed"; error = "A chat input hook consumed this turn; its later execution is not owned by this subagent"; break;
        default: return await this.finishFailure(execution, "Native completion has an invalid outcome");
      }
      const result = { response: receipt.aiResponse === undefined ? null : receipt.aiResponse, outcome };
      let evidence: Agent["diagnostics"];
      if (outcome.type === "committed" && outcome.assistant) {
        const { messageTimestamp, variantIndex } = outcome.assistant;
        try { evidence = diagnostics((await this.chat.revision(agent.chatId, messageTimestamp, variantIndex)).parts); }
        catch (failure) { this.reportError(failure); }
      }
      if (execution.settled) return this.current(execution.agentId);
      const current = this.current(execution.agentId);
      if (current.runNumber !== execution.runNumber) throw new Error("Subagent turn identity changed during execution");
      const finished: Agent = {
        ...current, status: current.status === "closing" ? "closed" : status,
        updatedAt: this.clock.now(), error, result,
      };
      if (evidence) finished.diagnostics = evidence;
      await this.save(finished);
      this.publish(finished);
      return finished;
    } finally {
      execution.settled = true;
      cancelWatchdog();
    }
  }

  /**
   * Polls persisted activity on a removable timer. Live tool calls get a wider budget than
   * model generation, so a long compile/test command is never mistaken for a stalled stream.
   * Activity identity covers timestamp, part count, part id, kind and content length, so both
   * new parts and incremental thinking/text growth refresh the deadline.
   */
  private startWatchdog(execution: Execution, onExpired: (message: string) => void): () => void {
    const chatId = execution.agentId;
    let lastKey: string | null = null;
    let lastProgressAt = this.clock.now();
    let budgetMs = MODEL_IDLE_TIMEOUT_MS;
    let cancelSentAt: number | null = null;
    let disposed = false;
    let runningCheck = false;
    let cancelTimer: () => void = () => {};
    const tick = () => {
      if (disposed || execution.settled) return;
      cancelTimer = this.clock.schedule(() => {
        if (disposed || execution.settled || runningCheck) return;
        runningCheck = true;
        void (async () => {
          try {
            const activity = await this.chat.latestActivity(chatId);
            if (disposed || execution.settled) return;
            const now = this.clock.now();
            if (activity.key !== lastKey) {
              lastKey = activity.key;
              lastProgressAt = now;
              budgetMs = activity.kind === "tool_call" ? TOOL_IDLE_TIMEOUT_MS : MODEL_IDLE_TIMEOUT_MS;
              return;
            }
            if (cancelSentAt !== null) {
              if (now - cancelSentAt >= CANCEL_SETTLE_GRACE_MS) {
                onExpired(`Subagent stalled: no new message output for ${Math.round((now - lastProgressAt) / 1000)}s and native cancellation did not finish within ${CANCEL_SETTLE_GRACE_MS / 1000}s`);
              }
              return;
            }
            if (now - lastProgressAt >= budgetMs) {
              cancelSentAt = now;
              this.requestWatchdogCancel(execution);
            }
          } catch (error) {
            this.reportError(error);
          } finally {
            runningCheck = false;
            tick();
          }
        })();
      }, WATCHDOG_INTERVAL_MS);
    };
    tick();
    return () => { disposed = true; cancelTimer(); };
  }

  /** Asks native Chat to cancel a stalled turn without blocking the watchdog timer. */
  private requestWatchdogCancel(execution: Execution): void {
    void Promise.resolve(this.chat.cancel(execution.agentId)).catch(error => this.reportError(error));
  }

  /** Force-settles a turn that ignored both stream timeouts and native cancellation. */
  private async forceSettle(execution: Execution, message: string): Promise<void> {
    if (execution.settled) return;
    execution.settled = true;
    const failed = await this.finishFailure(execution, message);
    execution.forceResolve(failed);
  }

  /** Restores visible output for a waited turn from its native revision after a restart. */
  private async waitWithReceipts(parentChatId: string, agentIds: string[], timeoutMs: number): Promise<WaitResult> {
    const result = await this.wait(parentChatId, agentIds, timeoutMs);
    const agents = await Promise.all(result.agents.map(async agent => {
      const receipt = agent.result;
      if (receipt?.response !== null || receipt.outcome.type !== "committed" || !receipt.outcome.assistant) return agent;
      const { messageTimestamp, variantIndex } = receipt.outcome.assistant;
      const message = await this.chat.revision(agent.chatId, messageTimestamp, variantIndex);
      return { ...agent, result: { ...receipt, response: message.content } };
    }));
    return { ...result, agents };
  }

  /** Persists an actual observation failure without inventing a successful native receipt. */
  private async finishFailure(execution: Execution, error: string): Promise<Agent> {
    const current = this.current(execution.agentId);
    const failed: Agent = { ...current, status: "failed", updatedAt: this.clock.now(), error, result: null };
    await this.save(failed);
    this.publish(failed);
    return failed;
  }

  /** Waits for cancellation admission or settlement of this same turn; bounded so hung native cancels never lock a task. */
  private async cancelExecution(execution: Execution): Promise<void> {
    const startedAt = this.clock.now();
    while (!execution.settled) {
      const acknowledgement = await this.withTimeout(
        Promise.resolve(this.chat.cancel(execution.agentId)),
        CLOSE_IDLE_TIMEOUT_MS,
        "Subagent cancellation acknowledgement timed out",
      );
      if (acknowledgement.chatId !== execution.agentId || typeof acknowledgement.cancelRequested !== "boolean") throw new Error("Invalid native cancellation acknowledgement");
      if (acknowledgement.cancelRequested) break;
      if (this.clock.now() - startedAt >= CLOSE_IDLE_TIMEOUT_MS) break;
      await this.clock.delay(50);
    }
    if (execution.settled) return;
    try {
      await this.withTimeout(execution.done, CANCEL_SETTLE_GRACE_MS, "Subagent cancellation did not finish within the grace period");
    } catch (error) {
      await this.forceSettle(execution, errorText(error));
    }
  }

  /** Interrupts only the owned turn, then creates one new turn after its genuine finalization. */
  private async sendInput(request: Extract<Request, { action: "send" }>): Promise<AgentSummary> {
    requireText(request.message, "message");
    if (typeof request.interrupt !== "boolean") throw new Error("interrupt must be boolean");
    const current = this.owned(request.parentChatId, request.agentId);
    if (current.status === "closed" || current.status === "closing") throw new Error("Subagent is closed or closing");
    const execution = this.executions.get(current.id);
    if (execution !== undefined && !execution.settled) {
      if (!request.interrupt) throw new Error("Subagent is running; set interrupt=true to replace its current turn");
      await this.cancelExecution(execution);
    }
    await this.reserveStart();
    try {
      if (await this.chat.isProcessing(current.chatId)) throw new Error("The native conversation still has an active execution; a new turn cannot start");
      const latest = this.current(current.id);
      const next: Agent = { ...latest, status: "running", runNumber: latest.runNumber + 1, lastInput: request.message,
        updatedAt: this.clock.now(), result: null, error: null };
      delete next.diagnostics;
      await this.save(next);
      this.launch(next);
      return next;
    } finally { this.pendingStarts--; }
  }

  /** Release only observed foreground sessions from a finished, idle child. */
  private async releaseIdleTerminals(parentChatId: string, agentId: string): Promise<TerminalCleanupResult> {
    const agent = this.owned(parentChatId, agentId);
    if (agent.status !== "completed" && agent.status !== "closed") throw new Error("Subagent is not completed");
    const execution = this.executions.get(agentId);
    if (execution !== undefined && !execution.settled) throw new Error("Subagent execution is still settling");
    if (await this.chat.isProcessing(agent.chatId)) throw new Error("Native conversation is still processing");
    const closed: string[] = [], retained: string[] = [];
    const outcome = agent.result?.outcome;
    if (outcome?.type !== "committed" || !outcome.assistant) return { closed, retained };
    const { messageTimestamp, variantIndex } = outcome.assistant;
    const message = await this.chat.revision(agent.chatId, messageTimestamp, variantIndex);
    for (const session of ownedForegroundTerminals(agent.chatId, message.parts)) {
      try { await this.chat.closeIdleTerminal(session.sessionId, session.sessionName); closed.push(session.sessionId); }
      catch { retained.push(session.sessionId); }
    }
    return {closed, retained};
  }

  /** Fences a finished agent without cancelling an active turn or descendant. */
  private async closeIfCompleted(parentChatId: string, agentId: string): Promise<AgentSummary> {
    const agent = this.owned(parentChatId, agentId);
    if (agent.status !== "completed" && agent.status !== "closed") throw new Error("Subagent is not completed");
    if (this.creatingChildren.has(agent.chatId) || [...this.agents.values()].some(child => child.parentChatId === agent.chatId)) throw new Error("Subagent has retained children");
    const execution = this.executions.get(agentId);
    if (execution !== undefined && !execution.settled) throw new Error("Subagent execution is still settling");
    if (await this.chat.isProcessing(agent.chatId)) throw new Error("Native conversation is still processing");
    if (agent.status === "closed" && agent.recoveryFence === true) return agent;
    const closed: Agent = { ...this.current(agentId), status: "closed", recoveryFence: true, updatedAt: this.clock.now() };
    await this.save(closed); this.publish(closed); return closed;
  }

  /** Cancels the owned execution before closing the task while retaining its conversation and history. */
  private async close(parentChatId: string, agentId: string): Promise<AgentSummary> {
    const agent = this.owned(parentChatId, agentId);
    if (agent.status === "closed") return agent;
    if (this.creatingChildren.has(agent.chatId)) throw new Error("A child creation is still in progress; wait for its creation acknowledgement before closing the parent");
    const children = [...this.agents.values()].filter(child => child.parentChatId === agent.chatId && child.status !== "closed");
    for (const child of children) await this.command(child.parentChatId, child.id, () => this.close(child.parentChatId, child.id));
    const execution = this.executions.get(agentId);
    if (execution !== undefined && !execution.settled) {
      await this.save({ ...this.current(agentId), status: "closing", updatedAt: this.clock.now() });
      await this.cancelExecution(execution);
    }
    // A runtime restart loses the observation; bound idle polling so a stuck isProcessing flag cannot block close forever.
    const idleDeadline = this.clock.now() + CLOSE_IDLE_TIMEOUT_MS;
    if (await this.chat.isProcessing(agent.chatId)) {
      const acknowledgement = await this.chat.cancel(agent.chatId);
      if (acknowledgement.chatId !== agent.chatId || !acknowledgement.cancelRequested) throw new Error("The active native conversation could not be cancelled by this package");
      while (await this.chat.isProcessing(agent.chatId)) {
        if (this.clock.now() >= idleDeadline) break;
        await this.clock.delay(100);
      }
    }
    const executionNow = this.executions.get(agentId);
    if (executionNow !== undefined && !executionNow.settled) {
      await this.forceSettle(executionNow, "Closed by user before native execution finished settling");
    }
    const closed: Agent = { ...this.current(agentId), status: "closed", updatedAt: this.clock.now() };
    await this.save(closed);
    this.publish(closed);
    return closed;
  }

  /** Bounds a single host read/poll step with a removable timer so hung promises cannot hold command locks. */
  private withTimeout<T>(work: Promise<T>, milliseconds: number, message: string): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const cancelTimer = this.clock.schedule(() => reject(new Error(message)), milliseconds);
      work.then(
        value => { cancelTimer(); resolve(value); },
        error => { cancelTimer(); reject(error); },
      );
    });
  }

  /** Subscribes to the exact current turns and removes every listener and timer when this wait ends. */
  private wait(parentChatId: string, agentIds: string[], timeoutMs: number): Promise<WaitResult> {
    if (!Array.isArray(agentIds) || agentIds.length < 1 || agentIds.length > 16 || new Set(agentIds).size !== agentIds.length) throw new Error("agent_ids must contain 1..16 unique identities");
    if (!Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 30_000) throw new Error("timeout_ms must be an integer from 1 to 30000");
    const agents = agentIds.map(id => this.owned(parentChatId, id));
    for (const agent of agents) {
      const execution = this.executions.get(agent.id);
      if (execution !== undefined && execution.runNumber === agent.runNumber && execution.failure !== null) return Promise.reject(execution.failure);
    }
    if (agents.some(agent => !isActive(agent.status))) return Promise.resolve({ timed_out: false, agents });
    return new Promise<WaitResult>((resolve, reject) => {
      const waiter: Waiter = {
        targets: new Map(agents.map(agent => [agent.id, agent.runNumber])),
        observed: new Map(agents.map(agent => [agent.id, agent])),
        resolve, reject, cancelTimer: () => {},
      };
      waiter.cancelTimer = this.clock.schedule(() => this.finishWait(waiter, true), timeoutMs);
      this.waiters.add(waiter);
    });
  }

  /** Completes a wait with only its captured turns, even if another command already started a later turn. */
  private finishWait(waiter: Waiter, timedOut: boolean): void {
    waiter.cancelTimer();
    this.waiters.delete(waiter);
    waiter.resolve({ timed_out: timedOut, agents: [...waiter.observed.values()] });
  }

  /** Sends settled snapshots to matching turns without waking waits for unrelated or newer work. */
  private publish(agent: Agent): void {
    for (const waiter of [...this.waiters]) {
      if (waiter.targets.get(agent.id) !== agent.runNumber) continue;
      waiter.observed.set(agent.id, agent);
      if (!isActive(agent.status)) this.finishWait(waiter, false);
    }
  }

  /** Propagates infrastructure failures to live callers rather than allowing a false timeout or completion. */
  private failWaiters(execution: Execution, error: unknown): void {
    execution.failure = error;
    for (const waiter of [...this.waiters]) {
      if (waiter.targets.get(execution.agentId) !== execution.runNumber) continue;
      waiter.cancelTimer();
      this.waiters.delete(waiter);
      waiter.reject(error);
    }
  }
}
