import type { Card } from "./model";
import { defaultFrameTransform } from "./drafts";
import { imageBytes, saveAvatar } from "./image-source";
import { base64Bytes } from "./png-card";

// Only the relative resource URI belongs to the card. Export paths are local to the current device.
export const avatarFrames = Object.entries({
  moon: "frameMoon", sakura: "frameSakura", koi: "frameKoi", forest: "frameForest", pulse: "framePulse",
} as const).map(([id, label]) => ({
  id, label, uri: `resources/frames/${id}.webp`,
  /** Resolves this frame through the installed package on the current device. */
  open: () => ToolPkg.readResource(`avatar_frame_${id}`, `${id}.webp`),
}));

/** Returns the editable portrait behind the saved composite until the user replaces it. */
export function avatarSource(saved: Card["userAvatar"] | undefined, uri = saved?.avatarUri ?? null): string | null {
  return saved?.avatarFrameUri && uri === saved.avatarUri ? saved.avatarSourceUri : uri;
}

/** Uses a fresh instance per edit so closing it releases every decoded frame and buffer. */
async function composeAvatar(source: string | null, frameUri: string, transform: Card["avatarFrameTransform"]): Promise<string> {
  // Keep the encoder's copy separate from a preview that may still be exporting the same portrait.
  const uri = source ?? await ToolPkg.readResource("character_default_avatar", "operit-avatar.png", true);
  const preset = avatarFrames.find(frame => frame.uri === frameUri);
  const [photo, frame] = await Promise.all([
    imageBytes(uri), preset ? preset.open().then(imageBytes) : imageBytes(frameUri),
  ]);
  const base = base64Bytes(photo), border = base64Bytes(frame);
  const wasm = await ToolPkg.wasm.open("avatar");
  try {
    const offset = Number(wasm.call("allocate", [{ type: "i32", value: base.length + border.length }]));
    wasm.writeMemory(offset, base);
    wasm.writeMemory(offset + base.length, border);
    const { scale, offsetX, offsetY } = transform;
    const size = Number(wasm.call("compose", [base.length, scale, offsetX, offsetY].map(value => ({ type: "i32" as const, value }))));
    if (!size) throw new Error("头像框合成失败");
    const bytes = wasm.readMemory(Number(wasm.call("output")), size);
    const chunks: string[] = [];
    for (let i = 0; i < size; i += 8192) chunks.push(String.fromCharCode(...bytes.subarray(i, i + 8192)));
    return saveAvatar(chunks.join(""));
  } finally { wasm.close(); }
}

/** Publishes one ordinary image URI and retains the exact inputs for further edits. */
export async function prepareAvatar(draft: Card | Card["userAvatar"], saved?: Card["userAvatar"]): Promise<void> {
  const source = avatarSource(saved, draft.avatarUri);
  if (draft.avatarFrameUri && !source && !("userAvatar" in draft)) throw new Error("请先选择用户头像再添加头像框");
  draft.avatarSourceUri = draft.avatarFrameUri ? source : null;
  if (!draft.avatarFrameUri || avatarFrames.some(frame => frame.uri === draft.avatarFrameUri))
    draft.avatarFrameTransform = { ...defaultFrameTransform };
  const transform = draft.avatarFrameTransform, previous = saved?.avatarFrameTransform;
  if (saved && draft.avatarUri === saved.avatarUri && draft.avatarFrameUri === saved.avatarFrameUri
    && previous && transform.scale === previous.scale && transform.offsetX === previous.offsetX && transform.offsetY === previous.offsetY) return;
  draft.avatarUri = draft.avatarFrameUri ? await composeAvatar(source, draft.avatarFrameUri, transform) : source;
}
