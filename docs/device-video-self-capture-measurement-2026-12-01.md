# Windows 本机捕获并展示实测

日期：2026-12-01。硬件：RTX 4060 Laptop，Windows 11 22631。WGC 源尺寸 2560×1600。所有计量窗口先预热 3 秒，再计量 15 秒；单次短测，不代表长期稳定帧率。

## 测量范围

隔离 Release Flutter 窗口使用当前 fvp 解码器、三槽 GPU 纹理交换与当前 Windows 采集/编码 helper。窗口内持续滚动文字和条形，右侧展示包含自身窗口的桌面递归捕获画面，已目视核对真实图像。仅添加不阻塞的纹理取用计数；统计的是 Flutter raster 线程实际取用新视频纹理的次数，不是物理屏幕扫描次数。

这条测试路径通过本机二进制管道直接送入 fvp；未经过完整应用的 Rust owner broker、VideoRate、加密 Link、业务页面及菜单。因此结果不能视作完整应用或手机远控的端到端指标。固定设置编码码率，用于比较捕获、编码、解码、纹理展示，不测试动态码率。

## 第一轮结果

第一轮同时按约 1 秒采样 NVIDIA GPU 指标，存在系统负载及后续运行差异；用于记录观察到的卡顿，不用它计算源码改动的收益。

| 分辨率 | 目标 FPS | 目标码率 Mbps | 编码 FPS | 新纹理 FPS | 实际 H.264 Mbps | 最长纹理间隔 ms |
|---|---:|---:|---:|---:|---:|---:|
| 1600×1000 | 30 | 4 | 23.9 | 23.8 | 3.26 | 170.2 |
| 1920×1200 | 60 | 8 | 25.7 | 25.6 | 3.32 | 135.2 |
| 2560×1600 | 60 | 16 | 28.5 | 25.8 | 7.57 | 128.8 |
| 1920×1200 | 120 | 20 | 24.7 | 24.2 | 1.18 | 119.6 |
| 2560×1600 | 120 | 50 | 25.7 | 24.5 | 4.43 | 139.7 |

## 同条件最高档前后对照

相同 Release 测试窗口、2560×1600、目标 120 FPS / 50 Mbps、关闭额外 nvidia-smi 采样，顺序各跑一次。

| 指标 | 修改前 | 高精度等待及新帧唤醒后 |
|---|---:|---:|
| 编码 FPS | 47.60 | 51.13 |
| 解码 FPS | 47.60 | 51.13 |
| 新纹理 FPS | 47.60 | 51.13 |
| 实际视频 Mbps | 19.68 | 20.71 |
| 最长纹理间隔 ms | 51.12 | 48.55 |
| Flutter raster P95 ms | 1.78 | 1.80 |
| Flutter raster 最大 ms | 5.70 | 4.71 |
| 解码重置 | 0.00 | 0.00 |
| 解码丢弃 | 0.00 | 0.00 |

新纹理帧率提高 7.4%。当前仍未达到稳定 60 FPS 或 120 FPS；仅平均帧率就低于目标，且仍有约 49 ms 的画面更新间隔。

## 已确认的问题与修改

分段计时记录：旧的 `sleep_for(2/4ms)` 实际平均等待约 14.6–15.0 ms，主循环约 65 次/秒；单次 GPU 转换调用约 0.05–0.10 ms、编码提交调用约 0.45–1 ms。调用耗时不等于 GPU 完成耗时。

Windows Host 改为会话内高精度 waitable timer，避免普通 sleep 的系统时钟量化。WGC FrameArrived 仅 SetEvent 唤醒原编码线程，既不取帧也不保留共享帧；采集与编码仍由一个工作线程所有。事件对象由回调共享所有权，关闭时解绑；定时器在工作线程退出后释放。保持原有背压和帧率上限。

修改后的定向计时：主循环约 290–308 次/秒，平均等待约 3.1–3.3 ms，但 WGC FrameArrived 约 40–55 次/秒；取到的帧数、编码输出和解码输出基本一致，解码未积压或丢链。这定位到当前场景的捕获交帧阶段；未证明驱动、DWM、虚拟显示组件、递归画面或其他负载中哪项是剩余根因。

