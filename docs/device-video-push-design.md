# Device video push over Runtime and Link

实现日期：2026-11-30。当前源码已将查看器的逐批视频 Call 替换为持续 Watch，
以独立 ReverseStream / Link Push 提交接收端反馈。采集 API、H.264 编码和已有
Link 载体保持原有职责。实际帧率与端到端延迟仍需重新打包后用设备测量。

## 数据路径

```text
viewer                         Runtime / Link                       owner Host
  | watchDeviceVideo(config)         |                                  |
  |--------------------------------->| open native session               |
  |<-- opened(session, feedbackToken, codec, geometry) ------------------|
  | initialize decoder / texture     |                                  |
  | submitDeviceVideoFeedback        |                                  |
  | Ready + budget ----------------->| start_surface_video(sink) -------->|
  |                                  |<-- native output notification ---|
  |<-- packet(epoch, sequence, PTS, keyFrame, binary data) ---------------|
  |<-- packet ... within credits     |                                  |
  | cumulative retiredSequence ----->| release credits / update encoder  |
  | cancel Watch ------------------->| remove authority / close native   |
```

`opened` 在首帧和 Ready 之前发送。查看器根据协商元数据初始化解码器和输入几何；
收到 Ready 后 Runtime 才接入原生输出。原生采集编码会在 open 时启动，其输出队列
已有上限；Ready 控制的是持续输出订阅。每次 collect 都创建独立资源，不使用共享
热流 replay，也不需要额外的远程桌面 socket。

## Runtime 接口

`RuntimeDeviceSurfaceService` 提供以下 annotated routes：

- `watchDeviceVideo(windowId, maxWidth, fps, bitrateKbps, targetNodeId)`：冷事件流。
- `submitDeviceVideoFeedback(sessionId, feedbackToken, feedback, targetNodeId)`：
  带类型的反向输入流，反馈包含 Ready、累计 retiredSequence、请求 IDR 和帧率/码率。

原来的 `openDeviceVideo`、`readDeviceVideo`、`closeDeviceVideo` 网络接口已经删除。
事件包含 opened、packet、failed；packet 带 epoch 和几何信息，切 epoch 时重置参考链。
压缩数据通过 serde bytes 保持 Link 的二进制表示。协议台账已追加 v36，生成接口随之更新。

反馈权限绑定本次订阅的随机 token 和 Host 身份，每个订阅只接受一个反馈 writer。
反馈完成或取消会结束视频。Watch 取消时同步删除反馈权限，再通过 Host scheduler
关闭精确的原生会话。原生 open 尚未返回时取消也由资源 guard 负责迟到结果的释放。

## 发送窗口与拥塞

在调用 Watch collector 之前，每个 AU 必须同时取得以下额度：

- 最多 12 个未退休 AU。
- 最多 4 MiB 未退休压缩数据，单个 AU 也必须处于该上限以内。

ledger 保存已准入的 sequence 和实际字节数。累计退休只允许指向已发送的 sequence；
重复、旧反馈不会新增额度，确认未发送序号会显式失败。epoch 改变不会重置此 ledger。
因此在 Runtime、Link、转发或客户端队列里尚未退休的数据也计入同一窗口。
Opened 和终止错误各至多一个，不依赖视频额度。

Host 到 Runtime 的输出 mailbox 容量为 1。桌面 pipe reader 和转发 worker 的缓冲也有上限；
各原生编码器保留现有的 60 AU / 8 MiB 队列限制。完整内存预算还包含这些独立缓冲，
4 MiB 指端到端未退休的已准入 AU，并非整个进程的视频内存。

AU 等待发送窗口超过 200 ms 时，Runtime 放弃当前尚未发送的链及其剩余 batch，
发送 discardPending 控制。Host 清理尚未发送的参考链、递增 epoch、要求 IDR。
Runtime 跳过缓冲中旧 epoch 的 batch，然后继续新链。已准入可靠传输的数据继续
占用原 ledger，收到真实退休进度后释放；这部分数据不能从网络中撤回。

