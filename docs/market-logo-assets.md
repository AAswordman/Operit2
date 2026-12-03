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
- 没有声明 `logo` 的 ToolPkg：表单显示“未检测到包内 LOGO”，提交时弹窗给出 manifest
  写法，可“返回添加 LOGO”或“继续发布”。脚本包没有 LOGO 机制，不检查。
- 市场登记失败后的重试只重发登记请求，不会再次上传插件包或 LOGO。

## 服务端待办

服务端（`api.operit.app`、`static.operit.app`）尚未消费这个资产，Operit2 的市场界面
也还没有渲染逻辑，目前只有扩展列表在安装后显示 LOGO。需要：

1. 对每个已登记的版本，在其 `ghOwner/ghRepo/ghReleaseTag` 的 Release 里找到名为
   `<assetName 去掉扩展名>.logo.<ext>` 的资产，记录它的 `browser_download_url`。
2. 在条目 JSON 上输出该地址。Operit1 模型里已预留可选的 `logoUrl`，建议沿用这个字段名，
   Operit2 客户端据此渲染。新增字段必须可选，旧客户端和 Operit1 仍在读同一份 JSON。
3. 不要把它放进 `assets[]`：安装流程按 `versionId` 取第一个匹配的资产，多出的一条会被
   当成插件包去安装。
4. 存量条目：此前发布的 Release 里没有 LOGO 资产，作者重新发布新版本时才会上传。
   服务端扫描 Release 只能覆盖此后发布的版本；未认证的 GitHub API 每小时 60 次，
   批量扫描需要令牌。
