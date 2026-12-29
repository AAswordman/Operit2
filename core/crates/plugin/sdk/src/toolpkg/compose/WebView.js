/// Drives controller requests through the asynchronous Compose host.
var OperitComposeWebView = function () {
  /// Creates one controller and snapshot per key in the owning Compose session.
  function create(runtime, key, legacy) {
    var controllerKey = String(key || '').trim();
    if (!controllerKey) throw new Error('webview controller key is required');
    if (runtime.webViewControllers.has(controllerKey)) return runtime.webViewControllers.get(controllerKey);

    var pending = null;
    var snapshot = null;
    var interfaces = new Map();
    var descriptor = {
      __composeWebViewController: true,
      key: controllerKey,
      routeInstanceId: runtime.routeInstanceId || '',
      executionContextKey: runtime.executionContextKey || ''
    };
    if (legacy) {
      if (legacy.synchronousInterfaces) descriptor.synchronousInterfaces = true;
      /// Receives the latest host state for the historical synchronous state reader.
      descriptor.onStateSnapshot = function (event) { snapshot = event.state; };
    }
    var controller = OperitComposeHost.copy(descriptor);

    /// Keeps the original caller alive until its queued command settles.
    function invoke(command, payload, accepted) {
      var previous = pending;
      var task = __operitInvokeHostAsync(function (owner) {
        /// Submits under the original caller when this controller becomes available.
        function send() {
          return __operitNativeComposeWebViewControllerCommandSuspend(owner, {
            command: command,
            key: controllerKey,
            routeInstanceId: descriptor.routeInstanceId,
            executionContextKey: descriptor.executionContextKey,
            payload: OperitComposeNodes.serialize(payload(), runtime, [])
          });
        }
        return previous === null ? send() : previous.then(send, send);
      }, [], function (result) {
        var value = OperitComposeHost.unwrap(result);
        if (accepted) accepted();
        return value;
      });
      pending = task;
      /// Releases the tail once no later command depends on it.
      function clear() { if (pending === task) pending = null; }
      task.then(clear, clear);
      return task;
    }

    /// Completes a mutation after the native acknowledgement.
    function mutate(command, payload, accepted) {
      var task = invoke(command, payload, accepted);
      if (legacy) {
        task.catch(runtime.ctx.reportError);
        return;
      }
      return task.then(function () {});
    }
    /// Defines a method without exposing it in the serialized descriptor.
    function method(name, implementation) {
      Object.defineProperty(controller, name, {value: implementation});
    }
    /// Gives current mutations one Promise for input validation and host acknowledgement.
    function mutation(name, implementation) {
      method(name, legacy ? implementation : async function (...args) { return implementation(...args); });
    }
    /// Returns a stable descriptor for serialization.
    method('toJSON', function () { return OperitComposeHost.copy(descriptor); });
    /// Validates navigation before enqueueing it.
    mutation('loadUrl', function (url, headers) {
      var finalUrl = String(url || '').trim();
      if (!finalUrl) throw new Error('webview controller loadUrl requires a non-empty url');
      var payload = {url: finalUrl, headers: OperitComposeHost.copy(headers)};
      return mutate('loadUrl', function () { return payload; });
    });
    /// Enqueues the supplied HTML and options.
    mutation('loadHtml', function (html, options) {
      var payload = {html: html == null ? '' : String(html), options: OperitComposeHost.copy(options)};
      return mutate('loadHtml', function () { return payload; });
    });
    ['reload', 'stopLoading', 'goBack', 'goForward', 'clearHistory'].forEach(function (command) {
      /// Enqueues a command with an empty payload.
      mutation(command, function () { return mutate(command, function () { return {}; }); });
    });
    /// Returns the script result after earlier commands finish.
    method('evaluateJavascript', function (script) {
      return invoke('evaluateJavascript', function () { return {script: script == null ? '' : String(script)}; });
    });
    /// Requests the mounted WebView's current state.
    method('getState', legacy ? readSnapshot : function () { return invoke('getState', function () { return {}; }); });

    /// Returns a copy of the last state delivered to the historical controller.
    function readSnapshot() { return snapshot === null ? null : OperitComposeHost.copy(snapshot); }

    /// Registers interface callbacks after the host accepts the matching descriptor.
    mutation('addJavascriptInterface', function (name, object) {
      var interfaceName = String(name || '').trim();
      if (!interfaceName) throw new Error('webview controller addJavascriptInterface requires a non-empty name');
      if (!object || typeof object !== 'object' || Array.isArray(object)) {
        throw new Error('webview controller addJavascriptInterface requires an object');
      }
      var callbacks = Object.entries(object).filter(function (entry) { return typeof entry[1] === 'function'; });
      var previous;
      var owned = new Map();
      return mutate('addJavascriptInterface', function () {
        previous = interfaces.get(interfaceName);
        var references = Object.create(null);
        callbacks.forEach(function ([name]) {
          var id = previous && previous.get(name) || runtime.actions.allocate();
          owned.set(name, id);
          references[name] = {__actionId: id};
        });
        return {name: interfaceName, object: references};
      }, function () {
        callbacks.forEach(function ([name, handler]) { runtime.actions.set(owned.get(name), handler); });
        if (previous) previous.forEach(function (id, name) {
          if (!owned.has(name)) runtime.actions.unregister(id);
        });
        interfaces.set(interfaceName, owned);
      });
    });
    /// Releases the local callbacks after the host removes their interface.
    mutation('removeJavascriptInterface', function (name) {
      var interfaceName = String(name || '').trim();
      if (!interfaceName) throw new Error('webview controller removeJavascriptInterface requires a non-empty name');
      return mutate('removeJavascriptInterface', function () { return {name: interfaceName}; }, function () {
        var callbacks = interfaces.get(interfaceName);
        if (callbacks) callbacks.forEach(function (id) { runtime.actions.unregister(id); });
        interfaces.delete(interfaceName);
      });
    });
    runtime.webViewControllers.set(controllerKey, controller);
    return controller;
  }
  return {create: create};
}();