Link 通用 Watch batching 每轮最多 32 个事件，达到约 256 KiB 编码字节后交回 writer，
并保留 Watch 间的轮转公平性。字节预算会包含使其越过阈值的最后一个事件；AU 不拆分。
现有加密逻辑消息内部不新增交错，不改变 nonce 顺序和载体协议。

## Host 与桌面 helper

统一 Host contract 拆为 open、start(sink)、update(feedback)、close。sink 在原生输出
专用 worker 上等待 Runtime 的有界 mailbox，不阻塞编码回调和反馈命令。

Windows、macOS、Linux 使用 ODV2：open 回复控制元数据，start 后 helper 主动写出
完整二进制 AU batch，update 无逐帧应答。stdin 控制循环与 stdout writer 独立，
编码队列锁在写 pipe 前释放，错误通过终止事件传递。关闭会话终止 helper lifetime pipe。
详细字段见 [helper IPC](device-video-helper-ipc.md)。

Android 在现有 owner capability 内保留一个专用输出 worker，以本地条件变量等待
MediaCodec 回调产生的输出；反馈通过独立 update 调用，不随下一批数据一起提交。
Java 输出等待使用 Host 的 service capacity，避免长期占用普通短任务 worker；
本地空闲等待每 30 秒返回空批次，处于 owner capability 的 120 秒请求期限之内。
这层 Android 本地 JSON/base64 表示仍存在，本次修改没有将其改成二进制 JNI 通道。

## 查看器与退休语义

Flutter 使用可主动 cancel 的 StreamIterator。隐藏、切窗口、重试、修改分辨率和销毁
都会取消 Watch，不依赖下一帧到达或 close RPC 成功。解码器在 opened 后创建，
几何同时来自 opened；静态桌面也能完成初始化和清理。

fvp 提供累计 retiredPackets：原生 worker 消费并释放压缩输入，或显式丢弃整段参考链，
才更新退休计数；正在 decode 的旧输入会阻止更新越过它。WebCodecs 根据输出和显式
reset 退休输入。控制器将本地累计 ticket 映射回网络 sequence，并处理等待关键帧时
主动跳过的 AU。接收、append 返回、输入退休和物理显示分别具有独立含义；当前反馈
不宣称已经测量物理呈现。

反馈检查周期为 33 ms，进度或设置变化时发送，静态状态每秒保活。反向发送器 paused
期间不累积待发反馈，恢复后提交最新进度。Ready 在 decoder 初始化及反馈流监听后发送，
不会等第一帧。原来依据 read RPC 耗时调整码率的逻辑已经删除；本次保留用户码率预算和
热状态帧率限制，未增加未验证的自动网络码率控制器。

## 验证范围

针对真实实现检查二进制 framing、无 read 命令的持续输出、stdout 阻塞时反馈可达、
累计 ledger 的帧数/字节限制、无效与重复确认、首帧前 Ready、反馈唯一 writer、
静态订阅取消、迟到 native open 清理及 Flutter 输入/窗口生命周期。
已通过 Flutter 控制器/交互回归 14 项、Runtime 生命周期与额度测试 5 项、Link 会话测试
14 项、Dart 生成器测试 6 项、Python helper 协议/推送测试 5 项及 Rust helper 解析测试 4 项。通用原生解码队列
测试通过，Windows helper 语法检查及 Windows Host cargo check 通过（包含 helper 编译）。
各平台真实设备、打包应用、吞吐和端到端延迟是独立验收项。

最后一次将本地 GPU 清理提前到反馈关闭确认之前后，静态检查无 error/warning
（保留代码风格 info）；Flutter 重跑在测试启动前被公共资源 hook 阻断：
`plugins/packages/buildin/super_admin/src/tools.ts:351` 的 `TerminalExecEvent` 未定义。
上述 14 项通过记录对应此前完整回归；最后这处清理顺序调整尚未完成重复运行。
