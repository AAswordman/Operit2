import type { Assistant } from './assistant';
import type { Collaboration } from './collaboration';
import type { DocumentInfo } from '../src/protocol';

export type SlideEdit = { slideIndex?: number; shapeId?: number };
export type Bytes = Uint8Array<ArrayBuffer>;
export interface Editor {
  share?(): Promise<Bytes | void>;
  mergeSlides?(base: Bytes, edited: Bytes, name: string, ai?: SlideEdit): Promise<void>;
  zoom?: DocumentZoom;
  selection(): Promise<string>;
  replaceSelection?(token: string, replacement: string): Promise<unknown>;
  read(section: string, offset: number): Promise<unknown>;
  edit(change: Record<string, unknown>, assertRevision: () => void): Promise<unknown>;
  script?(code: string, invoke: (operation: () => unknown) => unknown): Promise<unknown>;
  snapshot(): Promise<Bytes>;
}
export type Point = { x: number; y: number };
export type ZoomFocus = Point & { origin: Point; bounds: DOMRect };
export interface DocumentZoom {
  surface(): HTMLElement | null;
  get(): number;
  set(percent: number, focus?: ZoomFocus): void;
  fit(): void;
}
export type EditorOptions = {
  assistant: Assistant;
  collaboration?: Collaboration;
  root: HTMLElement;
  toolbar: HTMLElement;
  actions: HTMLElement;
  bytes: Bytes;
  info: DocumentInfo;
  chinese: boolean;
  changed: () => void;
  saveBytes: (bytes: Bytes) => Promise<void>;
};

export function pageText(value: string, offset: number, size = 9000) {
  const end = Math.min(value.length, offset + size);
  return { text: value.slice(offset, end), offset, nextOffset: end < value.length ? end : null };
}

export function base64(bytes: Uint8Array): string {
  let raw = '';
  for (let i = 0; i < bytes.length; i += 16384) raw += String.fromCharCode(...bytes.subarray(i, i + 16384));
  return btoa(raw);
}
