# 远程桌面性能调查：Operit、Sunshine/Moonlight 与 RustDesk

调查日期：2026-11-30。Operit 依据 `D:\Code\prog\assistance2` 当前工作区源码，
包括未提交的远程桌面实现；基础 HEAD 为 `abb051520`。这份调查没有修改运行代码，
没有编译、运行性能测试或验证用户当前安装包与工作区是否一致。

后续变更：同日根据本调查已把 Windows/macOS/Linux 视频 helper 的 JSON/base64
载荷改为[二进制 IPC](device-video-helper-ipc.md)，并释放输出队列锁后再写管道。
下文链路已按当前二进制 helper 更新，IPC 细节以该 IPC 文档为准。
此变更尚无原生编译、设备帧率或延迟验证结果。

接收端后续也已改为[原生 access-unit 直接解码](device-video-direct-receiver.md)，
删除了 Dart MPEG-TS 封装和 MDK 实时媒体读取链路。下文接收端部分记录的是
调查时的瓶颈；新实现和验证范围以直接解码文档为准。

## 编解码和传输的主要差异

调查重点是视频从 GPU 画面到观看端纹理的路径。helper IPC 已由另一项工作负责，
这里把当前工作区的二进制 helper 作为边界，不重复安排改造。

| 环节 | Operit 当前 Windows 路径 | Sunshine → Moonlight | RustDesk Windows H.264/H.265 显存路径 |
| --- | --- | --- | --- |
| 捕获 | WGC，D3D11 BGRA 纹理 | Desktop Duplication / WGC，D3D11 纹理 | DXGI Desktop Duplication，D3D11 纹理 |
| 色彩转换 | D3D11 VideoProcessor，BGRA → NV12 | D3D11 shader 转换到 NV12/P010 等输入格式 | hwcodec 的 D3D11 VideoProcessor，BGRA → NV12 |
| 编码接口 | Media Foundation 硬件 H.264 MFT | NVIDIA 原生 NVENC SDK；Intel/AMD 通过 FFmpeg 的 QSV/AMF | hwcodec 内部通过 FFmpeg libavcodec 调 NVENC/AMF/QSV |
| 网络视频载荷 | AU 字节、PTS、关键帧等，作为 routed readDeviceVideo 的二进制批次结果 | 编码码流切包，加 RTP/GameStream 视频头和 FEC | protobuf VideoFrame 内的压缩字节、PTS、关键帧标记 |
| 承载 | 现有 Link；ICE 路径是可靠有序 DataChannel，也有 relay 路径 | 视频专用 UDP；控制使用独立 ENet 通道 | 按连接使用 TCP/relay、KCP/UDP、WebSocket、WebRTC DataChannel |
| 接收至解码 | Rust/FFI → Dart 封 MPEG-TS → MDK 拆封 → 原生硬解 | common-c 重组编码帧 → 直接给硬件解码接口 | Rust 解 protobuf → hwcodec 直接解压缩帧 |
| Windows 显示 | MDK 原生渲染 → fvp D3D11 纹理 → Flutter Texture | FFmpeg D3D11VA 解码纹理 → D3D11 renderer/swapchain | D3D11VA 解码纹理 → GPU 转 BGRA → 原生 Flutter texture 插件 |

三者都支持硬件视频路径。不能把 Media Foundation 认定成软件编码，也不能把使用
FFmpeg 认定成软件编解码。主要差异在后端控制方式、编码帧到网络的接口，以及收到编码帧后
是否经过 Dart 容器封装和通用播放器拆封。

## Sunshine / Moonlight 的完整路径

Moonlight 是接收端，开源发送端对应 Sunshine。以下以 Windows 发送、H.264 为例。

```text
Desktop Duplication / WGC
  → D3D11 捕获纹理
  → GPU 共享纹理和 shader 色彩转换/缩放
  → NV12 编码输入纹理
  → NVIDIA: 原生 NVENC SDK
     Intel: FFmpeg h264_qsv
     AMD: FFmpeg h264_amf
  → H.264 压缩帧
  → GameStream 帧头 + RTP/视频分片头 + Reed-Solomon FEC
  → 专用 UDP socket
  → Moonlight common-c 收包、FEC 恢复、重组 NAL/DECODE_UNIT
  → Windows: FFmpeg avcodec_send_packet / avcodec_receive_frame + D3D11VA
     Android: MediaCodec input buffer / queueInputBuffer
  → Windows: D3D11 纹理渲染 / swapchain Present
     Android: MediaCodec 输出到 Surface
```

