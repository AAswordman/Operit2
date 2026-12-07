# Windows MSI 文件释放与自定义安装审计（2026-12-01）

## 结论与证据

用户报告自定义安装后远控报 `FvpLiveClose` 缺失，Windows 错误码 127。
尚未取得该用户电脑的安装日志和实际加载 DLL，不能断言其完整触发过程。
本次用真实 Windows Installer 事务复现并修正了两个会造成程序文件混用的问题：

1. 旧包使用 MSI 默认覆盖规则。自定义目录已有文件时，可能保留版本相同但内容不同的
   DLL、版本更高的私有 DLL，以及修改过的无版本资源。文件大小不决定覆盖与否。
   隔离测试中安装返回 0，但 `fvp.dll` 和 `data/app.so` 仍是原目录内容。
2. `RegistrySearch` 直接赋值 `INSTALLFOLDER`。执行阶段 `AppSearch` 会把明确指定的新目录
   覆盖成旧安装目录。测试日志记录了属性从新目录变回旧目录，新目录没有收到程序文件。

占用处理还存在独立缺口：只向 Restart Manager 登记主 EXE，会遗漏只加载 DLL 的外部辅助进程。

## 修改后的整包策略

- `Package.wxs` 统一定义 `REINSTALLMODE=amus`，覆盖选中功能中的所有程序文件。
  DLL、EXE、Flutter AOT/资源、私有运行库使用同一规则，交互与无人值守安装共用。
- 修复操作额外选定 `REINSTALL=ALL`，覆盖规则不再放在 UI 内。
  首次安装不设置 `REINSTALL=ALL`，因为此时尚无已安装功能可供重装。
- 不使用单 DLL `CompanionFile` 特例，不依赖主 EXE 或某个库的版本递增。
- 注册表旧路径由 `OPERIT_PREVIOUS_INSTALLFOLDER` 接收；仅在未选定目标目录时设置 `INSTALLFOLDER`。
- 根据 MSI `File` 表解析全部目标文件，登记到 Restart Manager。改变目录时同时登记旧位置的
  对应文件。关闭失败使安装失败，不继续报告成功。
- 保留 `RemoveExistingProducts` 在 `InstallInitialize` 后、生成文件脚本前的顺序。
  旧 MSI 登记且新版删除的文件交给 MSI 卸载，不递归清空用户自定义目录。
- 升级、同版本覆盖、修复不删除用户数据。

MSI 官方语义：

- https://learn.microsoft.com/en-us/windows/win32/msi/reinstallmode
  未设置 `REINSTALL` 时，检测与覆盖模式仍应用于正常选中安装的功能。
- https://learn.microsoft.com/en-us/windows/win32/msi/reinstall
  首次安装设置 `REINSTALL=ALL` 不会安装任何尚未安装的功能。

## 原 dist 包核对

| 包 | fvp.dll 大小 | DLL 文件版本 | FvpLive 导出 |
| --- | ---: | --- | --- |
| preview.47 | 127,488 | 0.40.0.0 | 无 |
| preview.48 | 148,480 | 0.40.0.0 | 包含全部 10 项及 FvpLiveClose |

这是从 MSI 实际 cabinet 解出的文件。本机 2026-11-30 的 preview.48 完整安装日志中，
先删除旧文件，再复制新 DLL，不能据此断言所有正常 major upgrade 都会跳过相同版本 DLL。

## 验证方式

真实事务脚本：`tools/release/windows-installer/tests/payload_lifecycle.py`。
每次使用唯一 ProductCode、UpgradeCode、Component GUID、HKCU 注册表路径和目录。
复用生产 payload 生成、目录发现、升级顺序、覆盖策略和关闭占用的动作。
去掉生产 UI、快捷方式注册和用户数据清理动作，避免触及真实安装。

七项验证通过：

1. 复现旧规则安装成功却保留同版本旧 DLL、修改资源。
2. 写入中主动失败，恢复自定义目录原有全部文件字节。
3. 目录已有同版本 DLL、更高版本 DLL、修改资源及同版本 EXE，安装后逐个哈希一致。
4. 无人值守修复恢复 DLL 和损坏资源。
5. 实际 MSI 关闭只加载目标 DLL、运行在安装目录外的辅助进程，然后完成修复。
6. 无显式路径的 major upgrade 沿用已登记自定义目录，替换程序并删除已退休文件。
7. major upgrade 明确选择另一个含中文和空格的目录，确实写入新目录并移除旧程序。

Python MSI、自动更新、运行库打包检查共 18 项通过；C# 安装器检查 14 项通过。
另一个安装副本在目标进程与 DLL 消费进程退出时继续运行。
最终 MSI 的只读检查验证全包覆盖属性、早期升级顺序、日志与用户数据清理条件。

```powershell
dotnet build tools/release/windows-installer/actions/OperitCleanupActions.csproj -c Release -p:RestoreLockedMode=true
dotnet build tools/release/windows-installer/tests/CleanupTests.csproj -c Release -p:RestoreLockedMode=true
.venv\Scripts\python.exe tools/release/windows-installer/tests/payload_lifecycle.py
.venv\Scripts\python.exe -m unittest discover -s tools/tests -p test_windows_msi.py
.venv\Scripts\python.exe -m unittest discover -s tools/tests -p test_windows_application_update.py
.venv\Scripts\python.exe -m unittest discover -s tools/tests -p test_windows_runtime_packaging.py
tools/release/windows-installer/build/tests/bin/Release/net472/CleanupTests.exe tools/release/dist/installer-fixed/operit2-app-windows-x86_64-2.0.0-preview.48.msi
.venv\Scripts\python.exe -W ignore::DeprecationWarning tools/release/windows-installer/tests/verify_payload.py tools/release/dist/installer-fixed/operit2-app-windows-x86_64-2.0.0-preview.48.msi tools/release/windows-installer/build/Payload.wxs tools/release/windows-installer/build/final-payload-audit
```

最终事务日志：`tools/release/windows-installer/build/lifecycle/494083c0-61dc-4851-aed9-b197f2a6330a/`。
包内容检查工具只读 MSI 并解出 cabinet，对全部文件逐个进行 SHA-256 核对，不安装生产包。

验证边界：没有在报告问题的用户电脑执行。额外的 major upgrade 故障测试曾恢复文件内容，
但本机恢复旧产品注册遇到权限错误 1401/1406，不计作通过的 major upgrade 完整恢复验证。
上述通过的失败恢复场景是向已有自定义目录安装时的文件事务恢复。

修正版使用现有 preview.48 Windows Release 目录重新打包，没有重编应用。
输出位于 `tools/release/dist/installer-fixed/`，原 dist 同名包保留，未发布到远程。

最终 MSI：`operit2-app-windows-x86_64-2.0.0-preview.48.msi`，127,758,680 字节。
SHA-256：`456ad3fbdca3bafa0908dc26cdcf84e75be914497319fa3410d07e9704d2452c`。
全部 523 个 cabinet 文件与打包来源的 SHA-256 一致。
核对结果保存在 `tools/release/windows-installer/build/final-payload-audit/verification.json`。
