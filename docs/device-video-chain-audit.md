# 远控链路优化审查

日期：2026-12-01。范围：当前工作区源码、RustDesk、Moonlight Android/common-c、Sunshine。下文问题分析保留审查时的基线，实施状态以本节为准。已完成源码改造和定向检查；尚未进行手机远控 Windows 的端到端弱网或 GPU 性能测量。

## 实施状态

- 接收端改为本地单调时钟等待年龄（250 ms）、8 个未输出包和 8 MiB 边界，删除源 PTS 跨度规则。Android 一轮最多排空 16 个解码输出，旧输出不提交 Surface，最后一个输出提交显示。
- 原生接收进度以合并事件通知 Dart，替代 33 ms 状态轮询；保留 1 秒存活反馈。输入退休、解码输出、Surface 提交、输出合并、整链重置及丢弃分别计数。
- Host 反馈增加暂停准入；发送额度耗尽时，所有源端在 GPU 转换/编码提交前停止准入。原生待编码与待交付合计最多 3 帧，交付批次最多 1 包，压缩队列保留 8 MiB 和 200 ms 年龄边界。接收信用数根据稳定交付基线和 FPS 计算，范围 2–32。
- Android 编码输出删除 `dataBase64` 和视频 JSON：`ByteArray → MethodChannel Uint8List → typed owner MessagePack bytes → UiVideoWire ODV2`。桌面管道与 Android 共用 Host 契约解析器。高频键鼠输入批次也改为现有 MessagePack 字节流；会话配置等小型控制仍使用已有控制接口。
- Windows MFT 显式配置 CBR；HRD 只在硬件支持范围可查询时按字节单位配置。当前 NVIDIA MFT 的 HRD 范围查询返回 E_NOTIMPL，明确记录能力限制。缓存有界 processor view，复用固定几何配置。
- Windows 独立发布光标位置、形状、热点、可见性和单色反色掩码，关闭 WGC 光标入画；Flutter 用独立 notifier 绘制，纯观看者同样接收。Android/macOS 保留原生嵌入光标能力声明；Linux 当前采集声明无光标。
- Link 发送锁缩至单条完整消息，保留分片/nonce 不可交错约束；慢写入与输入/控制分发并行驱动，待发队列有界。按键与按钮转换立即 flush，移动仍合并 8 ms。

现有可靠有序载体的网络队头阻塞仍存在。引入 RTP/RTCP 需要先扩展共享 Host 的媒体传输契约，再对接成熟 WebRTC 媒体栈；当前 Host ICE 字节通道不提供这一能力，本次没有另造 UDP/FEC 协议。Windows 源端使用会话内高精度等待定时器（有待编码输入 2 ms、空闲 4 ms）并由 WGC 新帧事件提前唤醒，接收端只有未输出工作存在时每 2 ms poll；未声称全部改成事件驱动。

实际本机展示结果见 [2026-12-01 自捕获测量](device-video-self-capture-measurement-2026-12-01.md)：真实桌面后续复测约 48 个新纹理/秒，仍未达到 120 FPS。参照 Moonlight 两帧调度后的独立 GPU 测试图可达约 144 个新纹理/秒，不能算作桌面捕获结果。Windows MFT 事件改为异步通知，移除采集线程中的 GetEvent(NO_WAIT) 驱动轮询。

## 定向验证记录

- 共享 Host 二进制解析：5 项通过，包含分段读取、u64 元数据、截断、非法包大小及双平面光标边界。
- 生产视频服务及 owner 响应：14 项通过，包含信用、暂停/恢复、控制释放、自适应码率及 MessagePack binary 类型保真。
- Flutter 远控：18 项通过，包含纯观看光标、owner 二进制数据保真、即时按键发送、移动合并、解码反馈与恢复；定向 analyze 无错误。
- Link 会话：14 项通过，包含慢写入期间的取消分发；加密发送调度：9 项通过，包含消息边界让出和中断后禁止复用。
- Windows 原生解码队列回归通过，覆盖正常 30/15/8 FPS 源时间间隔、真实本地等待年龄、通知合并、关闭回调解绑；Windows 源端语法检查通过。
- Android 完整 `compileDebugKotlin` 检查通过；生产编码/GPU 类、二进制硬件测试夹具和生命周期夹具的定向 Kotlin 编译通过。
- Windows NVIDIA MFT 冒烟：640×400、30 FPS、1000 kbps 配置，读取 10 个 H.264 包与 1 个独立光标事件，暂停期间额外视频包为 0，恢复后读取 3 包。HRD 能力限制保持明确日志。

