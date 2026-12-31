# ToolPkg 格式说明文档

## 1. 简介

开发、路径核验、安装、同 ID 更新和发布的当前流程见 [插件创作流程](./PLUGIN_CREATION_WORKFLOW.md)。本指南中的包名和目录树是格式示例，具体 API 以 Operit 插件开发套件 的当前版本 `types/` 为准。

**ToolPkg** 是 Operit 项目中用于打包和分发工具包的标准格式。它允许开发者将多个相关的工具脚本、资源文件和 UI 模块打包成一个单一的、易于分发和管理的文件。

### 1.1 什么是 ToolPkg？

- **文件格式**：`.toolpkg` 文件本质上是一个标准的 ZIP 压缩包
- **核心组件**：包含一个清单文件（manifest）和相关的资源文件
- **模块化设计**：支持将多个功能相关的子包（subpackages）组织在一起
- **资源管理**：可以包含二进制资源、脚本文件、UI 模块等
- **多语言支持**：内置对多语言文本的支持

### 1.2 ToolPkg vs 传统 JS 脚本

| 特性 | 传统 JS 脚本 | ToolPkg |
|------|-------------|---------|
| 文件格式 | 单个 `.js` 文件 | ZIP 压缩包 (`.toolpkg`) |
| 组织方式 | 单一脚本 | 多个子包 + 资源 + UI 模块 |
| 资源文件 | 不支持 | 支持打包任意资源 |
| UI 模块 | 不支持 | 支持 Compose DSL UI |
| 多语言 | 需手动实现 | 内置支持 |
| 版本管理 | 无标准 | 内置版本字段 |

### 1.3 ToolPkg API 版本与跨平台要求

| 应用 | ToolPkg API 版本 | 支持范围 |
|------|-----------------|----------|
| Operit2 | `2.0.0`、`2.0.1` | 面向多平台开发，当前 SDK 类型对应 `2.0.1` |
| Operit2 | `1.0.0`、`1.0.1` | 旧版兼容加载支持并不完整，需要逐项验证 |
| Operit1 | `1.0.0`、`1.0.1` | 完整支持，主要面向 Android 的旧版 API 形式 |

Operit2 的 ToolPkg API 支持版本为 `2.0.0` 和 `2.0.1`；对 `1.0.0` 和 `1.0.1` 的加载支持并不完整。Operit1 完整支持 ToolPkg API `1.0.0` 和 `1.0.1`，这两个版本主要面向 Android，是旧版 API 形式。

Operit2 新建 ToolPkg 显式声明 `"api_version": "2.0.1"`。接受某个版本号、成功导入包和完整支持该版本的接口是不同的事情；旧包迁移不能只改版本号，还需检查接口、路径与平台行为。

ToolPkg API `2.0.0` 面向多平台开发，基本所有公共接口都通过统一 host 能力提供跨平台兼容。常规功能直接使用当前版本接口即可，不必为每个平台重复实现。作者仍需注重跨平台兼容性：遇到平台特异接口时，明确其适用范围，考虑并验证其他平台的安装、界面与核心功能；不能把某个平台的专用能力当作所有平台都具备的接口。

## 2. ToolPkg 文件结构

一个典型的 `.toolpkg` 文件的内部结构如下：

```
windows_control.toolpkg (ZIP 压缩包)
├── manifest.json                          # 清单文件（必需）
├── main.js                                # ToolPkg 主入口脚本（此示例含子包）
├── main.ts                                # 主入口 TypeScript 源码（建议）
├── packages/                              # 子包脚本目录
│   └── windows_control.js                 # 子包脚本
├── ui/                                    # UI 模块目录
│   └── windows_setup/
│       └── index.ui.js                    # UI 模块脚本
├── modules/                               # WASM 模块目录（可选）
│   └── core.wasm                          # 核心算法模块
├── resources/                             # 资源文件目录
│   ├── logo.svg                           # 包 LOGO（可选，由 manifest 的 logo 引用）
│   └── pc_agent/
│       └── operit-pc-agent/              # 目录资源（readResource 时自动导出为 zip）
└── i18n/                                  # 国际化文件（可选）
    ├── zh-CN.js
    └── en-US.js
```

### 2.1 必需文件

- **manifest.json** 或 **manifest.hjson**：清单文件，定义包的元数据和结构

### 2.2 可选目录

