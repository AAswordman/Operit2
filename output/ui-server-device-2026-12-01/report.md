# UI Server 手机实测

日期：2026-12-01，Asia/Shanghai。

后续已完成截图兼容修复并在同一手机验证通过，见 [修复验证](fixed/report.md)。以下保留修复前的诊断结果。

设备：ADB 序列号 `3B15AE01MYL00000`，PLK110，系统报告 Android 17 / API 37，主屏 1272 × 2772。

使用仓库已有 `windowServer-debug.apk`（200515 字节）和 `window-smoke.apk`，通过测试 owner 调用生产 UI Server 的 Binder 协议 4。没有重新编译、修改生产源码或覆盖主应用。输入文件 SHA256 见 `artifacts.json`。

## 结果

| 项目 | 结果 | 证据 |
| --- | --- | --- |
| 启动并连接 Binder owner | 成功 | `logcat.txt` 中 `READY uid=10380` |
| 服务进程身份 | UID/GID 均为 2000 | `server-identity.txt` |
| `list_displays` | 成功，主屏 1272 × 2772 | `list_displays.json` |
| `list_windows` | 成功，返回测试 Activity 和系统 UI 窗口 | `list_windows.json` |
| `get_page_info` | 成功，测试 Activity 共 4 个节点，含 READY 文本、bounds、actions、properties | `get_page_info.json` |
| `capture_screenshot` PNG 截图 | 失败 | `capture_screenshot-error.txt` |
| `capture_surface` JPEG 快照 | 失败 | `capture_surface-error.txt` |
| owner 退出清理 | 成功，服务进程结束且部署目录消失 | ADB 检查，前台恢复桌面 |

本次没有验证实时视频、浮窗、多显示器采集、主应用完整 Root/Shizuku 部署链路或采集吞吐。请求通过测试 Activity 和 ADB 发起，耗时包含启动 Activity、轮询日志和传输，不能作为纯服务延迟。

## 截图失败原因

`ShellUiAutomation.java:621` 查找 `android.window.ScreenCapture$CaptureArgs` 时抛出 `ClassNotFoundException`，PNG 和 JPEG 均在此处失败，尚未调用显示捕获接口。

从设备实际 `/system/framework/framework.jar` 的 DEX 类型表和方法表确认，这个固件的接口是：

```text
android.view.IWindowManager.captureDisplay(
    int,
    android.window.ScreenCaptureInternal$CaptureArgs,
    android.window.ScreenCaptureInternal$ScreenCaptureListener
)
```

该固件中相应的同步监听器和硬件缓冲类也位于 `ScreenCaptureInternal`。原始类型与签名保存在 `device-capture-api.txt`，设备 framework 副本保存在 `device-framework.jar`。因此当前截图实现与这台 Android 17 固件的接口不匹配；本轮未修改实现。

## 测试入口的启动前提

手机的 `adb shell id` 为 UID/GID 0，SELinux context 为 `u:r:ksu:s0`。现有 `--start-server` 测试入口传入 `unused` 作为原生库路径，适用于已处于 shell 身份的启动。在该手机直接使用时进入生产入口的 Root 分支，触发 `UnsatisfiedLinkError: Expecting an absolute path of the library: unused`。

实测改用设备已有 KernelSU 显式启动 shell 身份，保持生产代码不变：

```sh
su 2000 -g 2000 -Z u:r:shell:s0 -c 'CLASSPATH=/data/local/tmp/operit-ui-device-smoke/server.jar app_process64 / app.operit.uiserver.UiServerMain 10380 app.operit.windowsmoke device-smoke unused'
```

该命令仅记录本次现场参数；owner UID 应以实际安装结果为准。服务成功 attach 后才开始采集验证。最初的一次窗口列表仅返回系统 UI，后续列表和控件树读取成功；本轮未专门验证初次语义连接的就绪时序。

测试结束已停止测试 owner，确认服务自动退出、临时部署目录被移除，并返回手机桌面。测试 owner 安装包保留在设备中。
