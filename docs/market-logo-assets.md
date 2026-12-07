# 市场 LOGO 资产

市场列表此前拿不到任何图标数据：`manifest.logo` 只存在于 `.toolpkg` 包内，
发布请求和市场静态 JSON 都没有图标字段，所以只有安装到本地后扩展列表才显示 LOGO。

## 调查结论（2026-11-30）

- 线上 `lists/…/page-*.json` 与 `entries/{shard}.json` 的条目没有任何 icon 或 logo 字段，
  `assets[].kind` 只有 `github_release_asset`。
- 1305 个条目中 package 393 个。抽样最近 39 个 `.toolpkg`，5 个声明了 `logo`，均为 SVG，
  0.4–9 KB。
- 发布保护只加密 `main` 和子包 entry，manifest 与 resources 在发布的包里是明文。
- Operit1 只在发布页预览包内 LOGO，不上传；其模型里预留的可选 `logoUrl` 服务端从未
  输出，市场界面实际不显示 LOGO。

## 客户端契约

发布页 `ArtifactPublishScreen.dart` 在两条发布路径上都把包内 LOGO 作为第二个 Release
资产上传：

| 路径 | 插件包资产 | LOGO 资产 | 写入的 Release |
| --- | --- | --- | --- |
| 直接发布本地插件 | `<id>-v<version>.toolpkg`（用户的 `OperitForge` 仓库） | `<id>-v<version>.logo.<ext>` | 同一个 |
| 引用 GitHub Release 资产 | 用户选定的 `<name>.toolpkg` | `<name>.logo.<ext>` | 同一个，SHA-256 核对通过后才写入 |

- `<ext>` 由 Core 归一化后的 MIME 决定：`image/svg+xml` → `svg`、`image/png` → `png`、
  `image/jpeg` → `jpg`、`image/webp` → `webp`。上传时的 `Content-Type` 就是该 MIME。
- LOGO 取自 `readToolPkgLogoBytes`，即 `manifest.logo` 指向的文件，字节原样上传。
  超过 512 KiB 或类型不支持时终止发布并说明原因。
- Release 里已有同名资产时先删除再上传。市场登记请求体没有变化，不携带 LOGO 数据。
- 引用路线要求当前账号对所选 Release 所在仓库有写入权限；写不进去时发布终止，错误里写明
  是哪个仓库。
- 没有声明 `logo` 的 ToolPkg 正常发布，不增加确认步骤；脚本包不读取 LOGO。
  选择插件时读取 LOGO 并显示预览，预览和发布共用同一份字节；发布前校验，
  两种资源来源共用同一上传入口。刷新插件列表后重新读取。
- 市场登记失败后的重试只重发登记请求，不会再次上传插件包或 LOGO。

## 市场显示链路（2026-12-05 更新）

线上静态列表已输出可选 `logoUrl`。2026-12-04 实测最新列表首页 100 个条目中 7 个带此字段，
抽查 WorkBuddy 的 SVG 与 ZCode 的 PNG 均返回 HTTP 200。

- Core `MarketEntrySummary.logo_url` 接收 `logoUrl`，通过生成的 Dart 模型交给市场 UI。
- 卡片、列表行、详情页共用 `MarketEntryAvatar`，通过 `RuntimeHostInteractionService.imageBytes`
  调用 Core HTTP 图片 host；host 返回字节时，SVG 按地址扩展名解码，PNG/JPEG/WebP 使用 Flutter 图片解码；
  host 返回 `displayUrl` 时交给 Flutter 浏览器图片显示。交付方式由 host 决定。
  GitHub 返回 `application/octet-stream` 不影响选择 SVG 解码器。
- SVG 的 `currentColor` 使用当前主题图标色；同一 Core 连接中相同 URL 共用读取，
  新版本 Logo URL 改变会读取新图。已声明 Logo 但加载失败时显示损坏图片标记。
- 首版接错 `WorkspaceService.readFileBytes`：该接口解析工作区/VFS 文件地址，不能接收 HTTPS
  图片地址。实机日志报 `Relative file paths require a current file directory`，尚未发出 HTTP 请求。
  已改为上述图片流接口；回归测试明确拒绝使用文件接口加载 Logo，并覆盖 host 错误结果。
- 未声明 Logo 的条目显示名称缩写。LOGO 不放进 `assets[]`，避免影响插件包安装。

## 相关历史核对

- PR #617 的 `bce1eb362` 实现发布时上传 Logo，原 PR 未实现市场图标字段与渲染。
- 后续 `e2fe259ad` 保留上传与校验，但删除了发布表单 Logo 预览；本次恢复预览，
  同时补齐市场展示链路。
- PR 中的供应商图标、`currentColor` 处理、模型列表显示名、原生工具调用按索引收集、
  `RetainedPage` 父级更新修复仍在当前代码中。
- 安装级供应商配置及选择覆盖曾被后续存储重构调整；这部分不能据文件删除认定功能丢失，
  需要单独按当前同步与配置生命周期核查。
