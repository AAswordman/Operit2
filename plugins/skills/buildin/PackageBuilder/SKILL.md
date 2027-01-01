---
name: "PackageBuilder"
display_name: "Operit 插件开发套件"
description: "使用当前 Operit 随软件携带的类型定义，按需通过 VFS 查阅用户已安装插件，开发、打包、安装与测试插件包；通过现有 host API 核对环境与路径。"
---

# Operit 插件开发套件

这是当前 Operit 随软件携带的插件开发 Skill。类型和文档来自当前版本内置资源，不从云端拉取其他版本。插件参考由 AI 按需通过 VFS 查阅用户当前安装的包。

本套件为内置 Skill，自动安装，默认对 AI 隐藏。用户可在插件管理中开启；“快速创作你的插件”入口也会明确开启本套件。

显示名称为“Operit 插件开发套件”；Skill 标识、目录名和命令参数保持为 `PackageBuilder`。

## API 版本与跨平台要求

Operit2 的 ToolPkg API 支持版本为 `2.0.0` 和 `2.0.1`；对 `1.0.0` 和 `1.0.1` 的加载支持并不完整。Operit1 完整支持 ToolPkg API `1.0.0` 和 `1.0.1`，这两个版本主要面向 Android，是旧版 API 形式。

为 Operit2 新建 ToolPkg 显式声明 `"api_version": "2.0.1"`，使用本 Skill 的当前版本类型。不能把旧版兼容加载当作完整支持，也不能只修改旧包版本号就宣称完成迁移。

新建独立脚本包时，在 `METADATA` 根对象中同样声明 `"api_version": "2.0.1"`；JSON/HJSON 包写在元数据根对象中。未声明版本的脚本包一律按 `1.0.0` 兼容解析和执行。支持显式声明 `1.0.0`、`1.0.1`、`2.0.0`、`2.0.1`；ToolPkg 子包使用所属 manifest 的版本。

插件运行时优先使用当前版本的统一宿主 API。文件读写、解压和下载用 `Tools.Files` 与 VFS，网络请求用 `Tools.Net`，应用操作用 `Tools.SoftwareSettings`。先查随包类型，不要把这些操作交给 shell、curl 或本机脚本，也不要假设用户装有 Node、Python 或某种终端。开发时用终端编译、打包和测试，不应让成品依赖构建环境。确实需要执行外部程序时，说明所需工具、权限和平台限制，逐项核验安装、界面和核心功能。

在 ToolPkg 的 `manifest.json` 或独立脚本的 `METADATA` 根对象中用 `"supported_platforms": ["android", "web"]` 声明本版本已验证的平台。可选值为 `android`、`ios`、`ohos`（OpenHarmony）、`windows`、`macos`、`linux` 和 `web`。只列实际支持的项，未经确认时省略。API 版本不代表平台覆盖范围。发布时核对表单预选项。“全平台”会勾选这七项，取消任一项会同时取消全选，最终提交具体的平台 ID。

## 随包资料

```text
PackageBuilder/
  SKILL.md
  FLOATING_WINDOWS.md
  TOOL_PERMISSIONS.md
  references/
    PLUGIN_CREATION_WORKFLOW.md
    SCRIPT_DEV_GUIDE.md
    TOOLPKG_FORMAT_GUIDE.md
  types/
    index.d.ts
    quickjs-runtime.d.ts
    core.d.ts
    toolpkg.d.ts
    ...
```

本 Skill 只携带文档和当前 API 类型定义，不生成插件文件索引，也不复制或解压所有 toolpkg 作为示例。

## 按需查阅已安装插件

通过 `Tools.Files.list` 或系统文件工具自行浏览以下 VFS 路径，设备范围和空间范围都要查看，包含已启用和未启用的安装包：

- `/operitapp/data/extensions/device/packages/`：本设备安装的插件文件。
- `/operitapp/data/extensions/space/packages/`：当前空间安装的插件文件。
- `/operitapp/data/cache/toolpkg/`：运行时已经按需解压的 ToolPkg 缓存，可直接查看现有目录中的 manifest、入口、资源和随包源码。

目录可能尚不存在。安装目录是查找用户安装文件的入口；缓存可能缺失或残留旧版本，不能据此认定安装状态或版本，也不要按包名猜缓存子目录。内置插件不保证在安装目录有独立文件，只查阅实际存在的缓存，不为收集示例预先加载或解压全部内置插件。用 operit_editor 查询命令帮助和真实包状态，按任务需要选择参考包。

先浏览目录，再读取所需文件；已安装归档缺少可读缓存时，只将选中的 `.toolpkg` 通过 `Tools.Files.unzip` 解压到单独的临时目录供查阅，不覆盖安装目录或运行缓存，不批量解压。安装成品不保证附带 TypeScript 源码和构建配置，缺失时明确说明，不能声称已找到完整项目。VFS 路径用于文件工具，终端与导入路径需要另外核验。

## 创作步骤

1. 阅读 `references/PLUGIN_CREATION_WORKFLOW.md`。调用 operit_editor 工具并传入 `{"args":"skill show PackageBuilder"}` 读取真实 Skill 目录，通过终端 host 信息和实际文件访问确定用户同意使用的 `<dev_root>`；不要写死平台目录，也不要把 VFS 地址直接当作终端或导入路径。
2. 确定稳定的 package id，在 `<dev_root>/<package_id>/` 保存项目，把本 Skill 的 `types/` 完整复制到 `<dev_root>/types/`。继续开发时先核验原项目与源码，不根据已安装包名声称源码已找到。
3. 使用当前类型定义，按上述 VFS 入口自行查阅已安装插件中实际存在的 manifest、入口与源码作为参考。脚本开发看 `references/SCRIPT_DEV_GUIDE.md`，首次创建 ToolPkg 可从格式指南第 4.1 节的问候工具开始。清单、资源和 UI 注册看 `references/TOOLPKG_FORMAT_GUIDE.md`。
4. 使用 TypeScript 编写源码并输出 CommonJS JavaScript，保留 `.ts`、`tsconfig.json` 和最终产物。在 `tsconfig.json` 的 `include` 中加入 `../types/index.d.ts` 和 `../types/quickjs-runtime.d.ts`。
5. 通过统一宿主接口实现插件功能。构建和打包前确认工具与路径可用。ToolPkg 归档根目录包含 manifest，成品放在源码目录之外，并包含二次开发源码。
6. 调用 operit_editor 包的 `operit_editor` 工具，每次用 `args` 传一条命令字符串，例如 `{"args":"package list"}`。用 `{"args":""}` 读取命令帮助。用引号包裹含空格的路径，用单引号包裹 JSON 参数。按需执行 `package import/enable/list/show/exec` 与 `log package`，工具原样返回执行结果与错误。变更前取得用户确认，逐项核验导入结果、真实启用状态及工具或界面测试结果。
7. 同 ID 的普通本地 `.toolpkg` 更新先构建并核验新归档，取得更新授权后直接 `package import`，不先卸载；安装位置、配置和既有成员启用状态保留，新增子包默认关闭。内置、市场及随应用包沿用各自既有流程，其他重名及跨 scope 更新仍拒绝。核验新版本和回滚结果，并重新测试；遇到错误停止，不改 id、不自动删除重装、不宣称成功。
8. 交付源码、成品、安装与测试结果。市场发布是用户确认后的独立操作，不能把本地测试等同于发布成功。

包管理创作入口只准备 Skill 和包，并把需求填入聊天草稿；用户发送后才开始开发。它不自动生成、构建、安装或发布插件。
