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

## 帧率边界与后续验证

保留现有 ScreenCaptureKit + Metal + VideoToolbox 链路，参考 Sunshine/OBS 的调度处理，无须先替换整套传输协议。

1. 已将协商帧率接到 SCStream 配置与动态更新，使用 0.9/FPS 的采集间隔、最新帧槽和有界编码队列。
2. 已接入直接 NV12 捕获到硬件编码器的路径，详见下面的高清复查。
3. 后续需分别记录采集时间戳/唯一帧、编码完成、发送、接收解码与实际显示的帧率和延迟，完善界面的实测速率展示。
4. 先用 120Hz 源屏幕验证 1080p120，再评估更高分辨率；4K120 单独评估 HEVC、编码能力和接收端支持。

研究已确认存在超过 60 FPS 的可配置实现路线，Operit 已接入高帧率配置和动态调整；这台 60Hz 屏幕上的测试尚未完成真实 120 FPS 验收。

## 高清与中间拷贝复查

同日进一步对比 Windows WGC/D3D11/Media Foundation 路径与 macOS 生产代码，发现两项直接影响画质和开销的问题：

- macOS 原来按逻辑点数限制编码尺寸。这台屏幕逻辑尺寸为 1470×956、Retina 比例为 2，即使请求 2560 宽，视频也只能输出 1470×956。现在按 `SCContentFilter.pointPixelScale` 协商物理像素；macOS 12.3/13 使用屏幕 backing scale。输入坐标和 `sourceWidth/sourceHeight` 仍使用逻辑点数。
- 原来每帧都采集 BGRA，再通过 CoreImage/Metal 合成、缩放并转换到编码器 NV12 缓冲区。这不是原始像素的 CPU 回读，但单屏/单窗口场景有可省去的 GPU 中间处理。现在 ScreenCaptureKit 直接输出编码尺寸的 NV12；几何匹配时，将原缓冲区交给 VideoToolbox，并持有原 CMSampleBuffer 直至编码回调归还所有权。确需裁剪/合成时才使用 Metal 后备路径。偶数编码尺寸导致的每边不足 1 像素留边保留在原缓冲区中，避免为了这点留边重新渲染整帧。

参考的具体实现是 Sunshine 的 [原生 NV12/P010 格式选择与直接提交](https://github.com/LizardByte/Sunshine/blob/caed55daad2f628645477323813fa4a8e85c028e/src/platform/macos/vt_encoder.mm#L350) 和 [低延迟编码器创建](https://github.com/LizardByte/Sunshine/blob/caed55daad2f628645477323813fa4a8e85c028e/src/platform/macos/vt_encoder.mm#L245)。Operit 在 Apple Silicon 上优先使用 VideoToolbox 低延迟码率控制，系统不接受时回退到标准硬件会话，禁用帧重排和低延迟模式中的长期参考帧。采集、后备合成与 H.264 色彩元数据统一为 BT.709，避免显示器 P3 像素按另一套 YUV 参数解释而偏色。

压缩包处理也移除了 AVCC 整包预拷贝和每个 NAL 的 `subdata` 临时分配：连续的 VideoToolbox 内存直接写入最终 Annex-B 包，非连续内存保留一次拼接后备。IPC、网络和接收端仍有压缩数据拷贝，不能将整条链路称为零拷贝。Apple 实时接收端已直接持有硬解 NV12 IOSurface 交给 Flutter，没有额外的 BGRA 回读；旧 MDK 播放路径中的纹理 blit 不在实时远控路径上。

查看端默认预算由 1600 宽、4 Mbps 改为 2560 宽、12 Mbps，默认帧率继续为 60 FPS；宽度菜单上限提高到 3840。预算仍服从原有拥塞调节、远端能力和温控限制。H.264 的分辨率与帧率预算限制继续生效，不能将 3840 宽和 120 FPS 两个上限视为能同时保证的吞吐。

### 本次实测与限制

在同一台报告 60Hz 的 Retina 屏幕上，用四象限色块、28 行中英文文本和持续变化的横条测试生产采集、硬编与包读取代码，每档约五秒：

| 路径 | 实际编码尺寸 | 请求 60 FPS | 请求 120 FPS | 原始帧处理计数 |
| --- | --- | --- | --- | --- |
| 优化前，请求 2560 宽 | 1470×956 | 59.93 FPS | 58.93 FPS | 每帧 CoreImage 合成/转换 |
| NV12 直接编码，BT.709 | 2560×1664 | 59.48 FPS | 60.67 FPS | 610 次直接提交，0 次合成 |

2560×1664 是旧输出像素量的约 3.03 倍。实际输出还经 VideoToolbox 解码检查，四角和文字完整；sRGB 取样的红/绿/蓝/黄分别约为 (253,2,2)、(2,253,2)、(1,0,255)、(255,255,1)。统一色彩参数前的直接路径也曾输出约 60.3 FPS；同旧尺寸 1470×956 的直接路径约 60.5–60.8 FPS，609 次直接提交、0 次合成。

这里的计数是编码输出，不是跨设备实际显示 FPS；短窗口包含切换时的在途帧，所以可能略高于 60。首轮高清诊断曾出现约 45–47 FPS，后续定位到留边误触发合成并修正，直接路径复测约 60 FPS；不能仅凭这些短测推断所有负载下的稳定吞吐或将差异全部归因于拷贝。真实 120 FPS 仍需 120Hz 源屏幕及接收端联合验收。

另以 Flutter 原生桥构建生成的实际 helper 走 `video_worker` / ODV2 二进制协议验证：打开协商返回 2560×1664 视频和 1470×956 逻辑输入尺寸，接收一包硬编关键帧，关闭所有者 stdin 后进程退出码为 0。这项检查验证实际构建的组件及 IPC，不包含完整业务页面、网络和 Flutter 显示帧率。