- **packages/**：存放子包的 JavaScript 脚本文件
- **ui/**：存放 UI 模块的脚本文件
- **modules/**：存放 WASM 核心算法模块
- **resources/**：存放任意资源文件（图片、压缩包、配置文件等）
- **i18n/**：存放国际化相关文件

## 3. Manifest 清单文件

清单文件是 ToolPkg 的核心，定义了包的所有元数据和结构。支持两种格式：

- **manifest.json**：标准 JSON 格式
- **manifest.hjson**：HJSON 格式（支持注释和更宽松的语法）

### 3.1 完整示例

```json
{
  "schema_version": 1,
  "api_version": "2.0.1",
  "supported_platforms": ["android", "web"],
  "toolpkg_id": "com.operit.windows_bundle",
  "version": "0.2.0",
  "author": ["Operit Team", "Alice"],
  "main": "main.js",
  "display_name": {
    "zh": "Windows 工具包",
    "en": "Windows Bundle"
  },
  "description": {
    "zh": "Windows 一键配置与控制工具包",
    "en": "Windows one-click setup and control bundle"
  },
  "logo": "package_logo",
  "subpackages": [
    {
      "id": "windows_control",
      "entry": "packages/windows_control.js"
    }
  ],
  "resources": [
    {
      "key": "package_logo",
      "path": "resources/logo.svg",
      "mime": "image/svg+xml"
    },
    {
      "key": "demo_workflow_template",
      "path": "resources/workflow.json"
    },
    {
      "key": "demo_workspace_template",
      "path": "resources/workspace.zip"
    },
    {
      "key": "pc_agent_zip",
      "path": "resources/pc_agent/operit-pc-agent.zip",
      "mime": "application/zip"
    }
  ],
  "wasm_modules": [
    {
      "id": "core",
      "path": "modules/core.wasm",
      "exports": ["isPrime", "nthPrime"],
      "source_language": "assemblyscript",
      "abi": "scalar"
    }
  ],
  "requires": [{ "id": "com.operit.workflow" }],
  "workflow_templates": [
    {
      "id": "quick_chat_workflow",
      "display_name": {
        "zh": "快速对话工作流",
        "en": "Quick Chat Workflow"
      },
      "description": {
        "zh": "手动触发后自动启动聊天并发送一条引导消息。",
        "en": "Starts a chat and sends a guidance message after a manual trigger."
      },
      "resource_key": "demo_workflow_template"
    }
  ],
  "workspace_templates": [
    {
      "id": "quick_start_workspace",
      "display_name": {
        "zh": "快速开始工作区",
        "en": "Quick Start Workspace"
      },
      "description": {
        "zh": "包含 .operit/config.json 的最小工作区模板。",
        "en": "A minimal workspace template containing .operit/config.json."
      },
      "resource_key": "demo_workspace_template",
      "project_type": "template_try"
    }
  ]
}
```

### 3.2 字段说明

#### 3.2.1 顶层字段

| 字段 | 类型 | 必需 | 说明 |
|------|------|------|------|
| `schema_version` | number | 是 | 清单格式版本，当前为 `1`；不是 ToolPkg API 版本 |
| `api_version` | string | 否 | ToolPkg API 契约版本。Operit2 新建包显式填写 `2.0.1`；省略时按旧版 `1.0.0` 契约加载，启用对应适配和运行依赖。`1.0.0`、`1.0.1` 的兼容加载支持并不完整 |
| `deprecated` | boolean | 否 | 设为 `true` 时，插件列表和详情显示“已废弃”。不改变安装或启用状态。 |
| `replacement` | string | 否 | 已废弃插件推荐使用的另一个插件的 `toolpkg_id`，例如 `com.operit.waifu`。不声明时只显示废弃提示。此字段不建立依赖。 |
| `supported_platforms` | string[] | 否 | 按本版本实际支持范围填写。可用值为 `android`、`ios`、`ohos`、`windows`、`macos`、`linux` 和 `web`。发布表单可调整预选结果，省略表示未声明。 |
| `toolpkg_id` | string | 是 | 包的唯一标识符，建议使用反向域名格式（如 `com.operit.windows_bundle`） |
| `version` | string | 否 | 插件自身的发布版本，建议使用语义化版本（如 `0.2.0`）；与 `api_version`、`schema_version` 分别声明 |
| `author` | string \| string[] | 否 | 作者信息，支持单个作者字符串或作者字符串数组 |
| `main` | string | 条件必需 | 主入口脚本的包内相对路径。注册功能、声明 `public_api` 或包含子包时需要。纯主题包可省略 |
| `display_name` | LocalizedText | 否 | 包的显示名称，支持多语言 |
| `description` | LocalizedText | 否 | 包的描述信息，支持多语言 |
| `logo` | string | 否 | 包 LOGO 对应的 `resources[].key`，规则见 3.2.7 末尾的“包 LOGO” |
| `public_api` | string | 否 | 供依赖方复制的独立 TypeScript 客户端文件路径，如 `src/api.ts`，文件必须随包提供 |
| `requires` | array | 否 | 必需的前置包。每项用 `id` 标识目标 ToolPkg，可附 `description`、`min_version`、`max_version` |
| `optional_requires` | array | 否 | 可选的公开 API 提供方，字段同 `requires`。提供方缺失或停用时本包仍可用，同一 ID 不能同时列入两组 |
| `suspends` | string[] | 否 | 当前工作环境需要暂时停用的容器 ID |
| `installation_scope` | string | 否 | `device` 限本设备安装，`space` 限当前空间安装。与平台声明分开设置 |
| `enabled_by_default` | boolean | 否 | 容器的默认启用设置，子包有独立的脚本元数据 |
| `market_only` | boolean | 否 | 标记仅面向市场分发的包 |
| `license` | string | 否 | 包内协议文本的路径 |
| `themes` | array | 否 | 主题模板，每项含 `id`、`path`、`preview`，可附 `files` |
| `network` | object | 否 | 网络能力声明，`tls_profiles` 为布尔值 |
| `subpackages` | array | 否 | 子包列表，每个子包是一个独立的工具集 |
| `resources` | array | 否 | 资源文件列表，可以是任意类型的文件 |
| `wasm_modules` | array | 否 | WASM 核心算法模块列表 |
| `workflow_templates` | array | 否 | 由工作流插件处理的清单扩展，见 3.2.8 |
| `workspace_templates` | array | 否 | 注册到宿主“工作区创建”入口的工作区模板列表 |

#### 3.2.2 LocalizedText 类型

`LocalizedText` 支持两种格式：

**格式 1：简单字符串**
```json
"display_name": "Windows Bundle"
```

**格式 2：多语言对象**
```json
"display_name": {
  "zh": "Windows 工具包",
  "zh-CN": "Windows 工具包",
  "en": "Windows Bundle",
  "en-US": "Windows Bundle",
  "default": "Windows Bundle"
}
```

语言代码优先级：
1. 完整语言标签（如 `zh-CN`、`en-US`）
2. 语言代码（如 `zh`、`en`）
3. `default` 键
4. 对象中的任意值

#### 3.2.3 Subpackages（子包）

子包是 ToolPkg 的核心功能单元，每个子包包含一组相关的工具。

```json
{
  "id": "windows_control",
  "entry": "packages/windows_control.js"
}
```

| 字段 | 类型 | 必需 | 说明 |
|------|------|------|------|
| `id` | string | 是 | 子包的唯一标识符，在容器内必须唯一 |
| `entry` | string | 是 | 子包脚本的入口文件路径（相对于 ZIP 根目录） |

加载器从 `entry` 指向的脚本 `METADATA` 读取 `display_name`、`description` 和 `enabled_by_default`。将这些字段写在脚本中。容器清单里的 `id` 决定子包运行名，`api_version` 由容器统一指定。

**子包脚本格式**：
- 子包脚本必须是标准的 JavaScript 文件
- 必须包含 `METADATA` 注释块（参考 [SCRIPT_DEV_GUIDE.md](./SCRIPT_DEV_GUIDE.md)）
- 脚本中定义的工具会被注册为 `<subpackage_id>:<tool_name>` 格式

#### 3.2.4 WASM 模块

`wasm_modules` 用于声明插件内的核心算法模块。推荐由 AssemblyScript 编译得到 `.wasm`，插件作者入口写 `src/main.ts`，再通过同目录内的 typed facade 调用 WASM；打包阶段生成宿主执行用的 `main.js`。

```json
{
  "id": "core",
  "path": "modules/core.wasm",
  "exports": ["isPrime", "nthPrime"],
  "source_language": "assemblyscript",
  "abi": "scalar"
}
```

| 字段 | 类型 | 必需 | 说明 |
|------|------|------|------|
| `id` | string | 是 | 模块 ID，在容器内必须唯一 |
| `path` | string | 是 | `.wasm` 文件路径（相对于 manifest 所在目录） |
| `exports` | string[] | 是 | 暴露给 JS 桥的导出函数名 |
| `source_language` | string | 是 | 源语言标记，AssemblyScript 模块写 `assemblyscript` |
| `abi` | string | 是 | 调用约定标记，当前写 `scalar` |

推荐结构：

```text
my_toolpkg/
├── manifest.json
├── package.json
├── src/
│   ├── main.ts
│   └── wasm/
│       ├── core.ts
│       └── core.as.ts
├── build/
│   └── main.js
└── modules/
    └── core.wasm
```

AssemblyScript 核心模块示例 `src/wasm/core.as.ts`：

```ts
export function isPrime(n: i32): i32 {
  if (n < 2) return 0;
  if (n === 2) return 1;
  if (n % 2 === 0) return 0;
  for (let divisor: i32 = 3; divisor <= n / divisor; divisor += 2) {
    if (n % divisor === 0) return 0;
  }
  return 1;
}
```

编译示例：

```bash
npx asc src/wasm/core.as.ts --outFile modules/core.wasm --optimize
```

当前接入范围：

- `manifest` 会校验模块 ID、`.wasm` 路径、导出名、`source_language` 和 `abi`。
- 发布保护时，除 manifest 以外的包内 entry 都会进入保护格式，包括 `main.js`、子包脚本、assets/resources 和 `.wasm`。
- JS 运行时仍以 `main.js` 和已有 `exports` 为插件对外接口；`main.js` 可以由 TS 构建生成。
- `ToolPkg.wasm.call(moduleId, exportName, args)` 已接入 native WASM runtime，当前 ABI 支持 `i32`、`i64`、`f32`、`f64` 标量参数和返回值。
- `i64` 结果以字符串返回；JS 传入 `i64` 时建议使用字符串，避免超过 JS safe integer 后丢精度。

TS facade 示例 `src/wasm/core.ts`：

```ts
export async function isPrime(n: number): Promise<boolean> {
  const result = await ToolPkg.wasm.call("core", "isPrime", [{ type: "i32", value: n }]);
  if (typeof result !== "number") {
    throw new Error("core.isPrime returned a non-number result");
  }
  return result === 1;
}
```

主入口示例 `src/main.ts`：

```ts
import { isPrime } from "./wasm/core";

export async function run(params: { n: number }) {
  return { is_prime: await isPrime(params.n) };
}
```

#### 3.2.5 Main 脚本注册

ToolPkg 的 UI 模块和生命周期钩子不再写在 `manifest` 里，而是由 `main` 脚本通过注册函数声明。

`main.js` 示例：

```javascript
const toolboxUI = require("./ui/windows_setup/index.ui.js").default;

function registerToolPkg() {
  ToolPkg.registerToolboxUiModule({
    id: "windows_setup",
    runtime: "compose_dsl",
    screen: toolboxUI,
    params: {},
    title: {
      zh: "Windows 一键配置",
      en: "Windows Quick Setup"
    }
  });

  ToolPkg.registerUiRoute({
    id: "windows_dashboard",
    route: "toolpkg:com.example.windows_bundle:ui:windows_dashboard",
    runtime: "compose_dsl",
    screen: toolboxUI,
    title: {
      zh: "Windows 面板",
      en: "Windows Dashboard"
    }
  });

  ToolPkg.registerNavigationEntry({
    id: "windows_dashboard_toolbox",
    route: "toolpkg:com.example.windows_bundle:ui:windows_dashboard",
    surface: "toolbox",
    title: {
      zh: "Windows 面板",
      en: "Windows Dashboard"
    }
  });

  ToolPkg.registerNavigationEntry({
    id: "windows_refresh_action",
    surface: "app_bar",
    icon: "Refresh",
    title: {
      zh: "刷新 Windows 信息",
      en: "Refresh Windows information"
    },
    action: refreshWindowsDashboard
  });

  ToolPkg.registerDesktopWidget({
    id: "windows_dashboard_widget",
    route: "toolpkg:com.example.windows_bundle:ui:windows_dashboard",
    render: "toolpkg:com.example.windows_bundle:ui:windows_dashboard_widget",
    title: {
      zh: "Windows 面板小组件",
      en: "Windows Widget"
    },
    subtitle: {
      zh: "点击打开面板",
      en: "Tap to open dashboard"
    }
  });

  ToolPkg.registerAppLifecycleHook({
    id: "windows_app_create",
    event: "application_on_create",
    function: onApplicationCreate
  });

  ToolPkg.registerMessageProcessingPlugin({
    id: "windows_message_processing",
    function: onMessageProcessing
  });

  ToolPkg.registerXmlRenderPlugin({
    id: "windows_xml_status",
    tag: "windows_status",
    function: onXmlRender
  });

  ToolPkg.registerInputMenuTogglePlugin({
    id: "windows_input_menu_toggle",
    function: onInputMenuToggle
  });

  return true;
}

function onApplicationCreate() {
  return { ok: true };
}

function onMessageProcessing(params) {
  return { matched: false };
}

function onXmlRender(params) {
  if (params.tagName !== "windows_status") {
    return { handled: false };
  }
  return { handled: true, text: "Windows status ready" };
}

function onInputMenuToggle(params) {
  if (params.action === "create") {
    return {
      toggles: [
        {
          id: "windows_mode",
          title: "Windows Mode",
          description: "Enable Windows mode",
          isChecked: false
        }
      ]
    };
  }
  if (params.action === "toggle" && params.toggleId === "windows_mode") {
    return { ok: true };
  }
  return { ok: false };
}

exports.registerToolPkg = registerToolPkg;
exports.onApplicationCreate = onApplicationCreate;
exports.onMessageProcessing = onMessageProcessing;
exports.onXmlRender = onXmlRender;
exports.onInputMenuToggle = onInputMenuToggle;
```

每个 ToolPkg 的 `registerToolPkg()` 会在独立的临时 JavaScript engine 中执行，注册状态不会跨包共享。主脚本注册必须在 60 秒内完成；同步死循环和超过时限的异步注册都会被终止，并将加载错误归属到当前包，扫描随后继续处理其他包。注册期间禁止调用 `ToolPkg.readResource(...)` 和 `ToolPkg.wasm.call(...)`，调用会立即抛出异常；模块加载仍可使用 `require/import`。

注册项字段：

| 注册函数 | 字段 | 必需 | 说明 |
|------|------|------|------|
| `ToolPkg.registerToolboxUiModule` | `id` | 是 | UI 模块唯一标识 |
| `ToolPkg.registerToolboxUiModule` | `runtime` | 否 | 运行时类型，默认 `compose_dsl` |
| `ToolPkg.registerToolboxUiModule` | `screen` | 是 | UI 模块函数（推荐 `import/require ... default` 后传入） |
| `ToolPkg.registerToolboxUiModule` | `params` | 否 | UI 模块初始化参数对象 |
| `ToolPkg.registerToolboxUiModule` | `title` | 否 | 模块标题（支持 `LocalizedText`） |
| `ToolPkg.registerUiRoute` | `id` | 是 | UI 路由唯一标识 |
| `ToolPkg.registerUiRoute` | `route` / `routeId` | 否 | 稳定路由 ID；不填时宿主按 `toolpkg:<toolpkg_id>:ui:<id>` 自动生成 |
| `ToolPkg.registerUiRoute` | `runtime` | 否 | 运行时类型，默认 `compose_dsl` |
| `ToolPkg.registerUiRoute` | `screen` | 是 | UI 模块函数 |
| `ToolPkg.registerUiRoute` | `params` | 否 | UI 模块初始化参数对象 |
| `ToolPkg.registerUiRoute` | `title` | 否 | 路由标题（支持 `LocalizedText`） |
| `ToolPkg.registerNavigationEntry` | `id` | 是 | 导航入口唯一标识 |
| `ToolPkg.registerNavigationEntry` | `route` | 依挂载面而定 | 已注册路由 ID，附件和嵌入式入口必填 |
| `ToolPkg.registerNavigationEntry` | `surface` | 是 | 取值见下方 `NavigationSurface` 表 |
| `ToolPkg.registerNavigationEntry` | `title` | 否 | 导航入口标题（支持 `LocalizedText`） |
| `ToolPkg.registerNavigationEntry` | `icon` | 否 | 图标名 |
| `ToolPkg.registerNavigationEntry` | `order` | 否 | 同一 surface 内排序值，越小越靠前 |
| `ToolPkg.registerDesktopWidget` | `id` | 是 | 小组件唯一标识 |
| `ToolPkg.registerDesktopWidget` | `route` / `routeId` | 是 | 已注册路由 ID |
| `ToolPkg.registerDesktopWidget` | `render` / `renderRouteId` | 否 | 小组件渲染所使用的 UI route；默认等于 `route` |
| `ToolPkg.registerDesktopWidget` | `title` | 否 | 小组件标题（支持 `LocalizedText`） |
| `ToolPkg.registerDesktopWidget` | `subtitle` | 否 | 小组件副标题（支持 `LocalizedText`） |
| `ToolPkg.registerDesktopWidget` | `description` | 否 | 小组件配置说明（支持 `LocalizedText`） |
| `ToolPkg.registerDesktopWidget` | `icon` | 否 | 图标名，供宿主配置页等场景使用 |
| `ToolPkg.registerDesktopWidget` | `order` | 否 | 排序值，越小越靠前 |
| `ToolPkg.registerAppLifecycleHook` | `id` | 是 | 生命周期钩子唯一标识 |
| `ToolPkg.registerAppLifecycleHook` | `event` | 是 | 生命周期事件名（见下方完整列表） |
| `ToolPkg.registerAppLifecycleHook` | `function` | 是 | 函数引用（支持箭头函数） |
| `ToolPkg.registerMessageProcessingPlugin` | `id` | 是 | 消息处理插件唯一标识 |
| `ToolPkg.registerMessageProcessingPlugin` | `function` | 是 | 函数引用（支持箭头函数） |
| `ToolPkg.registerXmlRenderPlugin` | `id` | 是 | XML 渲染插件唯一标识 |
| `ToolPkg.registerXmlRenderPlugin` | `tag` | 是 | 目标 XML 标签名 |
| `ToolPkg.registerXmlRenderPlugin` | `function` | 是 | 函数引用（支持箭头函数） |
| `ToolPkg.registerInputMenuTogglePlugin` | `id` | 是 | 输入菜单开关插件唯一标识 |
| `ToolPkg.registerInputMenuTogglePlugin` | `function` | 是 | 函数引用（支持箭头函数） |
| `ToolPkg.registerCoreCommand` | `id` | 是 | 斜杠命令唯一标识 |
| `ToolPkg.registerCoreCommand` | `name` | 是 | 命令名（不含 `/`，不得含空白） |
| `ToolPkg.registerCoreCommand` | `title` / `description` | 是 | 命令标题与描述（支持 `LocalizedText`） |
| `ToolPkg.registerCoreCommand` | `usage` | 是 | 命令用法说明，如 `/goal <objective>`；展示仍以 `usage` 为准 |
| `ToolPkg.registerCoreCommand` | `args` | 否 | 结构化参数声明数组，供命令补全使用；省略或为空表示传统命令，宿主继续解析 `usage`。每项含 `name`（参数名）、`required`（是否必需，缺省 `true`）、`options`（可选字面量列表）。示例：`args: [{ name: "objective", required: true, options: ["set", "edit", "pause"] }]`。若 `args` 与 `usage` 不一致，消费方优先采用 `args` |
| `ToolPkg.registerCoreCommand` | `function` | 是 | 函数引用（支持箭头函数） |

> **函数引用必须来自模块导出**：上表的 `function`（以及 `registerCoreCommand` 等注册的 `function`）必须传一个**已导出的函数**——可以是当前入口模块的导出（先 `exports.onX = onX`，再传 `onX`），也可以是 `require(...)` 引入模块的导出。直接传未导出的局部函数或内联箭头函数会报 `requires an exported ToolPkg function reference`。箭头函数本身可用，但同样要先导出再传入。

`ToolPkg.registerAppLifecycleHook` 支持的 `event`：

- `application_on_create`
- `application_on_foreground`
- `application_on_background`
- `application_on_low_memory`
- `application_on_trim_memory`
- `application_on_terminate`
- `activity_on_create`
- `activity_on_start`
- `activity_on_resume`
- `activity_on_pause`
- `activity_on_stop`
- `activity_on_destroy`

应用级前后台由宿主统一判断，插件只使用上面的 `registerAppLifecycleHook`：

| 事件 | 产品含义 |
| --- | --- |
| `application_on_create` | 当前 runtime 初始化；插件后启用时回放 |
| `application_on_foreground` | 主界面显示：桌面窗口显示且未最小化，移动端场景可见，Web 标签页可见 |
| `application_on_background` | 主界面收起：桌面最小化／隐藏／关闭后进程继续运行，移动端退后台，Web 标签页隐藏 |
| `application_on_terminate` | runtime 有机会报告的正常终止；系统强杀时不保证收到 |

失焦、输入法、系统弹窗、被其他窗口遮挡和插件辅助窗口都不改变应用级前后台。
注册激活时按创建、当前前台或后台的顺序回放，不回放过期的前台状态；重复状态不重复通知。
宿主尚未报告可见状态时不猜测前后台。`detached` 只代表 Flutter 视图分离，不代表 runtime 终止。
Android 的 `activity_*` 仍表达 Activity 事实；跨平台产品行为应使用 `application_*`。
普通插件不需要同时订阅 `registerHostEventHook` 的原始生命周期广播，也不需要按系统分别判断。

**Compose DSL 运行时**：
- 使用 JavaScript 编写声明式 UI
- 提供丰富的 UI 组件（Column, Row, Button, TextField 等）
- 支持状态管理和事件处理
- 可以调用工具和访问资源

##### 怎样查注册接口

以下方法都在 `ToolPkg` 上。打开随包的 `types/toolpkg.d.ts`，先查 `register…`，再沿 `definition` 跳到注册对象，沿 `function` 查看事件、载荷和返回类型。比如 `registerChatInputHook` 对应 `ChatInputHookRegistration` → `ChatInputHookHandler` → `ChatInputHookEvent` 和 `ChatInputHookReturn`。事件名在 `event.eventName`，数据在 `event.eventPayload`。注册函数返回 `void`，宿主在事件发生时才调用导出的处理函数并读取其结果。

##### 导航挂载面（NavigationSurface）

| 挂载面 | 用途 | 注册要求 |
| --- | --- | --- |
| `toolbox`、`main_sidebar_plugins`、`app_bar`、`system_assistant` | 工具箱、主侧栏、顶栏、系统助手 | 提供 `route` 或导出的 `action`。实际入口取决于宿主支持 |
| `chat_attachments` | 聊天附件选择 | 必须提供本包路由，不能提供 `action` |
| `chat_sidebar_tabs`、`chat_input_menu`、`chat_input_menu_sections`、`chat_message_after` | 聊天侧栏标签、输入菜单、菜单分区、消息下方 | 嵌入式页面，先注册本包的 Compose DSL 路由，只传 `route`，不传 `action` |
| `workspace`、`workspace_file`、`workspace_home` | 工作区标签、文件打开方式、工作区首页 | 同上。`workspace_file` 还要传 `params.extensions`，如 `["md", "txt"]`，非空、小写、无前导点且不重复 |

例如先用 `registerUiRoute` 声明页面，再用 `registerNavigationEntry` 将同一个路由挂到 `workspace`。页面内调用 `await ctx.navigate(route, args)` 将请求排入导航队列。再次打开同一工作区路由会聚焦已有标签并更新 `input`，页面用 `ctx.useState("input", {})` 读取参数。宿主提供的 `workspacePath` 和 `chatId` 单独传递。

##### 聊天界面与消息

| 需要做什么 | 注册方法 | 何时调用，如何处理 |
| --- | --- | --- |
| 在输入框上方嵌入页面 | `registerChatComposerSlot` | 传 `id`、`slot: "above_input"` 和导出的 `screen`。`order` 控制顺序，`keepAlive` 控制聊天打开期间是否保留页面 |
| 处理输入与提交 | `registerChatInputHook` | `input_changed`、`submit_requested`、`submitted` 分别对应编辑、请求提交、已提交。需要阻止或替换提交时处理 `submit_requested`。`ChatInputHookObjectResult.action` 可取 `Allow`、`Block`、`Replace`、`Consume` |
| 跟踪页面 | `registerChatViewHook` | 在 `view_opened`、`view_updated`、`view_closed` 读取可选的 `viewId`、`chatId` 和 `workspacePath`。关闭时释放本页面的订阅 |
| 创建、分支或截断历史 | `registerChatLifecycleHook` | 每包最多一个。`before_create` 读取 `creationKind` 和本包的 `sourceExtension`，`before_history_truncate` 读取 `firstDeletedMessageTimestamp`。用 `"chat" in event.eventPayload` 区分创建载荷。必须返回 `{ extension: 对象或 null }`，宿主确定所属包并等待结果 |
| 添加消息菜单项 | `registerChatMessageMenuItem` | 传 `id`、`title`、`function`，可用 `senders` 限定 `user` 或 `ai`。点击时从 `eventPayload.message` 读消息快照。需要对话框时先声明 `dialog.screen` 和 `dialog.title`，回调可返回 `{ dialog: { state } }` |
| 观察执行进度 | `registerChatRuntimeHook` | `state_changed` 的 `slot` 区分 `main` 和 `floating`，`state`、`toolName`、`progress` 描述执行进度 |
| 观察或呈现回复 | `registerChatResponseHook` | 在 `started` 返回 `{ observe: true }` 可只读观察。以 `chatId`、`messageTimestamp`、`variantIndex` 区分回复，`snapshot` 和 `finished` 提供 `parts`，`closed` 时清理。自定义呈现参见 `ResponsePresenter` 和 `ResponsePresentationDelta` |
| 改写保存文本 | `registerMessageTransformHook` | `before_persist` 返回替换字符串，空串清空，`null` 或 `undefined` 保留原文。宿主依次等待各处理函数，可通过 `isEdit` 区分编辑 |
| 仅改变显示 | `registerMessageStreamTransform` | 返回 `TextTransformBatch` 供宿主在生成和完整消息展示时应用。准备函数应允许重复执行，保存内容和模型历史保持原文 |
| 观察保存结果 | `registerChatMessageHook` | `message_persisted` 是已保存通知。要修改保存内容，使用上面的 `before_persist` |

下面的入口只在请求提交时把独立的 `/hello` 替换为问候语。输入过程中和提交后均不改写文本。

```ts
export function expandGreeting(event: ToolPkg.ChatInputHookEvent): ToolPkg.ChatInputHookReturn {
  if (event.eventName !== "submit_requested" || event.eventPayload.text !== "/hello") return;
  return { action: "Replace", text: "你好！" };
}

export function registerToolPkg(): void {
  ToolPkg.registerChatInputHook({ id: "greeting", function: expandGreeting });
}
```

##### Prompt、摘要与工具执行

| 阶段 | 注册方法 | 输入和结果 |
| --- | --- | --- |
| 处理模型输入 | `registerPromptInputHook` | `before_process`、`after_process` 对应处理前后，按阶段读取 `rawInput`、`processedInput`。独立估算跳过输入提交处理 |
| 准备历史 | `registerPromptHistoryHook`、`registerPromptEstimateHistoryHook` | 分别用于发送和独立估算。在 `before_prepare_history`、`after_prepare_history` 可返回 `PromptTurn[]` 或 `PromptHookObjectResult` |
| 组装系统提示 | `registerSystemPromptComposeHook` | `before_compose_system_prompt`、`compose_system_prompt_sections`、`after_compose_system_prompt`。可返回 `systemPrompt`，发送与估算共享 |
| 组装工具提示 | `registerToolPromptComposeHook` | `before_compose_tool_prompt`、`filter_tool_prompt_items`、`filter_tool_call_tools`、`after_compose_tool_prompt`。按阶段处理 `toolPrompt` 或 `availableTools`，发送与估算共享。过滤模型可见列表不限制实际工具执行 |
| 最终请求 | `registerPromptFinalizeHook`、`registerPromptEstimateFinalizeHook` | 分别处理发送和独立估算的 `before_finalize_prompt`、`before_send_to_model`。仅最终阶段可将 `modelParameters` 修改后以完整的 `modelParams` 列表返回 |
| 摘要 | `registerSummaryGenerateHook` | `before_prepare_summary_prompt`、`before_send_to_model`、`after_generate_summary`，按阶段读取 `summaryPrompt`、`summaryResult` 和 `metadata` |
| 工具执行策略与通知 | `registerToolLifecycleHook` | 在 `tool_call_intercept` 检查 `toolName` 和可能为 `null` 的 `runtimeContext`，可返回 `{ action: "allow" }` 或 `{ action: "block", reason }`。其余阶段见 `ToolLifecycleEventName`。展示用户审批用 `registerToolPermissionHook`，见文末 |

Prompt 回调省略字段表示保留，空字符串或空历史数组表示清空，`null` 或 `undefined` 表示不参与。需要让发送与独立估算得到相同处理时，为两组历史或最终请求钩子分别注册同一只读函数。估算回调中不要写入消息或推进任务。

下面的独立入口给非空的最终系统提示附加同一条要求。分别触发一次独立估算和一次真实发送，检查两条路径都只在 `before_send_to_model` 修改提示。

```ts
export function addSummaryHint(
  event: ToolPkg.PromptFinalizeHookEvent | ToolPkg.PromptEstimateFinalizeHookEvent
): ToolPkg.PromptHookObjectResult | void {
  const prompt = event.eventPayload.systemPrompt;
  if (event.eventName !== "before_send_to_model" || !prompt) return;
  return { systemPrompt: prompt + "\n请在答复末尾概括关键结论。" };
}

export function registerToolPkg(): void {
  ToolPkg.registerPromptFinalizeHook({ id: "hint-send", function: addSummaryHint });
  ToolPkg.registerPromptEstimateFinalizeHook({ id: "hint-estimate", function: addSummaryHint });
}
```

##### 跨包调用、清单扩展和后台事件

- **公开方法**。提供方用 `registerApi({ name, function })` 发布导出的异步函数，通过 `PublicApiEvent<T>.payload` 读取请求。`public_api` 指向可单独复制的 TypeScript 客户端。调用方在 `requires` 或 `optional_requires` 声明依赖，在运行阶段通过客户端调用 `ToolPkg.callDependency(packageId, methodName, payload)`。请求和结果须可用 JSON 表示。提供方未启用、版本不符或方法未公开时，处理 Promise 拒绝。同包不同引擎间通信用下节的 `ToolPkg.ipc`。
- **清单扩展**。提供方用 `registerManifestExtension({ key, function })` 注册字段处理函数。收到 `manifest_extension` 时根据 `sourceToolPkgId` 和 `extensionKey` 确认来源与字段，校验 `eventPayload.extension` 后再使用。工作流模板见 3.2.8。
- **宿主事件**。`registerHostEventHook` 有 `timer`、`interval`、`broadcast` 三种重载。按 `source` 选择对应的 `trigger.kind`，例如周期触发器用 `{ kind: "interval", intervalMs: 60000 }`。广播主题和载荷取自 `BroadcastTopic` 及相应注册类型。
- **模型提供方**。`registerAiProvider` 需要 `id` 和四个操作 `listModels`、`sendMessage`、`testConnection`、`calculateInputTokens`。从 `AiProviderRegistration` 查看各自的请求和结果类型。认证、用量和签到分别由可选的 `authMethods`、`usage`、`checkin` 描述。

#### 3.2.6 执行上下文、模块实例与 IPC

ToolPkg 运行时按执行来源分为四类上下文：

| 上下文 | 典型入口 | 用途 | 实例边界 |
|------|------|------|------|
| `main` | `manifest.main` 指向的包入口脚本 | ToolPkg 的包级逻辑：注册 hook、执行 hook、注册/处理包级 IPC、承载包级内存态 | 同一个 ToolPkg 容器共用一个包级 JS engine，内部 context key 形如 `toolpkg_main:<toolpkg_id>` |
| `ui` | `*.ui.js` 的 Compose DSL screen / action handler | 渲染界面、响应点击、读取 UI state | 每个 UI route、widget、XML render 实例有自己的 JS engine |
| `sandbox` | 独立工具脚本、子包工具脚本、调试脚本 | 执行一次性工具逻辑；可以通过 IPC 调用所属 ToolPkg 的 `main` | 按工具脚本执行链路管理 |
| `provider` | `ToolPkg.registerAiProvider(...)` 注册的 AI provider handler | 处理自定义 AI provider 的授权、模型列表、连接测试、发消息、token 估算、用量与签到 | 每个 ToolPkg provider 使用独立 JS engine，内部 context key 形如 `toolpkg_provider:<toolpkg_id>:<provider_id>` |

`manifest.main` 指向 ToolPkg 的包级入口脚本，这个入口脚本运行在 `main` 上下文。`main` 适合承载需要跨 UI、子包工具共享的内存态，例如当前会话状态、后台任务句柄、缓存和 IPC handler。

`ToolPkg.ipc` 的 `meta.currentRuntime` 使用这些字面量：

- `main`：ToolPkg 包级 main 上下文。
- `ui`：Compose DSL UI 上下文。
- `sandbox`：独立工具脚本、子包工具脚本、调试脚本上下文。
- `provider`：自定义 AI provider 上下文。

按照示例工程当前的 `tsconfig` 配置，可以在 TypeScript 源码中正常使用 ES `import` / `export` 语法；同步脚本编译后会输出 CommonJS 形式，运行时按 `require` 加载模块。

直接 `import` / `require` 共享模块时，运行时会在当前执行上下文内创建模块实例。也就是说，ToolPkg main 上下文和每个 UI 上下文各自导入同一个文件，会得到各自的一份实例；模块顶层变量不会自动跨上下文共享。

这不是错误，也不是不能用。纯函数、常量、类型辅助、i18n 文案解析这类无内存态模块适合直接导入：

```javascript
const { resolveText } = require("./shared/i18n.js");
```

但带内存态的模块需要特别注意：

```javascript
// shared/counter.js
let count = 0;

exports.inc = function () {
  count += 1;
  return count;
};
```

ToolPkg main 上下文导入一次、`ui/panel/index.ui.js` 再导入一次时，`count` 是两份。UI 里点按钮增加的值，不会自动改变 ToolPkg main 那份内存态。

跨上下文共享状态或调用能力时，请显式使用 `ToolPkg.ipc`：

```javascript
// manifest.main 指向的脚本顶层
let enabled = false;

ToolPkg.ipc.on("demo.get_state", async function () {
  return { enabled };
});

ToolPkg.ipc.on("demo.set_enabled", async function (payload) {
  enabled = payload.enabled === true;
  return { enabled };
});

function registerToolPkg() {
  return true;
}

exports.registerToolPkg = registerToolPkg;
```

```javascript
// ui/panel/index.ui.js
async function loadState() {
  const state = await ToolPkg.ipc.call("demo.get_state");
  return state.enabled;
}

async function setEnabled(enabled) {
  await ToolPkg.ipc.call("demo.set_enabled", { enabled });
}
```

需要调用指定 runtime 实例时，可以传第三个参数：

```javascript
await ToolPkg.ipc.call(
  "demo.refresh_panel",
  { reason: "settings_changed" },
  { targetRuntime: "ui", targetContextKey: panelContextKey }
);
```

`ToolPkg.ipc` 的基本语义：

- `ToolPkg.ipc.on(channel, handler)` 在当前上下文注册通道处理函数。
- `ToolPkg.ipc.call(channel, payload)` 保持原语义：非 main 上下文调用同包 ToolPkg main；main 上下文调用本地 handler。
- `ToolPkg.ipc.call(channel, payload, options)` 可指定 `targetRuntime` / `targetContextKey` 调用目标 runtime 实例。
- `payload` 和返回值应使用 JSON 可序列化数据：字符串、数字、布尔值、数组、普通对象和 `null`。
- 对象会按数据复制传输，不保留引用身份、原型、方法闭包或类实例。
- 同一个上下文内调用已注册通道会直接进入本地 handler。
- 指定 `ui`、`provider`、`sandbox` 目标时需要提供明确的 `targetContextKey`；目标不存在会直接报错。

判断准则：

- 只读常量、纯函数、文案解析：直接 `import`。
- 需要共享的内存态、缓存、当前会话状态、后台任务句柄：放在 ToolPkg main 逻辑里，通过 `ToolPkg.ipc` 访问。
- UI state 只服务当前界面展示：放在 `ctx.useState` / `ctx.useMemo`。

#### 3.2.7 Resources（资源文件）

资源文件可以是任意类型的文件，如图片、压缩包、配置文件等。

```json
{
  "key": "pc_agent_zip",
  "path": "resources/pc_agent/operit-pc-agent.zip",
  "mime": "application/zip"
}
```

也支持声明目录资源：

```json
{
  "key": "pc_agent_zip",
  "path": "resources/pc_agent/operit-pc-agent",
  "mime": "inode/directory"
}
```

| 字段 | 类型 | 必需 | 说明 |
|------|------|------|------|
| `key` | string | 是 | 资源的唯一键，用于在代码中引用 |
| `path` | string | 是 | 资源文件在 ZIP 包中的路径 |
| `mime` | string | 否 | 资源的 MIME 类型 |

**访问资源**：
- 在子包脚本中：通过 PackageManager API 访问
- 在 UI 模块中：通过 `ToolPkg.readResource(key)` 访问

目录资源说明：
- 当 `mime` 是目录类型（如 `inode/directory`、`vnd.android.document/directory`）时，`ToolPkg.readResource(key)` 会先将该目录压缩成 zip，再返回这个 zip 的临时文件路径。
- 如果没有显式传 `outputFileName`，目录资源默认会自动补上 `.zip` 后缀。

**包 LOGO**：
- 顶层 `logo` 填写 `resources` 中某个**文件**资源的 `key`（不区分大小写），不能是目录资源。
- 支持 SVG、PNG、JPEG 和 WebP，按 `mime` 或文件扩展名识别。引用不存在的 key、目录资源或其它格式会导致包加载失败。
- LOGO 显示在宿主的扩展列表中。发布到市场时，发布页读取 `manifest.logo` 指向的文件，把它作为独立的 Release 资产随插件包一起上传，文件名为 `<插件包资产名去掉扩展名>.logo.<svg|png|jpg|webp>`，单个文件不超过 512 KiB。
- 没有声明 `logo` 的包仍可发布，发布页会在提交前提示补上。官方建议每个插件都提供 LOGO。

#### 3.2.8 Workflow Templates（工作流模板）

工作流插件 `com.operit.workflow` 通过 `registerManifestExtension` 处理依赖方的 `workflow_templates`。贡献模板的包在 `requires` 中声明该插件，并在 `resources` 中提供模板文件。

示例：

```json
{
  "requires": [{ "id": "com.operit.workflow" }],
  "workflow_templates": [
    {
      "id": "quick_chat_workflow",
      "display_name": {
        "zh": "快速对话工作流",
        "en": "Quick Chat Workflow"
      },
      "description": {
        "zh": "手动触发后自动启动聊天并发送一条引导消息。",
        "en": "Starts a chat and sends a guidance message after a manual trigger."
      },
      "resource_key": "demo_workflow_template"
    }
  ]
}
```

字段说明：

| 字段 | 类型 | 必需 | 说明 |
|------|------|------|------|
| `id` | string | 是 | 模板唯一标识，在当前 ToolPkg 内必须唯一 |
| `display_name` | LocalizedText | 否 | 模板显示名称 |
| `description` | LocalizedText | 否 | 模板描述 |
| `resource_key` | string | 是 | 指向 `resources` 中某个文件资源 |

要求：
- `resource_key` 必须引用一个文件资源，不能是目录资源
- 文件内容必须是可被宿主反序列化的 `Workflow` JSON
- 节点建议保留 `__type`，以便和宿主当前的 `kotlinx.serialization` 结构稳定对齐

导入行为：
- 宿主导入时会重新生成工作流 `id`
- 执行统计字段会被重置
- 导入成功后会落库成正式 `Workflow`

#### 3.2.9 Workspace Templates（工作区模板）

ToolPkg 也可以通过 `manifest` 注册工作区模板。注册后，模板会出现在宿主当前的“工作区 -> 创建默认”入口里，也会显示在包管理的详情弹窗中。

示例：

```json
{
  "resources": [
    {
      "key": "demo_workspace_template",
      "path": "resources/workspaces/quick_start",
      "mime": "inode/directory"
    }
  ],
  "workspace_templates": [
    {
      "id": "quick_start_workspace",
      "display_name": {
        "zh": "快速开始工作区",
        "en": "Quick Start Workspace"
      },
      "description": {
        "zh": "包含 .operit/config.json 的最小工作区模板。",
        "en": "A minimal workspace template containing .operit/config.json."
      },
      "resource_key": "demo_workspace_template",
      "project_type": "template_try"
    }
  ]
}
```

字段说明：

| 字段 | 类型 | 必需 | 说明 |
|------|------|------|------|
| `id` | string | 是 | 模板唯一标识，在当前 ToolPkg 内必须唯一 |
| `display_name` | LocalizedText | 否 | 模板显示名称 |
| `description` | LocalizedText | 否 | 模板描述 |
| `resource_key` | string | 是 | 指向 `resources` 中某个目录资源 |
| `project_type` | string | 否 | 传给宿主 UI 展示的项目类型标签 |

要求：
- `resource_key` 必须引用一个目录资源，常见 `mime` 可写 `inode/directory` 或 `application/x-directory`
- 目录内容里必须包含 `.operit/config.json`
- 宿主导入时会把整个目录复制到当前 chat 的 workspace 目录

建议目录结构：

```text
resources/
  workspaces/
    quick_start/
      .operit/
        config.json
      README.md
      src/
        ...
```

参考实现应按 [插件创作流程](./PLUGIN_CREATION_WORKFLOW.md) 提供的 VFS 入口查找当前已安装插件。选择实际声明了 `workflow_templates`、`workspace_templates` 或目录资源的包，读取其 manifest 和随包源码；没有对应安装包时，以本指南的格式和当前类型定义为准。

## 4. 创建 ToolPkg

### 4.1 手动创建

**步骤 1：准备文件结构**

```bash
my_toolpkg/
├── manifest.json
├── packages/
│   └── my_tool.js
├── ui/
│   └── my_ui/
│       └── index.ui.js
└── resources/
    └── icon.png
```

**步骤 2：编写 manifest.json**

参考第 3 节的示例编写清单文件。

**步骤 3：编写子包脚本**

子包脚本必须包含 `METADATA` 块，参考 [SCRIPT_DEV_GUIDE.md](./SCRIPT_DEV_GUIDE.md)。

**步骤 4：创建根目录正确的 ToolPkg 归档**

通过统一文件工具创建 ZIP 格式的 `.toolpkg` 成品。下列参数是经核验的 VFS 地址，不是未经映射的终端或本机路径：

```typescript
// Both paths must be verified VFS addresses; the output stays outside the source.
await Tools.Files.zip(sourceVfsPath, artifactVfsPath, false);
```

第三个参数 `false` 表示不保留源码目录自身作为顶层目录，保证 `manifest.json` 或 `manifest.hjson` 位于归档根目录。归档包含清单引用的 JavaScript、UI 和资源，同时保留 TypeScript 源码、tsconfig 与必要的开发说明。输出文件放在源码目录之外，检查成品扩展名与内容。

### 4.2 主仓库的内置资源同步

以下仅适用于贡献 Operit 主仓库，不是安装后的 Skill 自带命令。源码位于 `plugins/packages/buildin/` 和 `plugins/packages/external/`；资源同步脚本为 `plugins/tools/sync_plugin_packages.py`。

在已经配置的项目 Python 虚拟环境中，从仓库根目录运行：

```bash
# 查看计划，不写入资源
python plugins/tools/sync_plugin_packages.py --source runtime --dry-run --no-hot-reload

# 构建并同步内置与 external 资源
python plugins/tools/sync_plugin_packages.py --source runtime --no-hot-reload
```

同步脚本会生成当前 SDK 类型、按包的构建契约处理源码，并更新 `core/crates/runtime/application/assets/plugins/buildin/` 与 `external/`。此步骤服务于应用资源构建，不等于向正在运行的应用安装插件。独立插件项目按自身的构建契约生成成品，再使用 `package import` 安装。

## 5. 子包脚本开发

### 5.1 基本结构

子包脚本必须遵循标准的脚本格式，包含 `METADATA` 块：

```javascript
/* METADATA
{
    "name": "windows_control",
    "api_version": "2.0.1",
    "description": {
        "zh": "通过 HTTP 调用 Operit PC Agent 控制 Windows 电脑",
        "en": "Control a Windows PC through Operit PC Agent over HTTP"
    },
    "enabledByDefault": false,
    "env": [
        {
            "name": "WINDOWS_AGENT_BASE_URL",
            "description": {
                "zh": "Operit PC Agent 地址",
                "en": "Operit PC Agent URL"
            },
            "required": true
        }
    ],
    "tools": [
        {
            "name": "windows_exec",
            "description": {
                "zh": "在 Windows 上执行命令",
                "en": "Execute commands on Windows"
            },
            "parameters": [
                {
                    "name": "command",
                    "description": {
                        "zh": "要执行的命令",
                        "en": "Command to execute"
                    },
                    "type": "string",
                    "required": true
                }
            ]
        }
    ]
}
*/

