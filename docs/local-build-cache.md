# 本地构建缓存

日常仍在 `apps/flutter/app` 运行 `fvm flutter run`。原生构建调用插件同步和
`tools/build_scripts/cargo_build.py`；`build_scripts` 使用相同的缓存维护规则。

## 减少重复工作

- SDK 代码生成器和插件解析测试默认使用 `core/target`；Flutter 桥使用自己的
  `apps/flutter/native/operit-flutter-bridge/target`。两个工作区具有独立的锁文件，
  `operit-plugin-theme` 同时生成 `rlib` 和 `cdylib`，其中不带哈希的库文件会在共用
  输出目录时互相覆盖，造成依赖类型不一致。显式设置的 `CARGO_TARGET_DIR` 仍由调用者
  控制，应为这两个工作区分别指定目录。
- 插件同步统一使用项目的 Cargo 编译参数与路径映射。宿主代码生成不继承交叉编译的目标和 Rust flags。
- 脚本型插件按源码、资源、依赖锁文件、共享类型和完整 `dist` 输出校验缓存。
  缓存有效时跳过依赖安装和打包；删除或修改输出后会重建。
- 普通 ToolPkg 复用输入和输出内容签名。复制资源和生成 ZIP 时只替换内容发生变化的文件，
  避免相同内容的新时间戳触发 Cargo 或 Flutter 重建。插件解析验证仍在同步时执行。
- Windows 的插件同步依赖排除 `dist`、`.out` 和同步状态文件；Flutter hook 也不遍历插件 `dist`。
- 开发构建使用 `debug = 1`，保留函数名、源文件位置与回溯所需的行号表，减少完整类型调试信息。
  需要完整变量和类型调试信息时，显式设置 `CARGO_PROFILE_DEV_DEBUG=2` 和
  `CARGO_PROFILE_TEST_DEBUG=2`。切换参数需要重建相应 Rust 产物。

首次使用新参数仍需构建新产物；之后才能比较相同源码、相同参数下的重复构建耗时。

## 自动维护与手动检查

插件同步和 Cargo 包装入口在构建开始前触发维护，每个仓库至多每小时执行一次。
维护范围是 `core/target`、`apps/cli/target`、Flutter 桥的 `target` 和仓库根 `target` 下的
`debug/incremental`、`release/incremental`。这些目录只保存可重建的 Rust 增量状态。

每个 profile 的默认容量预算为 **4 GiB**，也会淘汰超过 **14 天未修改**的增量状态。
按修改时间从旧到新回收整个 crate 缓存，最近一小时生成的状态受保护，所以预算是软上限。
可通过 `OPERIT_BUILD_CACHE_GIB` 调整自动维护预算。

维护取得 Cargo 自身的 profile 构建锁后才会删除，遇到正在构建的 profile 会跳过，
不会等待它结束。删除前校验路径，拒绝重定向的 target 根目录和待清理缓存中的链接。
不会删除 `deps`、构建脚本输出、可执行程序、符号文件、发布包、SDK、依赖下载或业务数据。
这不是整个仓库的容量上限。

在仓库根目录预览：

```powershell
.\.venv\Scripts\python.exe tools/build_scripts/build_cache.py
```

立即执行维护：

```powershell
.\.venv\Scripts\python.exe tools/build_scripts/build_cache.py --apply
```

手动运行可用 `--limit-gib` 和 `--max-age-days` 指定本次预算和保留时间。
清理日志报告删除路径与回收字节数。回收增量状态后，已有有效的编译产物仍能复用；
被淘汰的 crate 下次修改源码时，需要重新建立增量状态。
