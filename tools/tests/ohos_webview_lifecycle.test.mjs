import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import vm from 'node:vm';
import test from 'node:test';

const root = new URL(
  '../../apps/flutter/thirdparty/webview_all_ohos/ohos/src/main/ets/com.abandoft.webview_all_ohos/',
  import.meta.url,
);

/** Executes the production PlatformView with an ArkWeb-shaped controller. */
function fixture() {
  const calls = [];
  let bound = false;
  class Controller {
    /** Models ArkWeb error 17100001 when its Web component is not associated. */
    call(name) {
      if (!bound) throw new Error('17100001: WebviewController must be associated with a Web component');
      calls.push(name);
    }
    /** Records a valid visibility pause. */
    onInactive() { this.call('inactive'); }
    /** Records a valid visibility resume. */
    onActive() { this.call('active'); }
    /** Records media shutdown while a native component still exists. */
    stopAllMedia() { this.call('stopMedia'); }
  }
  const source = readFileSync(new URL('WebViewPlatformView.ets', root), 'utf8')
    .replace(/^import[\s\S]*?;\r?$/gm, '')
    .replace(/^export /gm, '');
  const context = vm.createContext({
    PlatformView: class {},
    WebViewFlutterApiImpl: class {},
    web_webview: { WebCookieManager: class {}, WebviewController: Controller },
  });
  vm.runInContext(stripTypeScriptTypes(source) + '\nthis.View = WebViewPlatformView;', context);
  const view = new context.View({}, {});
  return {
    view, calls,
    /** Associates the controller before ArkWeb's attachment callback. */
    attach() { bound = true; view.onControllerAttached(); },
    /** Runs the real component disappearance hook before ArkWeb removes the Web node. */
    disappear() {
      const component = readFileSync(new URL('OhosWebView.ets', root), 'utf8');
      const method = component.match(/^  aboutToDisappear\(\): void \{[\s\S]*?^  \}/m);
      assert.ok(method, 'production component disappearance hook exists');
      const Component = vm.runInNewContext(stripTypeScriptTypes(`(class { ${method[0]} })`));
      const instance = new Component();
      instance.webView = view;
      instance.cancelScriptCommits = () => {};
      instance.aboutToDisappear();
      bound = false;
    },
  };
}

test('visibility before native attachment is applied when the Web component attaches', () => {
  const f = fixture();
  f.view.onActive();
  f.view.onInactive();
  assert.deepEqual(f.calls, []);
  f.attach();
  assert.deepEqual(f.calls, ['inactive']);
});

test('an attached Web component still receives foreground and background changes', () => {
  const f = fixture();
  f.attach();
  f.view.onInactive();
  f.view.onActive();
  assert.deepEqual(f.calls, ['inactive', 'active']);
});

test('late visibility after a loaded component disappears cannot call a detached controller', () => {
  const f = fixture();
  f.attach();
  f.disappear();
  f.view.onInactive();
  f.view.onActive();
  f.view.dispose();
  assert.deepEqual(f.calls, []);
});

test('closing a component before native attachment does not stop media on an unbound controller', () => {
  const f = fixture();
  f.view.dispose();
  f.view.onInactive();
  f.view.onActive();
  assert.deepEqual(f.calls, []);
});

test('disposing a loaded component releases it once and ignores later visibility callbacks', () => {
  const f = fixture();
  f.attach();
  let disposed = 0;
  f.view.setOnDisposeCallback(() => { disposed++; });
  f.view.dispose();
  f.view.onInactive();
  f.view.onActive();
  f.view.dispose();
  assert.deepEqual(f.calls, ['stopMedia']);
  assert.equal(disposed, 1);
});

test('reattachment restores controller ownership and the latest requested visibility', () => {
  const f = fixture();
  f.attach();
  f.disappear();
  f.view.onInactive();
  f.attach();
  f.view.onActive();
  assert.deepEqual(f.calls, ['inactive', 'active']);
});

test('a late attachment callback cannot revive a disposed WebView', () => {
  const f = fixture();
  f.view.dispose();
  f.attach();
  f.view.onActive();
  f.view.onInactive();
  assert.deepEqual(f.calls, []);
});
