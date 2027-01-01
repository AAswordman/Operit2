import { satinControls, satinSlider } from "../ui-satin.js";
import type { ComposeDslContext, ComposeNode } from "../../../../../types/v201/compose-dsl";
import { callAdmin } from "../admin.js";
import type { Mode, ModeEntry } from "../mode.js";
import type { Settings } from "../api.js";
import { emotionNames, format, list, text } from "../lang.js";

type Tab = "chatMode" | "stickers" | "selfie";
const delays = {
  "merge-delay": { min: 500, max: 10000, step: 500, tick: 1000, title: "mergeSending" },
  "typing-delay": { min: 200, max: 1000, step: 50, tick: 100, title: "typingSpeed" },
} as const;
type DelayKey = keyof typeof delays;
interface Editor {
  target: ModeEntry;
  mode: Mode;
  invalidDelays: Partial<Record<DelayKey, string>>;
  tab: Tab;
  category: string;
  imageUrl: string;
  previews: Record<string, string[]>;
}
interface View { entries: ModeEntry[] | null; editor: Editor | null; busy: boolean; error: string }
const icons = { card: "Face", group: "Groups", model: "ChatBubbleOutline" };

/** Lists Waifu roles independently of the active chat and edits one selection at a time. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const [view, setView] = ctx.useState<View>("waifu-roles", { entries: null, editor: null, busy: false, error: "" });
  const live = ctx.useRef("waifu-roles-live", view);
  live.current = view;
  const { UI } = ctx, colors = ctx.MaterialTheme.colorScheme;
  const { section, note, field, tile, toggle, action, rowStyle, badge, segmented, divider, outline, surface } = satinControls(ctx, !view.busy);

  /** Keeps successive field events on the same live draft between renders. */
  function patch(changes: Partial<View>): void {
    live.current = { ...live.current, ...changes };
    setView(live.current);
  }
  /** Keeps the target stable during reads, file selection and writes. */
  async function run(work: () => Promise<void>): Promise<void> {
    if (live.current.busy) return;
    patch({ busy: true, error: "" });
    try { await work(); }
    catch (failure) { patch({ error: failure instanceof Error ? failure.message : String(failure) }); }
    finally { patch({ busy: false }); }
  }
  /** Loads the picker without changing the character plugin's active selection. */
  function load(): Promise<void> {
    return run(async () => patch({ entries: await callAdmin({ action: "mode.list" }) }));
  }
  /** Opens an isolated copy for the requested card, group or model. */
  function open(target: ModeEntry): Promise<void> {
    return run(async () => {
      const mode = await callAdmin({ action: "mode.read", selection: target.selection });
      patch({ editor: { target, mode, invalidDelays: {}, tab: "chatMode", category: "happy", imageUrl: "", previews: {} } });
    });
  }
  /** Updates the matching row with the saved switch and reply mode. */
  function saved(selection: string, mode: Mode): void {
    patch({ entries: live.current.entries!.map(item => item.selection === selection ? { ...item, enabled: mode.enabled, replyMode: mode.replyMode } : item), editor: null });
  }
  /** Uses the character plugin's display avatar when one is assigned. */
  function avatar(target: ModeEntry): ComposeNode {
    return target.avatarUri ? UI.Image({ uri: target.avatarUri, width: 28, height: 28, contentScale: "crop",
      modifier: ctx.Modifier.clip({ cornerRadius: 14 }), contentDescription: target.name }) : badge(icons[target.kind], 28);
  }
  /** Renders a settings entry with a separate immediate switch. */
  function role(target: ModeEntry): ComposeNode {
    const { selection, enabled } = target;
    const status = text(enabled ? target.replyMode : "disabled");
    return tile(`role-${selection}`, avatar(target), target.name, target.active ? `${text("current")} · ${status}` : status, [
      UI.IconButton({ key: `edit-${selection}`, icon: "Tune", width: 32, height: 32, tooltip: format("roleSettings", target.name),
        enabled: !view.busy, onClick: () => open(target) }),
      UI.Switch({ key: `switch-${selection}`, checked: enabled, enabled: !view.busy, width: 36, height: 24,
        onCheckedChange: value => run(async () => saved(selection, await callAdmin({ action: "mode.enable", selection, enabled: value }))) }),
    ], () => open(target), enabled);
  }
  const delayError = view.editor && invalidDelay(view.editor);
  const message = delayError ? format("delayRange", text(delayError.title), delayError.min, delayError.max) : view.error;
  const error = message ? [UI.Text({ text: message, color: colors.error, fontSize: 12, paddingBottom: 8 })] : [];
  const home: ComposeNode[] = view.editor ? [] : [...error];
  if (view.entries) {
    for (const kind of ["card", "group", "model"] as const) {
      const entries = view.entries.filter(entry => entry.kind === kind);
      if (entries.length) home.push(section(kind, text(kind === "card" ? "cards" : kind === "group" ? "groups" : "modelChat"), icons[kind], [], entries.map(role)));
    }
  } else if (!view.error) home.push(note(text("loading")));
  const layers = [UI.LazyColumn({ key: "roles", fillMaxSize: true, padding: 12 }, home)];
  if (view.editor) layers.push(editorDialog(view.editor));
  return UI.Box({ key: "role-settings", fillMaxSize: true, onLoad: load }, layers);

  /** Applies form changes locally until the editor's save action succeeds. */
  function update(changes: Partial<Mode>, settings: Partial<Settings> = {}): void {
    const editor = live.current.editor;
    if (!editor || live.current.busy) return;
    const mode = { ...editor.mode, ...changes, settings: { ...editor.mode.settings, ...settings } };
    patch({ editor: { ...editor, mode }, error: "" });
  }
  /** Keeps partial input visible without passing invalid numbers to the slider or storage. */
  function editDelay(key: DelayKey, input: string): void {
    const editor = live.current.editor;
    if (!editor || live.current.busy) return;
    const { min, max } = delays[key], value = Number(input);
    const invalidDelays = { ...editor.invalidDelays };
    let mode = editor.mode;
    if (/^[0-9]+$/.test(input) && value >= min && value <= max) {
      delete invalidDelays[key];
      mode = key === "merge-delay" ? { ...mode, mergeDelayMs: value }
        : { ...mode, settings: { ...mode.settings, charDelayMs: value } };
    } else invalidDelays[key] = input;
    patch({ editor: { ...editor, mode, invalidDelays }, error: "" });
  }
  /** Checks the live draft even when save follows the last keystroke in the same frame. */
  function invalidDelay(editor: Editor) {
    if (editor.mode.mergeSend && editor.invalidDelays["merge-delay"] !== undefined) return delays["merge-delay"];
    if (editor.invalidDelays["typing-delay"] !== undefined) return delays["typing-delay"];
    return null;
  }
  /** Closes the editor without publishing unsaved settings. */
  function close(): void {
    if (!live.current.busy) patch({ editor: null, error: "" });
  }
  /** Saves all three tabs together under the ID captured when opening the editor. */
  async function save(): Promise<void> {
    if (!live.current.editor || invalidDelay(live.current.editor)) return;
    return run(async () => {
      const { target: { selection }, mode } = live.current.editor!;
      saved(selection, await callAdmin({ action: "mode.set", selection, mode }));
    });
  }
  /** Resolves packaged images only when the sticker tab is first opened. */
  function selectTab(tab: Tab): void | Promise<void> {
    const editor = live.current.editor!;
    if (tab === "stickers" && editor.tab !== tab) return run(async () => {
      const previews = await callAdmin({ action: "emoji.previews", emojis: editor.mode.settings.emojis });
      patch({ editor: { ...editor, tab, previews } });
    });
    patch({ editor: { ...editor, tab } });
  }
  /** Matches the memory editor's fixed header, tabs, scrollable body and footer. */
  function editorDialog(editor: Editor): ComposeNode {
    const { target, tab, mode } = editor;
    const shape = { cornerRadius: 20 };
    const body = tab === "chatMode" ? chatForm(editor) : tab === "stickers" ? stickersForm(editor) : selfieForm(mode.settings);
    return UI.Dialog({ key: `editor-${target.selection}`, closeOnDismissRequest: false, onDismissRequest: close,
      containerColor: colors.surface.copy({ alpha: 0 }), properties: { fullscreen: true, usePlatformDefaultWidth: false, dismissOnClickOutside: false } },
      UI.Surface({ width: 560, height: 570, color: surface, shape, modifier: ctx.Modifier.padding(16, 20).border(1, outline, shape) },
        UI.Column({ fillMaxSize: true }, [
          UI.Row({ fillMaxWidth: true, paddingStart: 18, paddingEnd: 14, paddingTop: 13, paddingBottom: 11, verticalAlignment: "center", spacing: 10 }, [
            avatar(target), UI.Text({ text: format("roleSettings", target.name), weight: 1, fontSize: 15, fontWeight: "700", maxLines: 2, overflow: "ellipsis" }),
            UI.IconButton({ icon: "Close", tooltip: text("close"), width: 30, height: 30, enabled: !view.busy, onClick: close }),
          ]), divider(),
          UI.Box({ fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 10 },
            segmented<Tab>("tab", ["chatMode", "stickers", "selfie"], tab, text, selectTab)),
          UI.LazyColumn({ key: `form-${tab}`, weight: 1, fillMaxWidth: true, paddingHorizontal: 16, paddingVertical: 6 }, body),
          ...error, divider(),
          UI.Row({ fillMaxWidth: true, paddingHorizontal: 16, paddingTop: 10, paddingBottom: 12, horizontalArrangement: "end", spacing: 8 }, [
            UI.TextButton({ text: text("close"), enabled: !view.busy, onClick: close }),
            UI.Button({ key: "save-role", text: text("save"), enabled: !view.busy && !delayError, onClick: save }),
          ]),
        ])));
  }

  /** Selects how replies are split while keeping one shared set of chat options. */
  function chatForm({ mode, invalidDelays }: Editor): ComposeNode[] {
    const settings = mode.settings;
    /** Binds both input methods to the same role and delay scale. */
    function delay(key: DelayKey, label: string, value: number): ComposeNode {
      return satinSlider(ctx, key, label, value, delays[key], invalidDelays[key], !view.busy, input => editDelay(key, input));
    }
    return [
      section("waifu", text("waifuMode"), "Face", [], [
        toggle("waifu-enabled", text("enableWaifu"), mode.enabled, enabled => update({ enabled }), text("enableWaifuDescription"), "ChatBubbleOutline"),
        UI.Text({ text: text("replyMode"), fontSize: 12.2, fontWeight: "500", color: colors.onSurface }),
        segmented<Mode["replyMode"]>("reply-mode", ["sentence", "ai"], mode.replyMode, text, replyMode => update({ replyMode })),
        note(text("replyModeDescription")),
        toggle("remove-punctuation", text("removeTrailingPunctuation"), settings.removePunctuation, removePunctuation => update({}, { removePunctuation }), text("removePunctuationDescription"), "TextFields"),
      ]),
      section("merge", text("mergeSending"), "Forum", [], [
        toggle("merge-enabled", text("mergeConsecutive"), mode.mergeSend, mergeSend => update({ mergeSend }), text("mergeConsecutiveDescription"), "ChatBubbleOutline"),
        ...(mode.mergeSend ? [delay("merge-delay", format("mergeWait", mode.mergeDelayMs / 1000), mode.mergeDelayMs)] : []),
      ]),
      section("typing", text("typingSpeed"), "Speed", [], [
        UI.Row({ fillMaxWidth: true, verticalAlignment: "center", spacing: 8 }, [
          note(text("fast")), UI.Box({ weight: 1 }, delay("typing-delay", format("typingRate", Math.round(10000 / settings.charDelayMs) / 10),
            settings.charDelayMs)), note(text("slow")),
        ]), note(format("charDelayDetail", settings.charDelayMs)),
      ]),
      section("prompt", text("customPrompt"), "EditNote", [], [
        field("custom-prompt", text("additionalPromptLabel"), settings.customPrompt, customPrompt => update({}, { customPrompt }), 4),
        note(text("additionalPromptDescription")),
      ]),
      section("guide", text("modeGuide"), "Info", [], [note(text("modeGuideDescription"))]),
    ];
  }
  /** Keeps selfie appearance settings private to the selected role. */
  function selfieForm(settings: Settings): ComposeNode[] {
    return [section("selfie", text("selfie"), "PhotoCamera", [], [
      toggle("selfie-enabled", text("enableSelfie"), settings.enableSelfie, enableSelfie => update({}, { enableSelfie }), text("enableSelfieDescription"), "PhotoCamera"),
      ...(settings.enableSelfie ? [field("selfie-prompt", text("selfiePromptLabel"), settings.selfiePrompt, selfiePrompt => update({}, { selfiePrompt }), 4),
        note(text("selfiePromptDescription"))] : []),
    ])];
  }
  /** Edits the selected role's sticker categories and previews in the same draft. */
  function stickersForm(editor: Editor): ComposeNode[] {
    const { category, imageUrl, mode, target, previews } = editor;
    const { settings } = mode, emotions = emotionNames();
    const sources = settings.emojis[category] ?? [];
    /** Updates the category and its displayed images together. */
    function replace(images: string[], displayed: string[], url: string): void {
      const emojis = { ...settings.emojis };
      if (images.length) emojis[category] = images; else delete emojis[category];
      patch({ editor: { ...editor, mode: { ...mode, settings: { ...settings, emojis } }, imageUrl: url,
        previews: { ...previews, [category]: displayed } }, error: "" });
    }
    /** Imports picked image files into the plugin's image directory. */
    function importImages(): Promise<void> {
      return run(async () => {
        const picked = await ctx.openFilePicker({ picker: "image", allowMultiple: true, mimeTypes: ["image/*"] });
        if (picked.cancelled) return;
        const files = picked.files.map(file => {
          if (file.name === undefined) throw new Error(text("missingFileName"));
          return { path: file.path, name: file.name };
        });
        const paths = await callAdmin({ action: "emoji.import", files });
        replace([...sources, ...paths], [...(previews[category] ?? []), ...paths], imageUrl);
      });
    }
    /** Adds a validated remote URL to the current draft. */
    function addUrl(): void {
      const url = imageUrl.trim();
      if (!/^https?:\/\/[^\s<>]+$/u.test(url)) return patch({ error: text("invalidImageUrl") });
      replace([...sources, url], [...(previews[category] ?? []), url], "");
    }
    return [
      section("emotions", text("manageStickers"), "EmojiEmotions", [], [
        toggle("stickers-enabled", text("enableStickers"), settings.enableEmoticons, enableEmoticons => update({}, { enableEmoticons }), text("enableStickersDescription"), "Face"),
        note(format("stickersForTarget", target.name)),
        UI.FlowRow({ spacing: 6, runSpacing: 6, fillMaxWidth: true }, Object.entries(emotions).map(([key, title]) => {
          const selected = key === category;
          return UI.Row({ key, paddingVertical: 7, paddingHorizontal: 12, ...rowStyle(selected),
            ...(!view.busy ? { onClick: () => patch({ editor: { ...editor, category: key } }) } : {}) },
            UI.Text({ text: title, fontSize: 12, fontWeight: selected ? "600" : "500", color: selected ? colors.primary : colors.onSurfaceVariant }));
        })),
        note(format("availableEmotions", list(Object.keys(emotions).filter(key => settings.emojis[key] !== undefined).map(key => emotions[key])))),
      ]),
      section("library", format("categoryImageCount", emotions[category], sources.length), "PhotoLibrary", [], [
        field("image-url", text("imageUrlLabel"), imageUrl, value => patch({ editor: { ...editor, imageUrl: value } })),
        UI.FlowRow({ fillMaxWidth: true, spacing: 8, runSpacing: 6 }, [
          action(text("importFromDevice"), importImages), action(text("addImageUrl"), addUrl, imageUrl.trim() !== ""),
        ]),
        UI.FlowRow({ spacing: 8, runSpacing: 8, fillMaxWidth: true }, sources.map((_source, index) =>
          UI.Column({ padding: 5, spacing: 4, horizontalAlignment: "center", ...rowStyle(false) }, [
            UI.Image({ uri: previews[category][index], width: 76, height: 76, contentScale: "fit", contentDescription: format("emojiImageAlt", emotions[category], index + 1) }),
            UI.TextButton({ text: text("remove"), enabled: !view.busy, compact: true, contentColor: colors.error,
              onClick: () => replace(sources.filter((_, i) => i !== index), previews[category].filter((_, i) => i !== index), imageUrl) }),
          ]))),
      ]),
    ];
  }
}