/// <reference path="../../types/v201/index.d.ts" />

const WindowsControl = (function () {
    async function wrap(func, params) {
        try {
            const result = await func(params);
            complete(result);
        } catch (error) {
            complete({ success: false, message: error.message });
        }
    }

    async function windows_exec(params) {
        const { command } = params;
        // 实现逻辑...
        return { success: true, output: "..." };
    }

    return {
        windows_exec: (params) => wrap(windows_exec, params),
    };
})();

exports.windows_exec = WindowsControl.windows_exec;
```

### 5.2 多语言支持

子包脚本的 `METADATA` 中的所有文本字段都支持多语言：

- `description`：包描述
- `tools[].description`：工具描述
- `tools[].parameters[].description`：参数描述
- `env[].description`：环境变量描述

### 5.3 环境变量

子包可以声明所需的环境变量：

```json
"env": [
    {
        "name": "API_KEY",
        "description": { "zh": "API 密钥", "en": "API Key" },
        "required": true
    },
    {
        "name": "TIMEOUT",
        "description": { "zh": "超时时间", "en": "Timeout" },
        "required": false,
        "defaultValue": "30000"
    }
]
```

### 5.4 Java / Kotlin Bridge 返回值与自动类型转换

本节仅适用于已提供 Java Bridge 的 host，不代表所有宿主都具备 Java 或 Android 类。

如果子包里用到了 `Java.type(...)` / `Java.xxx.yyy` 这一套桥接，最需要记住的是：

- **桥接会把很多 Java 类型自动归一成 JS 常用结构。**

尤其是下面这些返回值，不要再按 Java 容器 API 去写：

| Java / Kotlin 返回值 | JS 侧实际使用方式 |
|------|------|
| `List` / `Set` / 其他 `Iterable` | 当普通数组用：`length`、索引、`map/filter` |
| Java 数组 / `JSONArray` | 当普通数组用 |
| `Map` / `JSONObject` | 当普通对象用 |
| `String` / `char` | 当字符串用 |
| Java 方法返回的 `CharSequence` 值 | 可按字符串用 |
| `Enum` / `Class<?>` | 当字符串用 |
| 普通 Java / Kotlin 对象 | 当 Java 实例代理用，可继续调方法 / 读写字段 |

典型误区：

```javascript
const items = someJavaApi.listSomething();