以上记录不包含手机远控 Windows 的端到端性能测试，也不包含 Linux/macOS 实机采集验证。额外完整 Flutter Rust 桥接检查触发本地推理引擎 C++ 构建后已停止，未计入通过结果；共享协议生成检查与 Android Kotlin 编译检查已通过。

## 当前链路

```mermaid
flowchart LR
  A[Windows WGC 三帧池] --> B[GPU BGRA 转 NV12]
  B --> C[MF 硬件 H.264 编码]
  C --> D[原生编码输出队列]
  D --> E[ODV2 二进制管道与批次队列]
  E --> F[源端 VideoWindow 准入]
  F --> G[共享加密 Link / 有序可靠载体]
  G --> H[Dart 消息解码与压缩包提交]
  H --> I[fvp 原生解码工作线程]
  I --> J[MediaCodec Surface / Windows GPU Texture]
  J --> K[Flutter 合成与显示]
  I -. 输入退休确认 .-> F
```

采集、编码、解码已经移出 Flutter UI 线程。原始像素没有经过 Dart；Dart 传递的是压缩 H.264。窗口内画面与光标绘制已有 RepaintBoundary，移动本地光标不必重建视频。Windows 接收端已有三个转换槽，颜色转换发生在解码线程。保留这些设计。

## P0：接收端过载规则与正常帧间隔冲突

`apps/flutter/thirdparty/fvp/lib/src/live_decoder.cpp:67` 将未输出图片的源 PTS 跨度大于 32000 微秒视为过载，立即清空压缩预测链、请求解码 flush，并等待关键帧。

30 FPS 的正常间隔约为 33333 微秒。如果第一帧已提交解码但输出尚未回报，第二帧就会命中此规则。15 FPS 和温控后的 8 FPS 也存在相同问题。判断使用源 PTS，网络突发到达或稀疏画面更新会进一步影响它；它不等价于接收端真正等待了 32 ms。

定向复现直接链接当前 `live_decoder.cpp`，使用输入可消费、输出延迟的假解码器：

```text
30 FPS, first input consumed but output pending: secondResult=1 needsKeyFrame=1
```

这确认了状态机行为，不证明真实设备每两帧都触发。原有测试使用 10 ms 间隔，没有覆盖正常 30 FPS 的这个边界。

参考 Moonlight Android：非 balanced 模式继续解码，在输出端释放旧输出且不渲染，只渲染最新输出；balanced 模式保留至多两个输出，生产者丢弃多余旧输出。它保留压缩参考链，并将解码能力不足与显示赶不上分开处理。

建议：用接收端单调时间测量真正的等待年龄，并明确区分尚未送入 codec、codec 内未输出、已解码待显示三个阶段。正常短暂输出迟滞优先在已解码输出端合并；真正持续过载再整链重置。不要只把 32 改成一个更大的常数，也不能随意丢 P 帧后继续解其依赖帧。

## P1：背压发生在编码之后，批次容量仍可能形成旧画面积压

Windows 原生输出允许 60 个包或 8 MiB 后才整链清空；`next()` 把整个输出容器交给管道。`hosts/common/device_video.rs` 的 `sync_channel(1)` 和服务中的 `mpsc::channel(1)` 保存的是批次，容量一不代表一帧。服务随后再按 12 包 / 4 MiB 对进入可靠 Link 的数据进行准入，等待准入 200 ms 后重置尚未发送的数据。

以 30 FPS 估算，60 个包对应约两秒源画面，12 个包对应约 400 ms。它们是容量换算，并非测得的常驻延迟；不同队列可能重叠，不能直接相加。动态码率也无法撤回已经进入可靠传输的旧字节。

建议：把视频准入压力反馈到原始采集/编码入口。没有发送空间时只保留最新原始帧，停止为注定过期的画面转换、编码。压缩后队列按实际年龄和字节预算限制，批次也要有低延迟边界。参考 Sunshine 的 capture/encode pacing 与 RustDesk 的 frame-fetched 协调，不应只在最末端丢旧压缩包。

## P1：共享可靠载体缺少媒体与交互的延迟隔离

