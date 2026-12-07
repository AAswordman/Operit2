# ToolPkg API 2.0.1

此目录对应 manifest 或脚本元数据中的 `"api_version": "2.0.1"`。在 `tsconfig.json` 中引用本目录的 `index.d.ts` 和 `quickjs-runtime.d.ts`。`ComposeDslContext` 和 `ComposeWebViewController` 也从本目录导入。

WebView 的导航和接口注册方法返回 `Promise<void>`，Host 确认后完成。`getState()` 返回当前状态的 `Promise`。源码中的 `@since ToolPkg API 2.0.1` 标记记录了这组接口的版本。

`ctx.setEnv()`、`ctx.setEnvs()`、`ctx.navigate()` 和 `ctx.showToast()` 统一声明为 `Promise<void>`。`navigate()` 完成时表示请求已进入当前页面的导航队列。

通过 `operit-plugin-sdk-codegen` 从 Rust SDK 重新生成本目录的声明。