items.size(); // 不要这样写
items.get(0); // 不要这样写

items.length; // 对
items[0];     // 对
```

反过来，JS 传给 Java / Kotlin 时也会自动做一轮适配：

- JS 数组可自动转 Java 数组 / `Collection` / `JSONArray`
- plain object 可自动转 `Map` / `JSONObject`
- plain object 或 `Java.implement(...)` 结果在目标是接口时可自动转接口代理
- Java 实例代理会自动还原成原始 Java 对象

补充建议：

- 上表描述的是**Java/Kotlin 方法返回值**的归一化结果；如果你自己 `new Java.java.lang.StringBuilder()`、`new Java.java.util.ArrayList()`，拿到的仍然是 Java 实例代理。
- Java 实例代理默认推荐 `obj.method()` 语法糖；运行时会优先把实例成员按方法解释。
- `obj.call('method', ...)` 仍然可用，但主要用于极少数字段/方法同名冲突或调试场景。
- `Java.implement(...)` 的 JS 回调会回到 QuickJS 运行时线程执行，不等于把 JS 逻辑真正挪到 Java 子线程。

调用签名见 Skill 的 `types/java-bridge.d.ts`。Java/Kotlin Bridge 需要对应 host 支持，不是跨平台文件、网络或终端接口。

## 6. UI 模块开发

### 6.1 Compose DSL 简介

Compose DSL 是一种基于 JavaScript 的声明式 UI 框架，灵感来自 Jetpack Compose。

UI 模块分发普通、可读的 CommonJS JavaScript，保留 `ctx.UI.*` 声明、业务函数与事件回调。TypeScript 只需转换为这种 JS，Compose 编译与缓存由运行时负责。不要将 Compose 内部预编译产物作为插件示例或用户编辑入口；用户修改 JS 后按插件更新流程重新打包和导入。

**特点**：
- 声明式语法
- 组件化设计
- 状态管理
- 事件处理

### 6.2 基本示例

```javascript
/// <reference path="../../types/v201/index.d.ts" />