最初的 DXGI Desktop Duplication 对照返回 `DXGI_ERROR_UNSUPPORTED (0x887A0004)`。后续已定位为混合显卡 DXGI 输出重挂，修正后可启动；见下文。Desktop Duplication 和输出重挂修正目前仅存在于隔离对照程序，未替换生产后端。

## 复现材料

隔离测试及各次原始 JSON 位于 `core/target/device-surface-codegen/windows-video-benchmark/`，不参与发布。`baseline/`、`timer-only/`、`timer-wake/`、`paired-before/`、`paired-after/` 保留各次结果；`wake-perf-results.json` 包含分段计时。`fvp/` 是测试隔离副本，只增加纹理计数；`sources.json` 记录第一轮生产输入源码哈希。

本轮未打包完整应用，未声称菜单卡顿已解决，未声称性能达到 120 FPS。


## 对照 Sunshine / Moonlight 的后续结果

主屏为 AMD Radeon 610M 的 2560×1600 / 165 Hz 输出，外接屏为 NVIDIA RTX 4060 的 2560×1440 / 约 164 Hz 输出。`QueryDisplayConfig` 的主屏 LUID 为 `0:149449`，但未处理混合显卡偏好时，DXGI 将主屏列在 NVIDIA 的 `0:156242` 下。对这个重挂输出调用 `DuplicateOutput1` 返回 `0x887A0004`，同一 NVIDIA 的外接屏可成功。

Sunshine `738edb646494753fed1a4e4155389ae8e6e11fba` 的 `display_base.cpp` 明确对 `NtGdiDdDDIGetCachedHybridQueryValue` 使用 MinHook，阻止这种 output reparenting。隔离探针使用 MinHook v1.3.4 复现该处理后，DXGI 主屏恢复归属 AMD，`DuplicateOutput1` 成功。该 hook 没有进入生产源码，也没有修改系统 GPU 设置。

Windows 实际为 11 23H2 / 22631.5039。运行时 `ApiInformation.IsPropertyPresent` 实查 `GraphicsCaptureSession.MinUpdateInterval = false`。Sunshine `display_wgc.cpp` 会在提供该接口的系统上请求 4 ms 更新；本机不提供该接口，不能直接照搬成有效的 250 Hz 采集。提高捕获 GPU priority、限制 GPU latency、提高线程调度优先级的隔离对照仍约 49 FPS，不足以解决交帧问题。

### 本轮生产修改

- Windows 编码器从反复 `GetEvent(NO_WAIT)` 改为标准 `BeginGetEvent/EndGetEvent` 通知。AMD MFT 的事件处理阶段曾出现 25–50 ms 停顿；异步通知对照把采集线程该阶段降至平均约 0.006 ms。通知回调只写有界元数据队列并唤醒，不在回调执行 GPU/编解码工作，关闭时通过 IMFShutdown 取消订阅。
- 等待保留亚毫秒精度，不再向上取整成整毫秒。
- Windows fvp 删除只保留最新一帧的交换实现。参照 Moonlight Android balanced 模式 `OUTPUT_BUFFER_QUEUE_LIMIT = 2`、每次显示回调取一帧的做法，用三张私有 GPU 纹理容纳最多两张待显示画面。生产者/消费者无等待、无应用互斥锁，消费者在复制命令入队后归还槽位。超过 50 ms 的过期解码画面在光栅恢复后丢弃；已解码输出合并与成功提交分别计数。

### 已修改代码的分离实测

以下仍是独立 Release Flutter 夹具，并非完整应用。先预热 3 秒再计量 15 秒。

| 场景 | 分辨率 | 目标 FPS | 编码 FPS | 新纹理 FPS | 实际视频 Mbps | 最长纹理间隔 ms |
|---|---|---:|---:|---:|---:|---:|
| 真实主屏自捕获，生产 WGC helper | 2560×1600 | 120 | 48.00 | 48.00 | 18.46 | 49.55 |
| 真实主屏自捕获，生产 WGC helper | 1920×1200 | 120 | 48.79 | 48.79 | 20.18 | 52.50 |
| 持续变化的 GPU 测试图，跳过桌面捕获 | 2560×1600 | 144 | 144.05 | 143.99 | 13.64 | 15.55 |

