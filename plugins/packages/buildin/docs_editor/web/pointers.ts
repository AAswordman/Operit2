import type { Collaboration } from './collaboration';

type Point = { page: string; x: number; y: number };

/** Projects shared pointer coordinates onto the matching slide or PDF page at the viewer's own zoom. */
export function trackPointers(room: Collaboration, root: ShadowRoot, pages: () => [string, HTMLElement][]) {
  const { awareness } = room.provider;
  const labels = new Map<number, HTMLElement>();
  let next = 0;
  const style = document.createElement('style');
  style.textContent = `.office-pointer { position:absolute; z-index:99; pointer-events:none; padding:2px 6px;
    border-radius:0 6px 6px 6px; font:600 12px/16px system-ui; color:white; white-space:nowrap;
    max-width:170px; text-overflow:ellipsis; overflow:hidden; box-shadow:0 1px 3px #0003; }`;
  root.append(style);

  /** Sends the document-relative position, excluding editor menus and toolbars. */
  function move(event: PointerEvent) {
    if (event.type === 'pointermove' && event.timeStamp < next) return;
    next = event.timeStamp + 65;
    for (const [page, element] of pages()) {
      if (!event.composedPath().includes(element)) continue;
      const r = element.getBoundingClientRect();
      if (r.width && r.height) awareness.setLocalStateField('point', { page, x: (event.clientX - r.left) / r.width, y: (event.clientY - r.top) / r.height });
      return;
    }
    clear();
  }

  /** Removes the local pointer when the user leaves the document. */
  function clear() {
    if (awareness.getLocalState()?.point) awareness.setLocalStateField('point', null);
  }

  /** Reattaches labels when the virtualized page or active slide changes. */
  function render() {
    const visible = new Map(pages());
    const displayed = new Set<number>();
    for (const [id, state] of awareness.getStates()) {
      if (id === awareness.clientID || !state.point) continue;
      const { page, x, y } = state.point as Point;
      const element = visible.get(page);
      if (!element || !(x >= 0 && x <= 1 && y >= 0 && y <= 1)) continue;
      let label = labels.get(id);
      if (!label) {
        label = document.createElement('span');
        label.className = 'office-pointer';
        label.textContent = state.user.name;
        label.style.backgroundColor = state.user.color;
        labels.set(id, label);
      }
      label.style.left = `${100 * x}%`;
      label.style.top = `${100 * y}%`;
      if (label.parentNode !== element) element.append(label);
      displayed.add(id);
    }
    for (const [id, label] of labels) {
      if (!displayed.has(id)) { label.remove(); labels.delete(id); }
    }
  }
  for (const event of ['pointermove', 'pointerdown']) root.addEventListener(event, move as EventListener, true);
  root.host.addEventListener('pointerleave', clear);
  awareness.on('change', render);
  new MutationObserver(() => { if (awareness.states.size > 1) render(); })
    .observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ['aria-current'] });
}
