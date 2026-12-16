import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

/** Runs the production native view with a recording Flutter callback bridge. */
function fixture() {
  const calls = [];
  const source = readFileSync(new URL(
    '../../apps/flutter/thirdparty/webview_all_ohos/ohos/src/main/ets/com.abandoft.webview_all_ohos/WebViewPlatformView.ets',
    import.meta.url,
  ), 'utf8').replace(/^import[\s\S]*?;\r?$/gm, '').replace(/^export /gm, '');
  const context = vm.createContext({
    PlatformView: class {},
    WebViewFlutterApiImpl: class {
      /** Captures the numeric values that cross the platform channel. */
      onScrollChanged(_view, ...args) { calls.push(args.slice(0, 4)); }
    },
    web_webview: { WebCookieManager: class {}, WebviewController: class {} },
  });
  vm.runInContext(stripTypeScriptTypes(source) + '\nthis.View = WebViewPlatformView;', context);
  return { view: new context.View({}, {}), calls };
}

test('ordinary browsing keeps scroll positions native without channel traffic', () => {
  const { view, calls } = fixture();
  for (let y = 1; y <= 240; y++) view.onScroll({ xOffset: 0, yOffset: y });
  assert.equal(view.getScrollY(), 240);
  assert.deepEqual(calls, []);
});

test('observed fractional scroll offsets obey the integer channel contract', () => {
  const { view, calls } = fixture();
  view.setScrollEventsEnabled(true);
  view.onScroll({ xOffset: 0.25, yOffset: 10.75 });
  view.onScroll({ xOffset: 0.4, yOffset: 11.1 });
  view.onScroll({ xOffset: 1.75, yOffset: 20.4 });
  assert.deepEqual(calls, [[0, 11, 0, 0], [2, 20, 0, 11]]);
  assert.equal(view.getScrollX(), 2);
  assert.equal(view.getScrollY(), 20);
  assert.ok(calls.flat().every(Number.isInteger));
});

test('unsubscribing stops notifications while retaining the latest position', () => {
  const { view, calls } = fixture();
  view.setScrollEventsEnabled(true);
  view.onScroll({ xOffset: 0, yOffset: 20 });
  view.setScrollEventsEnabled(false);
  view.onScroll({ xOffset: 0, yOffset: 40 });
  view.setScrollEventsEnabled(true);
  view.onScroll({ xOffset: 0, yOffset: 60 });
  assert.deepEqual(calls, [[0, 20, 0, 0], [0, 60, 0, 40]]);
});

test('programmatic and native scroll updates do not duplicate notifications', () => {
  const { view, calls } = fixture();
  view.setScrollEventsEnabled(true);
  view.setScrollPosition(0, 80);
  view.onScroll({ xOffset: 0, yOffset: 80 });
  assert.deepEqual(calls, [[0, 80, 0, 0]]);
});

test('disposing the view stops late scroll notifications', () => {
  const { view, calls } = fixture();
  view.setScrollEventsEnabled(true);
  view.dispose();
  view.onScroll({ xOffset: 0, yOffset: 20 });
  assert.deepEqual(calls, []);
});