另一次正式源码 2560×1600 自捕获复测为 53.06 编码 / 53.06 新纹理 FPS，20.59 Mbps，最长间隔 51.26 ms。这说明运行负载会影响结果，不能把 48 FPS 当作固定上限。

144 FPS 测试图由 GPU 每帧改变颜色，不重复填充捕获帧；它用于隔离验证编码/二进制管道/解码/纹理消费能力，不能作为真实桌面捕获结果。该轮 2159 次纹理间隔全部不超过 18 ms；不是长时稳定性或物理屏幕扫描验证。

早期两轮 120 FPS 测试图对照分别为：最新帧交换 119.12 编码 / 111.38 新纹理 FPS，最长 100.92 ms；两帧队列 120.00 编码 / 119.93 新纹理 FPS，最长 23.97 ms。它们是顺序单轮，负载有波动，不能把全部间隔改善都归因于队列。

### 其余隔离实验

修正输出重挂后的 AMD Desktop Duplication + 同 GPU MF 编码约 25–35 FPS，新纹理输出相同。原始 Desktop Duplication 探针在 Flutter 动画源上约 69 FPS；AMD 原生动画与捕获同时运行时采集约 41 FPS。将源纹理先复制到自有 GPU 纹理再编码约 26 FPS，未改善。Flutter 改为低功耗 GPU 的对照约 20 FPS，未采用。NVIDIA 外接屏原生动画/原始采集一次约 90/88 FPS，同样不足 120；主屏实际是 SDR 8-bit，另一次请求浮点 DDA 格式的隔离原始采集约 87 FPS，也未达标。未建立驱动或桌面合成的最终根因。

这些原生探针中的 `Present` 调用次数和 `AccumulatedFrames` 均不能当作成功显示或实际捕获帧数；被遮挡窗口的 Present 可以立即返回。最终判断采用实际新纹理消费与独立捕获帧计数。

当前验收结论：显示分离链路已有超过 120 FPS 的一次实测证据；当前真实桌面捕获与展示仍约 48–53 FPS，整体目标未达到。没有打包或运行完整业务页面，菜单卡顿与手机远控吞吐仍未得到端到端验证。

### 后续验证材料

`production-final-2560/`、`production-final-1920/`、`synthetic-final-144/` 保存最终结果和 helper SHA256；`final-sources.json` 保存输入源码哈希。`dda-hybrid/`、`dda-profile/`、`dda-timed/`、`dda-async/`、`dda-owned/`、`wgc-capability/`、`wgc-priority/` 保存原始实验结果。旧标记为 `production-final-2560` 的误选 AMD 实验已改名 `dda-extra-2560`，不作为生产结果。

验证：当前 Windows helper 编译通过；两帧队列 200,000 次并发槽位所有权回归通过；本机真实 H.264 冒烟读取 10 包、暂停额外 0 包、恢复读取 3 包、正常 EOF 退出 0；ODV2 framing 5 项测试通过；隔离 fvp Windows Release 编译通过。未宣称完整应用达到 120 FPS。

参考：[Sunshine Windows 捕获](https://github.com/LizardByte/Sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/platform/windows/display_base.cpp)、[WGC 更新间隔](https://github.com/LizardByte/Sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/platform/windows/display_wgc.cpp)、[Moonlight 帧调度](https://github.com/moonlight-stream/moonlight-android/blob/b48494cb96bff23d8886c4775cc4f39a1075495d/app/src/main/java/com/limelight/binding/video/MediaCodecDecoderRenderer.java)。


## 后续分段诊断优先级

后续已改为同一会话逐段开关，并计时实际 DXGI Present1。见 [慢帧分段定位](device-video-stage-diagnosis-2026-12-01.md)。完整显示时实际 Present1 约 167 次/秒，平均 0.91 ms、最长 13.08 ms、零失败，但视频输入/新纹理约 37 FPS；移除视频纹理且不解码时仍约 32–41 FPS。WGC 交出的帧在 worker 取得时已约 18–23 ms 旧。该证据把主要瓶颈定位到 WGC 交帧之前，不能把独立 144 FPS 测试图当作完整显示验收。此前未固定可见性的总 FPS 结果不作严格 A/B 收益依据。