function Screen(ctx) {
    // 状态管理
    const [url, setUrl] = ctx.useState('url', '');
    const [token, setToken] = ctx.useState('token', '');

    // 事件处理
    async function handleConnect() {
        const result = await ctx.callTool('windows_control:windows_test_connection', {
            base_url: url,
            token: token
        });

        if (result.success) {
            await ctx.showToast('连接成功！');
        } else {
            await ctx.showToast('连接失败：' + result.error);
        }
    }

    // UI 布局
    return ctx.UI.Column({ padding: 16 }, [
        ctx.UI.Text({ text: 'Windows Agent 配置', fontSize: 20, bold: true }),
        ctx.UI.Spacer({ height: 16 }),

        ctx.UI.TextField({
            value: url,
            onValueChange: setUrl,
            label: 'Agent 地址',
            placeholder: 'http://192.168.1.8:58321'
        }),
        ctx.UI.Spacer({ height: 8 }),

        ctx.UI.TextField({
            value: token,
            onValueChange: setToken,
            label: 'Token',
            placeholder: '输入 Token'
        }),
        ctx.UI.Spacer({ height: 16 }),

        ctx.UI.Button({
            text: '测试连接',
            onClick: handleConnect
        })
    ]);
}

exports.default = Screen;
```

### 6.3 可用组件

#### 布局组件
- `Column`：垂直布局
- `Row`：水平布局
- `Box`：容器
- `Spacer`：间距
- `LazyColumn`：可滚动列表

#### 基础组件
- `Text`：文本
- `TextField`：文本输入框
- `Button`：按钮
- `IconButton`：图标按钮
- `Switch`：开关
- `Checkbox`：复选框
- `Card`：卡片
- `Icon`：图标
- `AiChat`：不含工作区的可嵌入 AI 聊天控件
- `AdaptiveSidePanel`：宽屏可拖拽分栏、手机覆盖层的自适应侧边控件

#### 宿主挂载与嵌入

`surface: "app_bar"` 会将导航入口渲染为宿主顶部栏的图标按钮。入口可声明 `action` 执行主脚本函数，也可声明 `route` 打开已注册页面。

`AdaptiveSidePanel` 使用 `content` 作为主内容、`side` 作为侧栏内容；`open` 与 `onOpenChanged` 由插件状态管理。`AiChat` 提供当前主聊天运行时的消息列表和输入区，不包含工作区。

```javascript
function Screen(ctx) {
    const [sideOpen, setSideOpen] = ctx.useState('sideOpen', true);

    return ctx.UI.AdaptiveSidePanel({
        open: sideOpen,
        onOpenChanged: setSideOpen,
        side: ctx.UI.Column({ padding: 16 }, [
            ctx.UI.Text({ text: 'Plugin side panel' })
        ])
    }, ctx.UI.AiChat());
}

