# macOS 高帧率采集与远控调研

调研日期：2026-12-03。以下结论来自 GitHub 当前源码和本机临时诊断；不代表这些项目任意发布版本或任意硬件上的性能保证。

## 可参考的现有实现

| 项目 | 源码证据 | 对 Operit 的价值 |
| --- | --- | --- |
| Sunshine + Moonlight | Sunshine 的 macOS ScreenCaptureKit 采集接受协商帧率，使用 `0.9 / fps` 采集间隔；原生 VideoToolbox 编码支持配置不同帧率。Moonlight 根据显示器刷新率提供选项，也支持自定义帧率。 | 最贴近远控的完整实现，适合参考采集调度、硬件编码和接收端帧率协商。 |
| OBS Studio | macOS 采集源从 OBS 输出设置取得帧率，使用目标帧间隔的 0.9 倍；通过 IOSurface 管理画面。 | 可参考成熟的 ScreenCaptureKit 高帧率采集时序；录制/推流架构与交互远控不同。 |
| CapSoftware/scap | Rust 采集库；macOS 后端将 `options.fps` 传入 ScreenCaptureKit，支持 BGRA/YUV 等输出。MIT 许可。 | 可作为 Rust 采集接口的参考或候选库；源码支持帧率配置不等于已有 120 FPS 端到端性能证明。 |

固定版本的证据链接：

- Sunshine 采集间隔与缓冲池：[sc_capture.mm:269](https://github.com/LizardByte/Sunshine/blob/caed55daad2f628645477323813fa4a8e85c028e/src/platform/macos/sc_capture.mm#L269)。注释解释：恰好 `1 / fps` 的间隔可能与 WindowServer 的交付时钟拍频，丢掉略早到达的帧。采集允许略早交付，输出仍由目标帧率调度。
- Sunshine 原生编码与低延迟控制：[vt_encoder.mm:53](https://github.com/LizardByte/Sunshine/blob/caed55daad2f628645477323813fa4a8e85c028e/src/platform/macos/vt_encoder.mm#L53)。捕获端还可以按编码格式选择 NV12/P010，减少中间颜色转换。
- Sunshine H.264 帧率计算测试：[test_vt_encoder.mm:300](https://github.com/LizardByte/Sunshine/blob/caed55daad2f628645477323813fa4a8e85c028e/tests/unit/platform/macos/test_vt_encoder.mm#L300)。1080p120 保持 120；该实现按 H.264 Level 5.2 预算将 4K 的 ExpectedFrameRate 限为 64。HEVC 不走这个限制。这些是参数计算测试，不是持续吞吐实测。
- Moonlight 显示器刷新率与自定义帧率：[SettingsView.qml:593](https://github.com/moonlight-stream/moonlight-qt/blob/990229fbb8bd31348adb773c1a3f0a624145cb1d/app/gui/SettingsView.qml#L593)。
- OBS 帧间隔设置：[mac-sck-video-capture.m:200](https://github.com/obsproject/obs-studio/blob/b14c153c57f0eb40619ab6a71306bfa3307e5564/plugins/mac-capture/mac-sck-video-capture.m#L200)。
- scap macOS 帧率配置：[mac/mod.rs:179](https://github.com/CapSoftware/scap/blob/c03f15a4631f40cd8d2e36807befb83b314cfeb7/src/capturer/engine/mac/mod.rs#L179)。

## 本机对照测试

屏幕逻辑尺寸 1470×956，Retina 缩放 2，系统通过 `NSScreen.maximumFramesPerSecond` 报告当前屏幕最高刷新率 60。画面四个象限颜色不同，中心区域持续变化。沿用 Operit 原生采集、Metal 合成、硬件 H.264 编码与编码包读取代码。

| 条件 | 结果 |
| --- | --- |
| 修复前：采集源固定 30 FPS，编码请求 120 FPS | 297 帧 / 10.016 秒，约 29.65 FPS。 |
| 临时诊断：采集间隔改为 `CMTime(value: 9, timescale: 1200)`，编码请求 120 FPS | 601 帧 / 10.015 秒，约 60.01 FPS。 |

初次诊断只调整 `/tmp` 中的测试程序；随后已接入正式实现：采集与编码支持 1–120 FPS 预算，采集配置随反馈动态更新，能力声明上限为 120。查看端默认 60 FPS，并遵守远端能力与温控限制。H.264 按输出分辨率和 Level 5.2 宏块预算进一步限制帧率。

本机结果证明原软件的 30 FPS 上限可以解除；由于当前源屏幕报告 60Hz，尚未证明本机真实 120 FPS 屏幕采集。测试场景简单、时长较短，编码包数量也不等于画面唯一性或接收端实际显示帧率。硬件编码后解码的测试帧四角完整。

正式实现另通过单会话内 120→15→60→120 的动态调整。每档约五秒，编码输出分别约 60.3、15.4、59.7、60.3 FPS，包含切换边界处的在途帧；采集源配置随每次反馈改变，无需重开视频会话。

## 建议的接入方向

保留现有 ScreenCaptureKit + Metal + VideoToolbox 链路，参考 Sunshine/OBS 的调度处理，无须先替换整套传输协议。

1. 将视频协商帧率接到 SCStream 配置与动态更新，能力声明结合显示模式和编码能力，界面展示请求值与实际值。
2. 采集允许少量时钟裕量，按目标帧率消费最新帧；及时归还缓冲区，避免队列积压。
3. 对无复杂合成的画面评估直接 NV12 捕获到编码器的路径，减少 BGRA 到 NV12 转换；仍需处理缩放、色彩和不同系统版本。
4. 分别记录采集时间戳/唯一帧、编码完成、发送、接收解码与实际显示的帧率和延迟。
5. 先用 120Hz 源屏幕验证 1080p120，再评估更高分辨率；4K120 单独评估 HEVC、编码能力和接收端支持。

研究已确认存在超过 60 FPS 的可配置实现路线，Operit 已接入高帧率配置和动态调整；这台 60Hz 屏幕上的测试尚未完成真实 120 FPS 验收。
