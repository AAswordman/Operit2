# ToolPkg 类型声明

按插件 `api_version` 选择一个目录。将该目录里的 `index.d.ts` 和 `quickjs-runtime.d.ts` 加入 TypeScript 项目，源码中显式导入的类型也使用同一个版本目录。

| `api_version` | 类型目录 | Compose WebView |
| --- | --- | --- |
| `1.0.0`、`1.0.1` | [v100](v100/README.md) | Operit1 上游声明，版本差异由各接口的 `@since` 标记说明 |
| `2.0.0` | [v200](v200/README.md) | 控制命令返回 `void`，`getState()` 同步读取快照 |
| `2.0.1` | [v201](v201/README.md) | 控制命令返回 `Promise`，`getState()` 异步读取 Host 状态 |

新建插件使用 `2.0.1`。SDK 生成器更新 `v201`，`v200` 保存已发布版本的声明。
