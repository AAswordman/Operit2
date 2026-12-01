# UI Server 截图兼容修复验证

2026-12-01，PLK110，Android 17 / API 37。

## 修改

`ShellUiAutomation` 通过运行中 `IWindowManager.captureDisplay` 的真实参数类型定位捕获类，再由该类创建同步监听器；监听器读取缓冲时也使用实际返回类型。移除原来写死的 `ScreenCapture$CaptureArgs`、`ScreenCapture$ScreenCaptureListener`、`ScreenCapture$SynchronousScreenCaptureListener` 路径。

接口不存在、签名有歧义、参数归属不一致或监听器类型不匹配时直接报错。截图仍通过相同的 WindowManager 接口发起，保留现有硬件缓冲释放、PNG/JPEG 编码、窗口裁剪与尺寸限制。

参考了 scrcpy 的隐藏接口反射封装方式：

- https://github.com/Genymobile/scrcpy/blob/master/doc/develop.md
- https://github.com/Genymobile/scrcpy/blob/master/server/src/main/java/com/genymobile/scrcpy/wrappers/WindowManager.java

具体类型解析按本机 framework 的真实签名实现，未复制 scrcpy 代码。

## 最终源码与产物验证

```text
apps/flutter/app/android/gradlew.bat :windowServer:assembleDebug -Ptarget-platform=android-arm64 --console=plain
BUILD SUCCESSFUL

node --test tools/tests/android_ui_server_contracts.test.mjs
19 passed, 0 failed

git diff --check -- tools/android-ui-server tools/tests/android_ui_server_contracts.test.mjs
通过
```

使用最终构建的 payload（201147 字节），通过测试 owner 的生产 Binder 协议 4 在手机上验证：

| 操作 | 最终结果 |
| --- | --- |
| `capture_screenshot` | PNG 1272 × 2772，78594 字节，验证 PNG 文件头及实际尺寸 |
| `capture_surface` | JPEG 720 × 1569，源尺寸 1272 × 2772，22730 字节，验证 JPEG 头尾及返回尺寸 |
| `list_windows` | 成功 |
| `get_page_info` | 成功，返回测试应用的控件树，truncated=false |
| owner 结束清理 | 服务退出、部署目录消失、手机恢复桌面 |

已打开修复后的 JPEG 确认是实际测试页面画面，包含 READY 和 owner UID；最终产物又完成了上述文件及尺寸验证。原始图像和 JSON 保存在本目录，`artifacts.json` 记录部署 APK 与源码的 SHA256，`logcat.txt` 保留最终连接与请求日志。

本次只构建并部署 UI Server 独立 payload；没有重打或安装主应用。测试入口使用设备已有 KernelSU 显式启动 UID/GID 2000 的 shell 进程。主应用完整 Root/Shizuku 部署、实时视频、其他 Android 版本和多显示器尚未验证。