exports.default = Screen;
```

#### 进度组件
- `LinearProgressIndicator`：线性进度条
- `CircularProgressIndicator`：圆形进度条

### 6.4 Context API

UI 模块通过 `ctx` 对象访问各种功能：

#### 状态管理
```javascript
const [value, setValue] = ctx.useState('key', initialValue);
const memoValue = ctx.useMemo('key', () => computeValue(), [deps]);
```

#### 工具调用
```javascript
const result = await ctx.callTool('package:tool_name', { param: value });
```

#### 环境变量
```javascript
const apiKey = ctx.getEnv('API_KEY');
await ctx.setEnv('API_KEY', 'new_value');
await ctx.setEnvs({ API_KEY: 'value1', TOKEN: 'value2' });
```

#### 资源访问
```javascript
const filePath = await ToolPkg.readResource('resource_key');
```

#### 包管理
```javascript
const isImported = await ctx.isPackageImported('package_name');
await ctx.importPackage('package_name');
await ctx.removePackage('package_name');
await ctx.usePackage('package_name');
const packages = await ctx.listImportedPackages();
```

#### 工具名解析
```javascript
const toolName = await ctx.resolveToolName({
    packageName: 'my_package',
    subpackageId: 'my_subpackage',
    toolName: 'my_tool',
    preferImported: true
});
```

#### UI 交互
```javascript
await ctx.showToast('消息内容');
const routes = ctx.listRoutes?.() ?? [];
const hostRoutes = ctx.getHostRoutes?.() ?? [];
await ctx.navigate('native.settings', {});
ctx.reportError(error);
```

`ctx.navigate(route, args?)` 现在会触发真实路由跳转。
`ctx.listRoutes()` 会返回当前可导航路由列表（包含 `routeId`、`runtime` 等字段）。
`ctx.getHostRoutes()` 只返回宿主 Native 路由，便于插件显式发现可用原生页面。
Native 路由 ID 命名规则：`native.<Screen对象名的snake_case>`，例如 `Screen.Toolbox -> native.toolbox`。

#### 文件选择

`ctx.openFilePicker(options?)` 仅使用 `picker` 指定选择来源。未传入 `picker` 时打开文档选择器。

```javascript
const images = await ctx.openFilePicker({
    picker: 'photo',
    allowMultiple: true
});
```

- `document`：接受任意文件，支持 `allowMultiple`。
- `photo`、`video`、`media`：分别限制为图片、视频、图片与视频，支持 `allowMultiple`。

该 API 通过 Flutter `file_selector` 在 Android、iOS、Linux、macOS、Windows、Web 和 OpenHarmony 使用各平台的文件选择器。不适用于该 `picker` 的选项会直接报错。结果提供平台文件路径或浏览器对象 URL。

#### 文件保存

`ctx.saveFile(options)` 将 UTF-8 文本交给宿主的跨平台文件保存服务，由用户在系统保存界面选择位置。

```javascript
const saved = await ctx.saveFile({
    suggestedName: 'character.json',
    content: characterJson,
    mimeType: 'application/json',
    extensions: ['json']
});
if (saved.cancelled) return;
```

`suggestedName` 是文件名，不能包含目录；`extensions` 不带点号。只有文件保存完成才会返回 `cancelled: false`。用户取消返回 `cancelled: true`、`path: null`，保存失败直接拒绝 Promise。插件不需要获取或写入目标 VFS 路径。

兼容说明：

- `ToolPkg.registerToolboxUiModule(...)` 仍然保留。
- 宿主内部会把它自动映射为：
  - 注册一个 `compose_dsl` UI route
  - 自动挂载一个 `toolbox` 导航入口
- 旧接口不会自动创建主侧边栏插件入口；若需要主侧边栏插件入口，请额外调用 `ToolPkg.registerNavigationEntry(...)` 并使用 `surface: "main_sidebar_plugins"`。

#### 其他
```javascript
const locale = getLang(); // 'zh' 或 'en'
const text = ctx.formatTemplate('Hello {name}!', { name: 'World' });
const packageName = ctx.getCurrentPackageName();
const toolPkgId = ctx.getCurrentToolPkgId();
const moduleId = ctx.getCurrentUiModuleId();
const spec = ctx.getModuleSpec();
```

## 7. 资源文件管理

### 7.1 添加资源

在 `manifest.json` 中声明资源：

```json
"resources": [
    {
        "key": "icon",
        "path": "resources/icon.png",
        "mime": "image/png"
    },
    {
        "key": "config",
        "path": "resources/config.json",
        "mime": "application/json"
    }
]
```

### 7.2 访问资源

**在 UI 模块中**：
```javascript
const iconPath = await ToolPkg.readResource('icon');
// iconPath 是资源文件在设备上的临时路径
```

如果 `icon` 对应的是目录资源，返回值会是运行时临时生成的 zip 文件路径。

**在子包脚本中**：通过本 Skill 的 `types/toolpkg.d.ts` 查看该执行上下文允许使用的 `ToolPkg` 接口；不要假定所有上下文共享主入口的全局状态。

## 8. 部署和分发

### 8.1 内置包

贡献主项目时，通过第 4.2 节的同步脚本生成 `core/crates/runtime/application/assets/plugins/buildin/` 和 `external/` 中的资源。应用构建会嵌入这些资源；内置资源同步不是运行时安装命令。

### 8.2 外部包

用户可在包管理中选择“导入包”并选择成品文件。AI 通过 `operit_editor` 执行以下命令，每行是一次工具调用的参数。

```jsonl
{"args":"package import '<artifact_host_path>'"}
{"args":"package enable <package_id>"}
{"args":"package list"}
```

路径必须由当前 runtime 的 FileSystemHost 实际可读，不指定应用私有目录或某个平台的存储目录。核对导入结果、真实启用状态和对应应用场景。普通本地外部 `.toolpkg` 可按相同 ID 直接再次导入更新；流程见 [插件创作流程第 5 节](./PLUGIN_CREATION_WORKFLOW.md#5-同-id-的修改与更新)。

更新保留原配置、安装位置及既有成员启用状态，新增子包默认关闭。其他容器、独立包或子包的重名冲突仍拒绝；固定安装范围与已有 scope 冲突时不能更新。内置、市场及随应用包继续使用各自既有流程。正常更新不先执行 `package delete`，显式卸载仍按现有规则删除普通本地安装的配置。

### 8.3 版本管理

建议使用语义化版本号：
- `MAJOR.MINOR.PATCH`（如 `1.2.3`）
- MAJOR：不兼容的 API 变更
- MINOR：向后兼容的功能新增
- PATCH：向后兼容的问题修复

## 9. 最佳实践

### 9.1 命名规范

- **toolpkg_id**：使用反向域名格式，如 `com.operit.windows_bundle`
- **subpackage id**：使用小写字母和下划线，如 `windows_control`
- **resource key**：使用小写字母和下划线，如 `pc_agent_zip`
- **ui_module id**：使用小写字母和下划线，如 `windows_setup`

### 9.2 文件组织

```
my_toolpkg/
├── manifest.json              # 清单文件
├── packages/                  # 子包目录
│   ├── tool1.js
│   └── tool2.js
├── ui/                        # UI 模块目录
│   ├── setup/
│   │   └── index.ui.js
│   └── dashboard/
│       └── index.ui.js
├── resources/                 # 资源目录
│   ├── images/
│   │   └── icon.png
│   └── data/
│       └── config.json
└── i18n/                      # 国际化目录（可选）
    ├── zh-CN.js
    └── en-US.js
