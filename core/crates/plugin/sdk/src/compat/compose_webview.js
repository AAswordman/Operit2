/// Installs the WebView contract selected by the active ToolPkg API version.
function __operitInstallComposeWebViewCompatibility(runtime) {
  if (!runtime.OperitComposeDslRuntime) return;
  var createContext = runtime.OperitComposeDslRuntime.createContext;
  /// Selects the controller contract when a plugin creates a controller.
  runtime.OperitComposeDslRuntime.createContext = function (options) {
    var bundle = createContext(options);
    ['navigate', 'showToast'].forEach(function (name) {
      var invoke = bundle.ctx[name];
      bundle.ctx[name] = runtime.__operitToolPkgApi.method()
        .between('1.0.0', '2.0.1', invoke)
        .since('2.0.1', async function () {
          await invoke.apply(this, arguments);
        })
        .build('ComposeContext.' + name);
    });
    bundle.ctx.createWebViewController = runtime.__operitToolPkgApi.method()
      .since('1.0.0', /** Returns interface results directly to V1 page scripts. */ function (key) {
        return OperitComposeWebView.create(bundle, key, { synchronousInterfaces: true });
      })
      .since('2.0.0', /** Keeps the void controller with Promise-based page methods. */ function (key) {
        return OperitComposeWebView.create(bundle, key, { synchronousInterfaces: false });
      })
      .since('2.0.1', bundle.ctx.createWebViewController)
      .build('ComposeContext.createWebViewController');
    return bundle;
  };
}
