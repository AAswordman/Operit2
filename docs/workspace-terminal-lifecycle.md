# 工作区终端重排与会话生命周期

## 尺寸重排

工作区使用仓库内的 `apps/flutter/thirdparty/xterm`。旧行最后一列写入
双列字符时，`getTrimmedLength(oldWidth)` 可以比旧宽度多一列。窗口恰好
增加一列后，重排器重用的旧行已经填满新行；继续拼接下一条软换行时，
必须先提交满行，再计算复制范围。否则复制数量为零，最后一个字符的
索引会成为 `-1`，在布局阶段抛出 `RangeError`。

## 会话资源归属

`WorkspacePtyProcess` 是现有 PTY 的视图订阅，不拥有后端会话。

- 输出结束后，订阅读取退出码、结束本地输出并完成 `exitCode`。
- `kill()` 只取消本地订阅和待发送的尺寸更新；之后的结束事件不再访问后端。
- 关闭工作区标签只移除视图，终端进程和浏览器页面继续保留，可从会话列表重新打开。
- 在会话管理中明确结束终端时，通过
  `WorkspaceTerminalSessions.closePtySession` 释放后端会话。

输出结束不能自动调用 `closeTerminalPty`：终端标签仍然存在，用户随后
在会话管理中结束终端时才释放会话。
保留会话直到拥有者关闭，也使退出码可以被其他订阅者正常读取。

多个端可以同时查看、关闭同一个会话，标签也可能保留在另一端。
`ProfileTerminalHost.closePtySession` 将关闭定义为释放注册的会话所有权：
已有注册时调用原始宿主，成功后删除注册；没有注册时关闭已经完成。
重复请求不会再次调用原始宿主；宿主实际关闭失败仍原样返回错误，并保留注册。
此语义也适用于从未注册的 ID，读取、写入等操作仍严格检查 ID。

关闭、命名会话关闭与会话列表收集使用同一个现有注册锁，避免两端同时释放，
以及关闭期间采集的旧列表重新注册已关闭会话。此锁只覆盖同步宿主调用，
不跨异步输出等待。Runtime 只在宿主关闭成功后结束共享输出流，
关闭失败不会主动切断其他端的输出订阅。

## 管理列表与退出结果

工作区管理列表和会话数量只统计进程仍然存活的终端。
`RuntimeTerminalService` 在发布 Host 会话快照时，通过
`pollPtyExitCode` 排除已经退出的进程；不使用 `commandRunning`
筛选，因为兼容接口的交互 shell 在空闲时也会报告该字段为 `false`。
已有终端标签仍可显示结束前的输出，输出、退出码和后端释放仍遵循原来的资源归属。

独立命令的进程观察器确认退出时，`RuntimeSessionPublishingTerminalHost`
会立即发布更新，不依赖用户打开终端标签或插件的十分钟空闲回收。
发布快照直接读取内部 Host，避免退出状态检查再次进入发布包装器。
插件为后续结果读取保留的完成记录不占用工作区管理列表的位置。

## 回归检查

在 `apps/flutter/app` 运行：

```sh
fvm flutter test --no-pub test/terminal_reflow_test.dart test/terminal_session_lifecycle_test.dart test/terminal_session_failure_test.dart test/terminal_escape_sequences_test.dart
```

重排用例覆盖行末双列字符、软换行和增加一列的组合；生命周期用例
使用拒绝重复释放的宿主，验证自然退出后明确关闭会话只释放一次，视图
卸载不会释放宿主会话。

注册层回归用例位于 `core/crates/foundation/host-api/tests/terminal_profiles.rs`，
覆盖跨端重复关闭、同时关闭、关闭失败保留所有权，以及工具关闭后再关闭标签：

```sh
cargo test --manifest-path core/Cargo.toml -p operit-host-api --test terminal_profiles
```