Sunshine 的 Windows GPU 转换代码使用 D3D11 shader 分别生成 Y 和 UV；捕获与编码设备
通过共享 GPU 纹理和 keyed mutex 协作。这里存在 GPU 复制和同步，并不等于整个链路零复制，
但没有必要把完整原始画面读到 CPU 再交给编码器。

当前 NVIDIA 实现有原生 NVENC 后端，以及可配置的 D3D11-on-CUDA 路径。
编码配置明确设置无 B 帧的 frameIntervalP=1、关闭 lookahead、zeroReorderDelay、
CBR，并在硬件支持时设置约一帧码量的 VBV。QSV 设置 async_depth=1、low_delay_brc=1；
AMF 也有 latency、async_depth 和 usage 等配置。重点是编码器自身的流水深度、前视和码控
受到明确控制，而非仅声明一个目标 FPS。

网络发送不是先封装 MP4/MPEG-TS：视频压缩帧直接成为 GameStream 包的载荷。
源码使用 RTP 头，但还有自定义视频分片/帧头，不能直接当普通播放器的标准 RTP 输入。
FEC 属于视频传输协议；视频加密按协商启用，不能概括成所有会话都无条件加密视频。
视频、音频和控制具有不同的 socket/处理线程，控制走 ENet 的可靠消息。

Moonlight Windows 的 FFmpeg 在进程内调用硬解接口，没有启动 ffmpeg.exe。
Android 直接把压缩帧交给 MediaCodec，输出给 Surface；它不是把解码后的 RGBA
图像逐帧交给上层 UI。

源码证据（固定提交）：