`core/crates/node/runtime/src/peer/crypto.rs` 对整个消息批次持有发送锁；64 KiB 分片仍在同一有序消息中串行发送。接收端只维护一个未完成消息，不能直接在分片之间插入其他消息。

当前已存在 Watch 公平调度：一次通常限制 32 个事件、约 256 KiB；不能把它描述为完全没有公平性。但大单事件或已进入载体的字节仍无法被小控制消息抢占。

ICE 直连创建的也是 `ordered: true` 的可靠 DataChannel；它不是 Moonlight 的不可靠视频 RTP。原生 ICE 在 buffered_amount 超过 256 KiB 时等待。256 KiB 在 4 Mbps 下约需 524 ms 才能排出，这是队列占满时的理论序列化时间。

同方向的大文件、视频或其他响应可能占住发送器；`serveIncoming` 还会 await 该批次发送，在这期间不继续驱动该循环中的新请求与 Watch/Push。这个应用调度影响需与网络阻塞分别测量。双向发送器独立，不能简单声称 Windows 发视频一定会在同一把锁上挡住手机反向输入。

建议分两步：先按通用延迟类别限制发送 turn，并让慢发送不阻塞输入/反馈分发；随后评估用现有 Host ICE/WebRTC 能力提供独立媒体传输，保留控制/按键可靠有序，视频使用成熟媒体栈的 RTP/RTCP、丢失恢复和拥塞反馈。若保留单一有序载体，优先级只能改善入队前的调度，无法消除传输层队头阻塞。不要自制另一套 UDP、FEC、加密和重组协议，也不要删除保证 nonce 和消息完整性的锁来制造交错。

## P1：Android 输出提交策略可以直接参考 Moonlight

`apps/flutter/thirdparty/fvp/android/live_decoder_codec.h` 的 `poll()` 将每个可用输出都以 `render=true` 释放到 Surface。突发到达多个旧输出时，没有输出端仅留最新帧的策略。

建议在现有平台解码器中合并已解码输出，准确回报所有已排出输出的进度，仅提交需要显示的最新输出。需要核对厂商 codec、SurfaceProducer 和缓冲所有权，避免把它误做成压缩输入丢帧。先采用 Moonlight 的低延迟模式，不额外增加一个播放时钟。

## P1：Windows 编码低延迟配置还不完整

已有 MF_LOW_LATENCY、AVLowLatencyMode、硬件 D3D11 输入以及 H.264 Baseline（排除 B 帧）。源码没有显式设置 rate-control 模式或 VBV/HRD 边界，GOP 固定为初始 FPS 的两倍；每两秒产生关键帧，可能形成大包突发。实际 MFT 驱动默认行为仍需测量。

Sunshine NVENC 显式设置 CBR、zeroReorderDelay、关闭 lookahead，VBV 默认接近 bitrate/FPS，即单帧预算，GOP 则使用无限 GOP 配合帧恢复。

建议先查询实际 MFT 支持的 CodecAPI，测单帧大小、关键帧峰值与编码耗时，再补明确的低延迟配置。周期 IDR 政策应和恢复能力一起评估；目前整链恢复依赖 IDR，不能照搬无限 GOP 而没有对应恢复机制。直接 NVENC/AMF/QSV 后端是后续选择，使用 MF 并不等于没有硬件编码。

## P2：码率反馈需要和显示健康分离

当前新加的 VideoRate 使用发送准入到输入退休确认的时间，约一秒选取一个探针。退休包括成功消费和被清空的输入，codec 收到输入也不代表已显示。一次次丢链仍可能快速退休，因此不能只靠这个反馈判断显示健康。

建议保留退休反馈作为字节/包信用，另提供解码输出延迟、真正显示/提交进度、丢链次数、IDR 请求原因和实际发送吞吐。分别识别网络拥塞、解码不足和显示积压。借鉴 Moonlight 的网络丢帧、主机处理时间和解码耗时统计。RustDesk 的 QoS 规则可以参考，反馈量的定义也必须对应。

## P2：光标与视频分离

Windows WGC 当前启用光标入画，Flutter 触控板又绘制一个本地光标。两者不同步时可能出现重复光标和操作已经移动、远端光标稍后追上的感觉。纯观看时，光标变化也可能增加画面更新，是否触发整帧工作要实测。

RustDesk 有独立 CursorData/CursorPosition 服务。建议通过共享 Host 契约报告形状、热点、位置、可见性，再在接收端独立绘制。必须同时实现仅观看者和多个观看者的真实光标状态，不能只关掉源端光标。

