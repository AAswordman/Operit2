import type { Chat } from "../../../../types/v201/chat";
import { sentences } from "./speech.js";

export const WINDOW = "assistant";
export const ACCESS = "overlay-permission";
export const ROUTE = "toolpkg:com.operit.voice_assistant:ui:assistant";

type Phase = "idle" | "listening" | "recognizing" | "thinking" | "speaking" | "done" |
  "capturing" | "review" | "preparing" | "silent" | "noChat" | "noReply" | "stopping" | "error";

type Layout = "full" | "half" | "bubble";

type Screenshot = { path: string; size: number };

type TranscriptPart = { kind: Chat.MessagePartKind; content: string; toolName: string | null; failed: boolean };

/** Keeps recordings and the unapproved screenshot private to a single overlay. */
export class Assistant {
  private phase: Phase = "idle";
  private question = "";
  private parts: TranscriptPart[] = [];
  private detailsOpen = false;
  private answer = "";
  private utterances: string[] = [];
  private spoken = 0;
  private speechFailed = false;
  private error = "";
  private muted = false;
  private layout: Layout = "full";
  private resizing = false;
  private shot: Screenshot | null = null;
  private chatId = "";
  private playbackId = "";
  private generation = 0;
  private closed = false;

  /** Connects one visible screen to its own turn state. */
  constructor(private readonly publish: (state: ReturnType<Assistant["snapshot"]>) => void) {}

  /** Supplies the DSL image node with the current temporary VFS image. */
  snapshot() {
    return { phase: this.phase, question: this.question, answer: this.answer, parts: this.parts,
      generating: !!this.chatId, detailsOpen: this.detailsOpen, muted: this.muted,
      error: this.error, layout: this.layout, preview: this.shot ? this.shot.path : null };
  }

  /** Pushes phase changes without remounting the animated surface. */
  private display(phase: Phase): void {
    this.phase = phase;
    if (!this.closed) this.publish(this.snapshot());
  }

  /** Preserves a readable reply when speech synthesis itself fails. */
  private failed(reason: unknown): void {
    this.error = reason instanceof Error ? reason.message : String(reason);
    this.display("error");
  }

  /** Changes only the native bounds, keeping the microphone and current turn alive. */
  async resize(layout: Layout): Promise<void> {
    if (this.closed || this.resizing || this.phase === "capturing" || this.layout === layout) return;
    this.resizing = true;
    const previous = this.layout;
    const windows = ToolPkg.ui.floatingWindows;
    try {
      if (layout === "bubble") {
        // Replace the large controls before shrinking their native surface.
        this.layout = layout;
        this.display(this.phase);
        await windows.setBubble(WINDOW);
      } else if (layout === "half") await windows.setBottomHalf(WINDOW);
      else await windows.setFullscreen(WINDOW, true);
      this.layout = layout;
    } catch (error) {
      this.layout = previous;
      this.error = String(error);
    } finally {
      this.resizing = false;
      this.display(this.phase);
    }
  }

  /** Captures only on request, with the overlay removed from the compositor. */
  async capture(): Promise<void> {
    if (this.closed || this.shot || this.resizing ||
        !["idle", "done", "silent", "noChat", "noReply", "error"].includes(this.phase)) return;
    const windows = ToolPkg.ui.floatingWindows;
    this.error = "";
    this.display("capturing");
    let path = "";
    try {
      await windows.hide(WINDOW);
      try {
        if (!this.closed) path = await toolCall("capture_screenshot", {});
      } finally {
        if (!this.closed) await windows.show(WINDOW);
      }
      if (this.closed) return;
      const info = await Tools.Files.info(path);
      if (!info.exists || info.size <= 0) throw new Error("Screenshot unavailable");
      if (this.closed) return;
      this.shot = { path, size: info.size };
      path = "";
      this.clearTranscript();
      this.display("idle");
    } catch (error) { this.failed(error); }
    finally { if (path) await Tools.Files.deleteFile(path); }
  }

