import type { DocumentZoom, Point, ZoomFocus } from './editor';

/** Routes document gestures to the editor's zoom without scaling the toolbar. */
export function mountZoom(root: HTMLElement, zoom: DocumentZoom, format: string) {
  const set = (percent: number, focus?: ZoomFocus) => {
    if (Number.isFinite(percent)) zoom.set(Math.min(300, Math.max(10, percent)), focus);
  };

  let gestureStart = 100;
  let gesturing = false;
  let touching = false;
  let wheelZoom = zoom.get();
  let lastWheel = -Infinity;
  let frame: number | undefined;
  let pending: { percent: number; focus?: ZoomFocus } | undefined;

  const badge = document.querySelector<HTMLElement>('#zoom-level')!;
  let preview: { element: HTMLElement; initial: number; bounds: DOMRect; origin: Point } | undefined;
  let release: ReturnType<typeof setTimeout> | undefined;

  /** Commits the last sample once, then returns hit testing to the real layout. */
  function flush() {
    clearTimeout(release);
    if (frame !== undefined) cancelAnimationFrame(frame);
    frame = undefined;
    if (preview) {
      const style = preview.element.style;
      style.removeProperty('scale');
      style.removeProperty('translate');
      style.removeProperty('transform-origin');
      style.removeProperty('will-change');
      preview = undefined;
    }
    badge.hidden = true;
    const sample = pending;
    pending = undefined;
    if (sample) set(sample.percent, sample.focus);
  }

  /** Updates only the composited page during the gesture, leaving toolbars and pagination untouched. */
  function paint() {
    frame = undefined;
    if (!pending || !preview) return;
    const { element, initial, origin } = preview;
    const { percent, focus } = pending;
    element.style.scale = String(percent / initial);
    if (focus) element.style.translate = `${focus.x - origin.x}px ${focus.y - origin.y}px`;
    const label = `${Math.round(percent)}%`;
    if (badge.textContent !== label) badge.textContent = label;
    badge.hidden = false;
  }

  /** Measure and promote the page only once, before the first pinch movement. */
  function begin(focus?: Point) {
    const element = zoom.surface();
    if (!element) return;
    const bounds = element.getBoundingClientRect();
    const origin = focus ?? { x: bounds.left + bounds.width / 2, y: bounds.top + bounds.height / 2 };
    preview = { element, initial: zoom.get(), bounds, origin };
    element.style.transformOrigin = `${origin.x - bounds.left}px ${origin.y - bounds.top}px`;
    element.style.willChange = 'transform';
  }

  /** Coalesce samples without reading layout or calling the editor during a pinch. */
  function schedule(percent: number, focus?: Point) {
    if (!preview) begin(focus);
    if (!preview) return;
    const { bounds, origin } = preview;
    pending = { percent: Math.min(300, Math.max(10, percent)), focus: focus && { ...focus, origin, bounds } };
    frame ??= requestAnimationFrame(paint);
    if (!touching && !gesturing) {
      clearTimeout(release);
      release = setTimeout(flush, 95);
    }
  }

  if (format !== 'pdf') {
    let startDistance = 0;
    const capture = { passive: false, capture: true };

    /** Measure both fingers in viewport coordinates, independent of scroll and page scale. */
    function sample([first, second]: TouchList) {
      return {
        distance: Math.hypot(second.clientX - first.clientX, second.clientY - first.clientY),
        center: { x: (first.clientX + second.clientX) / 2, y: (first.clientY + second.clientY) / 2 },
      };
    }

    /** Only an active pinch needs to block the browser's native scrolling. */
    function move(event: TouchEvent) {
      if (!preview || event.touches.length !== 2) return;
      if (event.cancelable) event.preventDefault();
      event.stopPropagation();
      const { distance, center } = sample(event.touches);
      schedule(preview.initial * distance / startDistance, center);
    }

    /** Release the move listener before returning control to single-finger scrolling. */
    function finishPinch(commit: boolean) {
      root.removeEventListener('touchmove', move, true);
      if (!commit) pending = undefined;
      flush();
      touching = false;
    }

    // Slide objects can already own a drag when the second finger lands.
    const slidePointers = new Map<number, { target: EventTarget; primary: boolean }>();
    if (format === 'pptx') {
      root.addEventListener('pointerdown', event => {
        if (event.pointerType === 'touch') {
          slidePointers.set(event.pointerId, { target: event.composedPath()[0], primary: event.isPrimary });
        }
      }, true);
      for (const type of ['pointerup', 'pointercancel'] as const) {
        root.addEventListener(type, event => slidePointers.delete(event.pointerId), true);
      }
    }
    root.addEventListener('touchstart', event => {
      if (touching) {
        event.preventDefault();
        event.stopPropagation();
        if (event.touches.length > 2) finishPinch(false);
        return;
      }
      if (event.touches.length !== 2 || !Array.from(event.touches).every(touch =>
        touch.target instanceof Node && root.contains(touch.target))) return;
      const { distance, center } = sample(event.touches);
      if (!distance) return;
      flush();
      begin(center);
      if (!preview) return;
      startDistance = distance;
      touching = true;
      lastWheel = -Infinity;
      event.preventDefault();
      event.stopPropagation();
      root.addEventListener('touchmove', move, capture);
      for (const [pointerId, pointer] of slidePointers) {
        pointer.target.dispatchEvent(new PointerEvent('pointercancel', {
          bubbles: true, composed: true, pointerId, pointerType: 'touch', isPrimary: pointer.primary,
        }));
      }
    }, capture);
    root.addEventListener('touchend', event => {
      if (!touching) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.touches.length < 2) finishPinch(true);
    }, capture);
    root.addEventListener('touchcancel', () => { if (touching) finishPinch(false); }, capture);
  }

  root.addEventListener('wheel', event => {
    if (!(event.ctrlKey || event.metaKey)) {
      if (pending && !gesturing && !touching) flush();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (gesturing || touching) return;
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? root.clientHeight : 1;
    const now = performance.now();
    if (now - lastWheel > 200) wheelZoom = zoom.get();
    lastWheel = now;
    // Exponential scaling keeps both high-resolution trackpads and wheel mice smooth.
    // Accumulate sub-percent deltas even if the embedded editor rounds its zoom.
    wheelZoom = Math.min(300, Math.max(10, wheelZoom * Math.exp(-Math.max(-100, Math.min(100, event.deltaY * unit)) * 0.005)));
    schedule(wheelZoom, { x: event.clientX, y: event.clientY });
  }, { passive: false, capture: true });
  // WebKit emits GestureEvents for a Mac trackpad; Chromium emits ctrl+wheel.
  root.addEventListener('gesturestart', event => {
    event.preventDefault();
    if (touching) return;
    flush();
    gestureStart = zoom.get();
    lastWheel = -Infinity;
    gesturing = true;
  }, { passive: false });
  root.addEventListener('gesturechange', event => {
    event.preventDefault();
    const scale = (event as Event & { scale: number }).scale;
    if (gesturing && !touching && scale > 0) schedule(gestureStart * scale);
  }, { passive: false });
  root.addEventListener('gestureend', event => {
    event.preventDefault();
    if (gesturing) flush();
    gesturing = false;
  }, { passive: false });
  root.addEventListener('keydown', event => {
    if (!(event.ctrlKey || event.metaKey) || !['+', '=', '-', '0'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === '0') pending = undefined;
    flush();
    lastWheel = -Infinity;
    if (event.key === '0') zoom.fit();
    else set(zoom.get() + (event.key === '-' ? -10 : 10));
  }, true);
}
