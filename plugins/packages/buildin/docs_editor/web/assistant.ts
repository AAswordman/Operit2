type Rect = Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>;

/** Keeps transient AI presence separate from human carets and document content. */
export class Assistant {
  author?: string;
  private frame = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private locate?: () => Rect[];
  private layer = document.createElement('div');
  private name = '';
  private jump?: () => void;
  private editor = document.querySelector<HTMLElement>('#editor')!;

  /** Tags only the synchronous transaction, never the time a script spends awaiting its next call. */
  run<T>(operation: () => T, name = 'AI'): T {
    const previous = this.author;
    this.author = name;
    try { return operation(); } finally { this.author = previous; }
  }

  /** Shows the latest change at the current zoom without focusing or selecting anything. */
  show(name: string, locate: () => Rect[], jump?: () => void) {
    this.jump = jump;
    this.name = name;
    this.locate = locate;
    this.layer.className = 'office-ai';
    if (!this.layer.isConnected) document.body.append(this.layer);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.clear(), 8000);
    this.refresh();
  }

  /** Redraws once after the editor has painted the new page layout. */
  refresh = () => {
    if (!this.locate || this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      if (!this.locate) return;
      const bounds = this.editor.getBoundingClientRect();
      const rects = this.locate().filter(r => r.top + r.height > bounds.top && r.top < bounds.bottom &&
        r.left + r.width > bounds.left && r.left < bounds.right);
      this.layer.style.clipPath = `inset(${bounds.top}px 0 0)`;
      this.layer.replaceChildren();
      if (!rects.length && this.jump) {
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = document.documentElement.lang === 'zh' ? '查看 AI 改动' : 'Show AI edit';
        button.addEventListener('pointerdown', event => event.preventDefault());
        button.addEventListener('click', this.jump);
        this.layer.append(button);
      }
      for (const [index, rect] of rects.entries()) {
        const mark = document.createElement('div');
        mark.className = 'office-ai-range';
        Object.assign(mark.style, { left: `${rect.left}px`, top: `${rect.top}px`, width: `${Math.max(2, rect.width)}px`, height: `${rect.height}px` });
        if (!index) {
          const label = document.createElement('span');
          label.textContent = this.name;
          if (rect.left >= 48) {
            label.style.right = '100%';
            label.style.maxWidth = `${Math.min(160, rect.left - 4)}px`;
            label.style.borderRadius = '4px 4px 0 4px';
          } else label.style.left = '0';
          if (rect.top - bounds.top < 18) label.style.bottom = '-18px';
          mark.append(label);
        }
        this.layer.append(mark);
      }
    });
  };

  /** Removes the overlay without changing the document revision. */
  clear() {
    clearTimeout(this.timer);
    this.locate = undefined;
    this.jump = undefined;
    this.layer.remove();
  }
}