  /** Revokes preview access immediately and deletes the unsubmitted image. */
  async removeScreen(): Promise<void> {
    const shot = this.shot;
    if (!shot) return;
    this.shot = null;
    this.display(this.phase);
    const removed = await Tools.Files.deleteFile(shot.path);
    if (!removed.successful) throw new Error(removed.details);
  }

  /** Keeps the disclosure choice across revisions and window size changes for this turn. */
  toggleDetails(): void {
    this.detailsOpen = !this.detailsOpen;
    this.display(this.phase);
  }

  /** Drops the previous transcript and its speech cursor together. */
  private clearTranscript(): void {
    this.question = this.answer = "";
    this.parts = [];
    this.detailsOpen = false;
    this.utterances = [];
    this.spoken = 0;
    this.speechFailed = false;
  }

  /** Records a single utterance and waits for explicit approval of any screenshot. */
  private async listen(): Promise<void> {
    const generation = ++this.generation;
    this.error = "";
    this.clearTranscript();
    this.display("listening");
    try {
      const audio = await ToolPkg.ui.floatingWindows.record(WINDOW, { maxDurationMs: 20000, silenceMs: 950 });
      if (generation !== this.generation) return;
      if (!audio) return this.display("silent");
      this.display("recognizing");
      const { text } = await Tools.Stt.transcribe(audio);
      if (generation !== this.generation) return;
      this.question = text.trim();
      if (!this.question) return this.display("silent");
      if (this.shot) return this.display("review");
      await this.submit(generation);
    } catch (error) {
      if (generation === this.generation) this.failed(error);
    }
  }

  /** Retains a confirmed image in the chat's VFS storage once, just before dispatch. */
  private async attachment(shot: Screenshot): Promise<Chat.SendAttachment> {
    const directory = `${ToolPkg.getSpaceDataDir()}/screens`;
    const created = await Tools.Files.mkdir(directory, true);
    if (!created.successful) throw new Error(created.details);
    const fileName = shot.path.slice(shot.path.lastIndexOf("/") + 1);
    const path = `${directory}/${fileName}`;
    const copied = await Tools.Files.copy(shot.path, path);
    if (!copied.successful) throw new Error(copied.details);
    return { vfsPath: path, filePath: path, fileName, mimeType: "image/png", fileSize: shot.size, content: "" };
  }

  /** Advances only one utterance at a time while the stream keeps replacing the pending text. */
  private refreshReply(): void {
    if (this.muted) this.spoken = this.utterances.length;
    if (!this.playbackId && !this.speechFailed && this.spoken < this.utterances.length) {
      const text = this.utterances[this.spoken++];
      this.playbackId = `assistant-${this.generation}-${this.spoken}`;
      void this.speak(text, this.playbackId);
    }
    if (this.playbackId) this.display("speaking");
    else if (this.chatId) this.display("thinking");
    else this.display(this.speechFailed ? "error" : this.answer.trim() ? "done" : "noReply");
  }

  /** Keeps audio failures local so text and tools can finish streaming. */
  private async speak(text: string, playbackId: string): Promise<void> {
    try {
      await Tools.Tts.speak({ text, playbackId, interrupt: false, waitForCompletion: true });
    } catch (error) {
      if (this.playbackId !== playbackId) return;
      this.speechFailed = true;
      this.error = error instanceof Error ? error.message : String(error);
    }
    if (this.playbackId !== playbackId) return;
    this.playbackId = "";
    this.refreshReply();
  }

  /** Invalidates the playback callback before cancellation can resolve it. */
  private async silence(): Promise<void> {
    const playbackId = this.playbackId;
    this.playbackId = "";
    if (playbackId) await Tools.Tts.cancel(playbackId);
  }