```

### 9.3 多语言支持

- 所有面向用户的文本都应提供多语言版本
- 至少提供中文（`zh`）和英文（`en`）
- 使用 `default` 键作为默认文本

### 9.4 资源优化

- 压缩图片和其他资源文件
- 避免包含不必要的文件
- 使用合适的 MIME 类型

### 9.5 错误处理

- 在子包脚本中使用 `try-catch` 捕获错误
- 在 UI 模块中使用 `ctx.reportError()` 报告错误
- 提供清晰的错误消息

### 9.6 测试

- 在打包前测试所有子包脚本
- 测试 UI 模块的各种交互场景
- 验证资源文件可以正确访问
- 测试多语言切换

## 10. 故障排查

### 10.1 常见问题

**问题 1：包无法导入**
- 检查 `manifest.json` 格式是否正确
- 确认 `toolpkg_id` 是否唯一
- 验证 ZIP 文件结构是否正确

**问题 2：子包无法加载**
- 检查 `entry` 路径是否正确
- 确认脚本文件包含有效的 `METADATA`
- 查看应用日志获取详细错误信息

**问题 3：资源无法访问**
- 检查资源 `key` 是否正确
- 确认资源 `path` 在 ZIP 中存在
- 验证资源文件没有损坏

**问题 4：UI 模块不显示**
- 检查 `main.js` 是否导出 `registerToolPkg`
- 检查是否调用了 `ToolPkg.registerToolboxUiModule(...)`
- 确认 `runtime` 类型正确
- 确认 `screen` 传的是已导入的模块函数（例如 `const ui = require(...).default`）
- 验证 UI 脚本语法正确

**问题 5：注册命令/钩子报 `requires an exported ToolPkg function reference`**
- 原因：传给 `function` 的处理函数没有从模块导出（传了未导出的局部函数或内联箭头函数）。
- 修复：先把处理函数导出，再传入该导出引用：
  ```javascript
  function onHello(event) { return { stdout: "hi" }; }
  exports.onHello = onHello;
  ToolPkg.registerCoreCommand({ id: "hello", name: "hello", function: onHello });
  ```
- 箭头函数同样要先导出（`exports.onHello = (event) => { ... }`）再传入。

### 10.2 调试技巧

1. 核验归档根目录包含 manifest，清单中每个入口、资源与模块文件存在。解析 JSON/HJSON 并检查 API 版本，不把外层目录误打入归档。
2. 在导入后查看 `package show` 和 `package list` 的实际结果，核对工具名与真实启用状态。
3. 用 `log package`、`log show` 和 `log path` 查看当前 runtime 日志；不要依赖某个平台的日志命令。
4. 将不确定的工具逻辑隔离成最小测试包，通过正式的导入与执行入口验证。日志保留原始错误，不通过猜字符串宣称成功。

### 10.3 同 ID 的迭代测试

普通本地外部 `.toolpkg` 可使用同一个 `package import` 命令原地更新；这不提供任意同名包覆盖或通用热更新。完整步骤见 [当前版本插件创作流程](./PLUGIN_CREATION_WORKFLOW.md#5-同-id-的修改与更新)：

1. 完成新成品构建与归档核验，保存源码和需要保留的旧成品。
2. 核对既有安装位置、容器与子包的名称及启用状态，并取得更新授权。
3. 直接执行 `package import`，检查新版本导入结果；失败时核对旧版本回滚结果，保留错误，不自动删除重装。
4. 确认原配置、安装位置及既有成员状态保持，新增子包仍关闭，再在对应应用场景重新测试。

ToolPkg 涉及 main、子包、UI、hook 与 provider 等上下文，单次执行一个函数不能替代安装与场景验证。任一步出现错误停止定位，不改包 id 或自动执行其他安装流程。

## 11. 按需查阅已安装插件

本套件不复制插件示例或维护归档文件索引。AI 从 `/operitapp/data/extensions/device/packages/` 与 `/operitapp/data/extensions/space/packages/` 自行列举用户安装的插件，并按需读取 `/operitapp/data/cache/toolpkg/` 中已有的 ToolPkg 缓存。缓存可能不存在或过期，应与实际安装文件核验，不能当作完整安装列表。

需要查看某个归档而没有可读缓存时，只将选中的 `.toolpkg` 解压到独立临时目录，不覆盖运行缓存或批量解压其他包。按所选插件实际附带的 manifest、`package.json` 和源码确定构建方式；成品未附带源码时明确说明，不把它当作完整开发项目。完整步骤见 [插件创作流程](./PLUGIN_CREATION_WORKFLOW.md)。

## 12. 参考资料

安装后的 Skill 可直接阅读：

- [当前版本插件创作流程](./PLUGIN_CREATION_WORKFLOW.md)：环境核验、首次安装、同 ID 更新、测试与发布。
- [脚本开发指南](./SCRIPT_DEV_GUIDE.md)：元数据、工具接口与 TypeScript 项目配置。
- Skill 的 `types/toolpkg.d.ts`、`types/compose-dsl.d.ts` 和其他 `types/*.d.ts`：当前公共接口。

贡献主项目时，对应 Rust 源码位于：

- `core/crates/command/core/src/commands/package.rs`：包命令。
- `core/crates/tool/services/src/tools/packTool/RuntimePackageManager.rs`：运行时包管理。
- `core/crates/plugin/sdk/src/toolpkg/ToolPkgParser.rs`：ToolPkg 解析。
- `core/crates/runtime/application/build.rs`：内置包与 Skill 附件的资源嵌入。

## 13. 更新日志

### v1.0.0 (2024-02-14)
- 初始版本
- 支持子包、UI 模块、资源文件
- 支持多语言
- 提供 Compose DSL UI 框架


## 桌面小部件与通用悬浮窗

`ToolPkg.registerDesktopWidget` 是桌面小部件注册接口。桌宠和其他实时悬浮工具使用独立的 `ToolPkg.ui.floatingWindows` 窗口控制接口，内容复用已注册的 Compose UI 路由。方法、平台能力、权限与生命周期见 [通用悬浮窗](../FLOATING_WINDOWS.md)。

工具审批界面可用 `ToolPkg.registerToolPermissionHook({ id, function })` 监听
`requests_changed`，直接读取 `event.eventPayload.requests`；也可用独立于 UI 的
`ToolPkg.toolPermissions.list()` 查询当前待审批请求。
在用户点击时调用 `ToolPkg.toolPermissions.respond(chatId, requestId, result)`，
`result` 为 `allow`、`deny` 或 `allow_session`；持续批准按当前 runtime 运行范围生效。
审批插件必须已启用且注册该 hook。聊天内卡片和插件共用请求，首次成功处理后同步移除，
取消和超时同样通知。完整契约见 [工具审批呈现接口](../TOOL_PERMISSIONS.md)。