- [Sunshine GPU shader 转换](https://github.com/sunshinestream/sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/platform/windows/display_vram.cpp#L494)
- [Sunshine NVENC 码控配置](https://github.com/sunshinestream/sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/nvenc/nvenc_base.cpp#L251)
- [Sunshine QSV/AMF 编码器定义](https://github.com/sunshinestream/sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/video.cpp#L970)
- [Sunshine 视频切包、FEC 和 UDP 发送](https://github.com/sunshinestream/sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/stream.cpp#L1610)
- [Moonlight Windows 解码](https://github.com/moonlight-stream/moonlight-qt/blob/a85f933ed0bcdefd47e70719a3b8d2f98b840897/app/streaming/video/ffmpeg.cpp#L2202)
- [Moonlight Windows D3D11 渲染](https://github.com/moonlight-stream/moonlight-qt/blob/a85f933ed0bcdefd47e70719a3b8d2f98b840897/app/streaming/video/ffmpeg-renderers/d3d11va.cpp#L761)
- [Moonlight Android MediaCodec 输入](https://github.com/moonlight-stream/moonlight-android/blob/b48494cb96bff23d8886c4775cc4f39a1075495d/app/src/main/java/com/limelight/binding/video/MediaCodecDecoderRenderer.java#L1283)

## RustDesk 的完整路径

RustDesk 会协商 codec，并且保留 VP8/VP9/AV1 等其他实现。下面仅指核实过的
Windows H.264/H.265 显存编解码路径，不能套用到所有设备和会话。

```text
DXGI Desktop Duplication
  → D3D11 BGRA 纹理
  → Rust scrap → hwcodec C++
  → GPU VideoProcessor 转 NV12
  → FFmpeg libavcodec
     NVIDIA h264_nvenc / hevc_nvenc
     AMD h264_amf / hevc_amf
     Intel h264_qsv / hevc_qsv
  → avcodec_send_frame / avcodec_receive_packet
  → protobuf VideoFrame { encoded bytes, pts, key }
  → 原生连接 Stream
  → 接收端 Rust 解 protobuf
  → hwcodec avcodec_send_packet / avcodec_receive_frame，D3D11VA
  → GPU NV12 → BGRA
  → 原生 Flutter GPU texture 插件
  → Flutter 显示 texture
```

NVIDIA/AMD 编码使用 D3D11 硬件帧；Intel 从 D3D11VA 派生 QSV 设备/帧。
FFmpeg 在这里是硬件编解码 API 的统一封装。编码后的压缩数据会进入 CPU 内存用于网络发送，
避免原始像素回读不代表压缩数据没有内存复制。

传输层的精确区别：

- TCP/relay 使用有长度边界的 protobuf 消息。安全会话的应用载荷经过 secretbox 加密。
- UDP 打洞路径可以建立 KCP 可靠流，仍承载同样的视频消息。
- 本次固定源码也包含 WebRTC Stream；它使用可靠有序 DataChannel，DTLS 负责加密，
  并非把 VideoFrame 改造成 RTP 视频轨道。
- Stream 还支持 WebSocket。实际会话使用哪个连接，取决于构建与连接协商。

因此，RustDesk 的流畅不能简单归因于“视频都走 UDP”。它对我们更直接的参考是：
编码、网络接收、解码、纹理提交都在原生/Rust 路径中，Dart 不接收视频数据后再制作媒体容器。

源码证据：

- [RustDesk 编码帧到 protobuf](https://github.com/rustdesk/rustdesk/blob/459b4141ee9173583f91029ef039783416db411c/libs/scrap/src/common/vram.rs#L96)
- [hwcodec NVENC/AMF/QSV 选择与编码](https://github.com/rustdesk/hwcodec/blob/ec38ebaf2454269d4c5668a57e3813c6e5541be7/cpp/ffmpeg_vram/ffmpeg_vram_encode.cpp#L308)
- [hwcodec D3D11 解码与纹理转换](https://github.com/rustdesk/hwcodec/blob/ec38ebaf2454269d4c5668a57e3813c6e5541be7/cpp/ffmpeg_vram/ffmpeg_vram_decode.cpp#L197)
- [RustDesk 原生纹理提交](https://github.com/rustdesk/rustdesk/blob/459b4141ee9173583f91029ef039783416db411c/src/flutter.rs#L529)
- [RustDesk KCP 路径](https://github.com/rustdesk/rustdesk/blob/459b4141ee9173583f91029ef039783416db411c/src/client.rs#L5573)
- [hbb_common TCP 消息发送与加密](https://github.com/rustdesk/hbb_common/blob/4aa4ed26519b15ede45ca3fa5b955c687b4cd3ae/src/tcp.rs#L196)
- [hbb_common DataChannel 的可靠有序约束](https://github.com/rustdesk/hbb_common/blob/4aa4ed26519b15ede45ca3fa5b955c687b4cd3ae/src/webrtc.rs#L740)

## Operit 当前完整路径

```text
WGC 窗口/显示器 → ID3D11Texture2D BGRA
  → 多屏时 GPU 合成画布
  → D3D11 VideoProcessorBlt：缩放 + NV12 转换
  → MFTEnum2 枚举匹配 D3D adapter LUID 的硬件 H.264 MFT
  → IMFTransform ProcessInput / 异步事件 / ProcessOutput
  → H.264 access unit + pts + sequence + key
  → helper 二进制 IPC → Rust Host UiVideoBatch
  → routed readDeviceVideo 请求/批次响应
  → Link 二进制消息、认证加密及分片
  → ICE DataChannel 或其他已选 carrier/relay
  → 观看端 Rust/FFI → Dart DeviceSurfaceController
  → LiveTransportStream：H.264 AU → PES → 188 字节 MPEG-TS 包
  → FFI appendBuffer 内存复制
  → MDK stream:remote.ts 拆封
  → 平台原生硬件解码器
  → fvp 原生表面 → Flutter Texture
```

Windows MFT 已启用 MF_LOW_LATENCY、CODECAPI_AVLowLatencyMode 和禁止 B 帧的 Baseline。
它已经是真正的 GPU 输入硬件编码路径。D3D11 device 当前创建于默认硬件适配器，
编码器再按该 device 的 LUID 匹配；这不等于已经显式选择了屏幕所在 GPU。

当前 live presenter 指定 Windows D3D11、Android AMediaCodec、Apple VT、Linux VAAPI。
Windows fvp 的纹理路径包含 GPU CopyResource/Flush；没有发现这里逐帧读取完整 RGBA 到 Dart。
所以接收端要减少的是压缩字节跨层流转、TS 制作/拆封和通用播放路径，而不是去修一个
不存在的 Dart 原始像素解码循环。TS 位于接收端，不能说网络上正在发送 TS。

ICE provider 创建 ordered=true、默认可靠的 DataChannel。其协议栈是
SCTP / DTLS / ICE 所选网络路径；即使底层选中 UDP，业务语义仍是可靠有序消息。
这与 Sunshine 的视频 UDP 包协议不同。Link 现有加密分片也依赖有序消息重组，不能只修改
DataChannel 的 ordered 参数就转成实时视频传输。

关键本地入口：

- `hosts/windows/src/device_video.cpp`：捕获、GPU 转换、硬件 MFT。
- `hosts/common/device_video.rs`：当前 helper 二进制视频协议。
- `core/crates/runtime/application/src/services/RuntimeDeviceSurfaceService.rs`：视频 session、批次调用。
- `hosts/common/operit-host-native-ice/src/lib.rs`：当前 ICE DataChannel。
- `core/crates/node/runtime/src/peer/crypto.rs`：Link 加密消息及有序分片。
- `apps/flutter/app/lib/core/device/DeviceSurfaceController.dart`：连续发起批次 read。
- `apps/flutter/thirdparty/fvp/lib/src/live_transport_stream.dart`：接收端 TS 封装。
- `apps/flutter/thirdparty/fvp/lib/src/video_player_mdk.dart`：TS 输入和硬件解码选择。

## 符合现有架构的改造顺序

1. **把收到的压缩帧直接接到原生 decoder。** 定义统一的 open(codec/config/size)、
   submit(AU/PTS/key)、close 和 texture 输出接口，由原生呈现插件实现。观看端 Rust
   持续接收的 AU 直接进入该接口，Flutter 管 session、textureId、布局和输入。
   Windows 可采用 FFmpeg D3D11VA 或平台硬解接口；Android 采用 MediaCodec Surface；
   平台选择在 Host/插件实现内。删除该 live 路径的 Dart TS 制作及相应 TS 拆封环节。
   MDK 若有经核实可用的压缩 packet 输入接口可用于承接；本次没有确认该 API，不把
   appendBuffer 当作直接 packet API。这个改动可以与现有硬件 MFT 并行推进。
2. **将逐批 RPC 改为会话内持续二进制视频流。** open/close/configure/input 保留 annotated
   service 与统一权限；Runtime/Link 管 stream/session，Host 产出 AU，接收侧原生消费。
   每个 AU 带 codec config/epoch、PTS、关键帧和长度边界，不为通用播放器制作容器。
   从 request/read/response 变成发送端持续推送，消除依赖下一次客户端 read 的生产交付节拍。
   仅增加 Watch 并不会改变底层 SCTP/TCP 的传输语义。
3. **在 Link/Host transport 层建设明确的媒体承载能力。** Sunshine 式方案需要独立视频
   UDP/RTP 或等价数据报载体，并设计 MTU 分片、帧标识/重组、FEC、拥塞码率和安全机制。
   身份、权限、会话和路由继续复用项目架构，业务层不直接开 socket。控制使用可靠通道。
   也可选完整 WebRTC RTP 媒体轨道，由媒体引擎承接上述工作；当前的 TcpConnection 风格
   DataChannel API 不提供这一能力，需要显式扩展 transport/Host 契约。
4. **在 Windows Host 内控制硬件编码后端。** 可参考 RustDesk，以 libavcodec 封装
   NVENC/AMF/QSV；也可参考 Sunshine 的原生 NVENC SDK。将 backend 做成明确的 Host
   provider 与协商能力，不在共享 Runtime/Dart 写厂商分支，不做隐藏降级。
   延迟目标应落实到无 B 帧、无 lookahead、浅异步流水、受控 VBV 和 GPU 设备一致性。
   单纯把 MF 换成 FFmpeg 不能推导出更快；更换后端的价值是参数与 GPU 资源控制。

建议目标链路：

```text
捕获 GPU 纹理 → GPU 转换 → 硬件编码 AU
  → Host → 会话连续二进制媒体流 → Link 媒体承载
  → 观看端原生硬解 → GPU texture → Flutter
```

以实时性为第一目标，优先缩短编码输入至输出、网络交付以及收到 AU 至显示的链路时间。
提高 FPS、改 HEVC/AV1、改捕获 API 都不能代替这三项结构性工作。
本调查确认了源码结构和可移植的设计，没有测得整条链路的实际耗时，不能给出已实现的
毫秒收益或将任何一个环节宣判为当前安装包的已测瓶颈。未修改运行代码、未运行编译测试。