  /** Sends a confirmed turn to the selected chat and narrates its response. */
  private async submit(generation: number): Promise<void> {
    this.display("preparing");
    let pending: Chat.SendAttachment | null = null;
    try {
      const { currentChatId } = await Tools.Chat.listChats({ limit: 1 });
      if (generation !== this.generation) return;
      if (!currentChatId) return this.display("noChat");
      if (this.shot) {
        pending = await this.attachment(this.shot);
        await this.removeScreen();
        if (generation !== this.generation) return;
      }
      this.chatId = currentChatId;
      this.display("thinking");
      const response = Tools.Chat.sendMessageStreaming({
        kind: "submit", chatId: this.chatId, runtime: "main", turn: { kind: "execute" }, notifyReply: false,
        input: { text: this.question, attachments: pending ? [pending] : [], replyToMessageTimestamp: null },
      });
      pending = null;
      const messages = new Map<number, TranscriptPart[]>();
      for await (const event of response) {
        if (generation !== this.generation) return;
        if (event.type === "part") {
          // Each snapshot replaces one whole message, including removed or revised blocks.
          messages.set(event.messageTimestamp, event.parts.map(part => ({
            kind: part.kind, toolName: part.toolName, failed: part.attributes.status === "error",
            content: part.kind === "tool_result" ? part.content.slice(0, 160) : part.content,
          })));
          this.parts = Array.from(messages.values()).flat();
          const answer = this.parts.filter(part => part.kind === "markdown").map(part => part.content).join("\n");
          if (answer !== this.answer) {
            this.answer = answer;
            this.utterances = sentences(answer, false);
          }
          this.refreshReply();
          continue;
        }
        this.chatId = "";
        const { outcome } = event.result;
        if (outcome.type === "blocked" && outcome.message) throw new Error(outcome.message);
        if ((outcome.type === "committed" || outcome.type === "not_persisted") && outcome.status === "completed") {
          this.utterances = sentences(this.answer, true);
          this.refreshReply();
        } else {
          await this.silence();
          if (generation === this.generation) this.display(outcome.type === "blocked" ? "noReply" : "idle");
        }
        return;
      }
      throw new Error("Chat stream ended without a receipt");
    } catch (error) {
      if (generation !== this.generation) return;
      this.chatId = "";
      await this.silence();
      if (generation === this.generation) this.failed(error);
    } finally {
      if (pending) await Tools.Files.deleteFile(pending.filePath);
    }
  }

  /** Invalidates pending STT and releases only the operation owned by this turn. */
  private async stop(): Promise<void> {
    ++this.generation;
    const phase = this.phase;
    this.display("stopping");
    if (phase === "listening") await ToolPkg.ui.floatingWindows.cancelRecording(WINDOW);
    const chatId = this.chatId;
    this.chatId = "";
    await Promise.all([this.silence(), chatId ? Tools.Chat.cancel(chatId) : undefined]);
  }

  /** Keeps the event channel free for finish, cancel and interrupt while a turn runs. */
  async primary(): Promise<void> {
    if (this.closed || ["stopping", "capturing", "preparing"].includes(this.phase)) return;
    try {
      if (this.phase === "review") {
        void this.submit(this.generation);
        return;
      }
      if (this.phase === "listening") {
        await ToolPkg.ui.floatingWindows.finishRecording(WINDOW);
        return;
      }
      if (this.phase === "thinking" || this.phase === "recognizing") {
        await this.stop();
        return this.display("idle");
      }
      if (this.phase === "speaking") await this.stop();
      if (!this.closed) void this.listen();
    } catch (error) { this.failed(error); }
  }

  /** Silences the current playback immediately and remembers the choice for this window. */
  async toggleAudio(): Promise<void> {
    if (this.closed || this.phase === "stopping") return;
    this.muted = !this.muted;
    if (!this.muted || !this.playbackId) return this.display(this.phase);
    const stopping = this.silence();
    this.refreshReply();
    await stopping;
  }

  /** Releases an unconfirmed capture even when cancelling the running turn fails. */
  async dispose(): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    try { await this.stop(); }
    finally { await this.removeScreen(); }
  }
}
