# ToolPkg API 2.0.0

此目录对应 manifest 或脚本元数据中的 `"api_version": "2.0.0"`。在 `tsconfig.json` 中引用本目录的 `index.d.ts` 和 `quickjs-runtime.d.ts`。`ComposeDslContext` 和 `ComposeWebViewController` 也从本目录导入。

WebView 的导航和接口注册方法返回 `void`。参数校验错误会同步抛出，Host 执行错误会写入插件日志。需要在代码里处理 Host 执行结果时，使用 API `2.0.1` 并 `await` 对应方法。`getState()` 同步读取最新收到的状态快照，`evaluateJavascript()` 返回 `Promise`。

此目录保存 2.0.0 声明快照。