## P2：定时唤醒、复制和 GPU 开销

- 采集/编码循环 1 ms sleep，解码线程 1 ms wait_for；每个活动会话都可能频繁唤醒。MediaCodec/MFT 的事件驱动输入输出值得参考，但 codec 没有输入时也可能稍后输出，不能简单换成无限等待输入。
- Dart 每 33 ms 查询退休和关键帧状态；自带平均约半个周期的确认等待。120 FPS 时也按约 30 Hz 确认，天然成组返还额度。可合并成原生进度事件，保留低频连接存活检查。
- 输入已有 8 ms 的移动合并，按键、按钮也进入同一计时批次。可继续合并 pointer move，但让按下、释放和关键按键及时 flush；避免把批处理节省变成固定交互等待。
- 压缩数据在 Dart 经 FFI 复制到插件，再复制到平台 codec 输入缓冲；接收 Link 的 MessagePack readBytes 已用 Uint8List.sublistView；审查后另发现 Android 源端 owner 桥仍有 Base64/JSON，现已按上节删除。原生接收直连 codec 可以进一步减轻 UI isolate；优先级低于积压与重置修复。
- Windows 发送端每帧创建视频 processor input/output view，几何矩形也每帧重复设置。可在资源生命周期允许时缓存稳定输出资源对应的 view。
- Windows 接收端新方案仍共享受保护的 D3D11 immediate context，并在新帧上 CopyResource + Flush。它已移除了 raster 中的颜色转换和应用互斥锁，但不是完全没有驱动同步。要用 GPU/Flutter trace 确认阻塞后再评估 fence 或资源互操作；不要直接撤掉必要的保护。

## 推荐顺序与验证

1. 修正过载状态机；增加 30/15/8 FPS、延迟输出和突发输入场景，再在 Android 实测输出合并。
2. 将原始帧准入与下游背压贯通，记录每级队列年龄、reset/IDR 原因，验证画面不会越看越旧。
3. 测关键帧峰值和 MF 编码延迟，补低延迟配置；验证自采集时的 GPU/桌面响应。
4. 做共享通道的交互隔离，测试视频与文件传输同时进行时的按键响应、反馈及时性和取消延迟。
5. 依据实际数据决定媒体传输、光标分离和原生接收桥接的投入。

同机自采集同时做采集、转换、编码、解码、转换和 Flutter/DWM 合成，资源竞争可能比手机观看电脑更明显。它与接管鼠标无关；现有调查不足以把整个桌面卡顿归因于某一个锁或 Flutter raster。

最低限度测量：捕获时间、编码输入/输出、发送准入/写完、接收/解码输出/提交显示的本机单调时间；每帧大小；各队列最大年龄；IDR/reset/输出丢帧计数；CPU 与 GPU Video Encode/Decode/3D。不要跨设备直接相减未同步的时钟，也不要将 Surface 提交叫作物理屏幕显示。分别测局域网、限速/延迟/丢包、文件并发、纯观看与交互；看 p50/p95/p99，不能只看平均 FPS。

## 上游依据

- [Moonlight Android 输出合并与 pacing](https://github.com/moonlight-stream/moonlight-android/blob/b48494cb96bff23d8886c4775cc4f39a1075495d/app/src/main/java/com/limelight/binding/video/MediaCodecDecoderRenderer.java#L1014)
- [Moonlight Android 两个输出的队列边界](https://github.com/moonlight-stream/moonlight-android/blob/b48494cb96bff23d8886c4775cc4f39a1075495d/app/src/main/java/com/limelight/binding/video/MediaCodecDecoderRenderer.java#L1065)
- [Sunshine NVENC 码率控制与 VBV](https://github.com/LizardByte/Sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/nvenc/nvenc_base.cpp#L258)
- [RustDesk QoS](https://github.com/rustdesk/rustdesk/blob/1.5.3/src/server/video_qos.rs)
- [RustDesk 捕获帧协调](https://github.com/rustdesk/rustdesk/blob/e78e6ab0eeff817f3d429bb238ca72c8975c8210/src/server/video_service.rs)
- [RustDesk 光标形状与位置](https://github.com/rustdesk/rustdesk/blob/e78e6ab0eeff817f3d429bb238ca72c8975c8210/src/server/input_service.rs#L330)
