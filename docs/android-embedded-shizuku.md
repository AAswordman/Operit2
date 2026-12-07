# Android 内置系统服务

OP2 内置 owner-only Shizuku 分支，沿用 API 13 与 Binder 协议，库中保留 UserService 实现但应用不调用，
只服务本应用。工具与权限中的 Shizuku 设置入口可管理 Root 启动、无线调试配对、
自动发现、电脑 ADB 激活及外部 Shizuku/Sui 选择。
入口在已授权和未连接时均可打开；状态仍来自真实 Binder 授权检查。
新终端通过 `IShizukuService.newProcess` 直接启动专用 `app_process`，使用一次性 nonce
向本应用所在用户的 Provider 发布 Binder。已经建立的终端仍持有原进程 Binder，
不将旧会话 PID 发给另一个进程。无需外部管理器的 Provider、UserService 注册与类加载。

## 许可与来源

- Shizuku：Apache-2.0，固定源码版本与许可见 `tools/apps/builtin/android-shizuku/README.md`。
- Shizuku-API：MIT；保留使用中的 server-shared 来源及许可。
- 许可随库打入 Android assets，修改的上游文件包含 Operit 修改说明。
- Stellar（MPL-2.0）和 ShizukuX（Apache-2.0）仅研究生命周期机制，未复制代码。
  未引入黑域代码。

## 故障修正

Android 17 的 `IPackageManager.getInstalledPackages(long,int)` 返回
`PackageInfoList`，旧兼容库的返回类型为 `ParceledListSlice`；用户列表也变更了签名。
内置服务只连接 OP2，因此已删除独立管理器的应用列表、第三方授权配置与全量包扫描。
内置服务启动发布仍需要枚举用户，统一由 `SystemUsers` 调用实际系统签名，
错误保留原始原因。

## 内置结构与界面

`app.operit.shizuku` 集中管理首页、配对、Binder Provider 和恢复生命周期。
`tools/apps/builtin/android-shizuku` 是 OP2 的 Android 库模块，只参与 OP2 APK 构建；
没有独立应用入口、独立 APK 或发布配置。已移除 rish 客户端及其原生库，
交互式 PTY 终端和非交互式命令均使用 Shizuku Binder 的 `IShizukuService.newProcess`。
交互终端在独立进程中执行 JNI PTY 操作，普通管道 FD 通过自己的 Binder 交给应用，
保留尺寸调整、退出码和 owner 死亡清理。非交互式命令包括 UI server 部署、系统查询
和恢复权限准备，直接读取进程管道。两条链路都不依赖管理器 Provider 的 UserService 接入。命令执行关闭标准输入、并行读取标准输出与错误输出，
在同一超时预算内等待退出并清理进程。外部 Root Shizuku 的普通 shell 命令通过现有
Host 原生身份边界转为 UID/GID 2000 后执行。
SDK 13.1.5 的 `Shizuku.newProcess` 为私有方法，直接进程调用使用现有 AIDL 接口，
并将返回的标准输出与错误输出描述符包装为自动关闭的输入流。

首页卡片、主题、图标、配对引导和通知 RemoteInput 来自原版源码。
配对时进入系统无线调试页面，在 OP2 通知中输入六位配对码；
首页不再提供手填端口和配对码表单。未引用的管理器资源和文案已裁掉。

配对服务消失时，通知立即恢复搜索并撤销旧端口的输入操作；发现新配对端口时创建
新的回复凭据，避免旧通知的输入操作被改写到另一个端口。提交配对码后停止发现，
同一服务实例只执行一次配对，发现回调不会覆盖正在配对的通知。
连接失败通知可展开查看原始异常（含系统连接错误），日志同时记录目标端口，
不记录配对码。`无法连接至无线调试服务` 对应 TCP 连接异常，不能单凭这句话
确定是失效端口、系统网络限制还是其他连接故障；需结合原始异常判断。
配对和激活的 Socket 连接在普通作用域中明确使用发现端口，避免 Kotlin Socket
接收者的 `port` 属性遮蔽目标端口，导致实际连接 `127.0.0.1:0`。

已有 shell/Root 授权时，手机全屏与普通窗口的视频通过 UI server 的系统显示镜像
直接写入 GPU Surface，再复用硬件 AVC 编码器和已有码率、帧率反馈。窗口视频按目标
显示的坐标裁切；全屏无需创建语义连接。Android 12+ 使用 DisplayManager 指定源显示，
Android 11 使用 SurfaceControl 的显示 layer stack。缺少特权授权时，在开始视频前选择
MediaProjection；已选择的特权采集失败直接报错，不改用录屏授权。owner 断开时释放镜像。

首页不设右上角菜单。外部 Shizuku/Sui 直接在独立大卡片中连接与授权，
不再拆成选择后端和请求授权两步。内置服务启动时自动配置开机恢复，
无需额外开关，Root 与非 Root 的说明写在各自启动卡片中。
顶部状态卡提供停止操作，并显示实际授权、恢复准备状态。

Root 激活时由原生启动器先离开应用内存 cgroup，再一次性设置 shell 附加组、
GID/UID 2000 和 SELinux shell 域，然后才创建守护进程与 ART 服务。
转换失败即拒绝启动。服务及其直接启动的终端和命令子进程继承该身份，
内置链路不依赖每条命令启动时检查 UID 0 再降权。
外部 Root Shizuku 仍可能运行在 UID 0，因此现有外部传输的身份约束继续保留；
显式 Root 命令和 Root 模块本身仍执行用户授权的 Root 操作。

## 生命周期

启动器持有实例锁、脱离会话并关闭继承的描述符，不将服务生命绑定到 ADB 连接。
最多重启五个异常退出的子进程；用户停止、APK 被替换/移除时退出守护。
更新后由新 APK 的恢复入口解析新路径。

内置服务成功启动后自动配置恢复；电脑激活后的 Binder 接入也会调度该准备过程。
ADB 模式在解锁前通过设备保护存储中的配对身份执行一次有界激活；
首次解锁、应用更新和 Binder 死亡可调度带 Binder 验证的恢复。
Android JobScheduler 负责等待网络和失败后的指数退避，不增加常驻轮询。
Root 恢复使用原先授权的 Root 通道；ADB 恢复使用保存的配对身份、重新发现当前端口，
无线激活后由内置服务授予 WRITE_SECURE_SETTINGS，保存并关闭 ADB 授权超时，
恢复开发者选项、USB 与无线调试开关。系统仍须允许重新开启无线调试。
停止内置服务或切换到外部服务会取消任务并还原原先的授权超时，
不会自行切到其他服务或身份。

断开 Wi-Fi 不主动终止已经启动的服务。关机必然终止进程，恢复指重新激活；
非 Root 的自动恢复仍受 Android/OEM 无线调试政策约束。

## 验证记录（2026-11-23）

- 内置库 Java/Kotlin、OP2 Kotlin 接线与 Manifest 合并通过；原生配对库/启动器覆盖
  arm64-v8a、armeabi-v7a、x86、x86_64。
- 故障手机前期独立诊断复用生产启动器和当时的包枚举实现：Root 启动后的真实身份
  为 UID/GID 2000、`u:r:shell:s0`，有效 capabilities 为 0；用户 0/10 分别枚举
  510/469 个包，均含 app.operit。
- 杀死诊断子进程后出现新的 PID，身份和枚举结果相同；诊断正常退出后守护停止。
- 独立 DEX 加载内置服务构造与命令实现，以 UID 2000 执行 `id` 和
  `dumpsys usagestats` 成功，exit=0。此检查直接调用服务，不经过已安装旧 APK 的
  Provider/UserService 接入链。
- Flutter 设置页静态分析通过；设置入口用 widget 测试覆盖已满足/未连接仍可操作。

- 原版界面版本已打入 OP2 debug APK 并保留数据安装到故障手机；此次复用已有
  Flutter/Rust 产物，重建 Android Host、内置库和 APK。
- 清理后的 Java/Kotlin、Manifest、资源以及四种 ABI 的原生启动器检查通过；
  APK 已重新安装，确认不包含 rish。实机点击 Root 启动后，首页显示
  “内置 Shizuku 正在运行 · API 13 · UID 2000 · 已授权”，服务进程实际属于 shell。
- 实机已打开原版首页和配对引导，系统配对窗口开启后，OP2 通知已显示
  “已找到配对服务”。尚未通过通知完成配对，不能视为完整配对成功。

完整 OP2 Provider/UserService 调用和真实重启恢复尚未完成验证；
没有重启手机或切断其 Wi-Fi。独立诊断成功不代表完整应用接入链已经验证。

## 首页交互验证（2026-11-24）

- Android Host 与内置库重新打包成功，并保留数据安装到同一手机，复用现有 Flutter/Rust 产物。
- 实机首页无右上角菜单，外部授权卡片可直接点击“连接并授权”；配对与引导合并为一个入口。
- Root 激活后无需额外开关，实测恢复状态自动启用。切换到外部服务后，
  内置服务退出、恢复状态关闭，外部卡片显示“已授权”；重新激活内置服务后恢复再次启用。
- 修正同步 `exit()` 在服务退出早于 Binder 回复时误报失败、阻断外部切换的问题。
- 此轮没有重启手机；开机恢复的实际成功率仍不以界面状态作为验证结论。


## 2026-11-30：停用应用侧 UserService 与冻结调查

手机 `V2055A` 的只读现场记录：

- 外部 `shizuku_server` PID 28135 已启动 UserService 子进程 PID 10743，日志出现
  `starting service app.operit.debug/app.operit.AndroidTerminalUserService...`。
- 紧接着 `ShizukuServiceStarter` 报
  `provider is null moe.shizuku.privileged.api.shizuku 0`，之后服务端记录 30000 ms 启动超时。
  应用原来只等 10 秒，因此先报 Binder 未返回。该次启动失败定位到管理器 Provider 回传阶段。
- 同次调查时外部管理器 `moe.shizuku.privileged.api` PID 1104 的 `/proc/1104/cgroup`
  为 `4:freezer:/frozen`，对应 `/dev/freezer/frozen/freezer.state` 是 `FROZEN`。
  `/proc/1104/status` 显示 `D (disk sleep)`；仅看 D 状态不足以判定冻结，此处有 freezer 状态证据。
- `shizuku_server` 和已存在的 `com.android.shell:operit-ui` 均位于 `4:freezer:/`，
  未与管理器一起进入上述冻结组。失败的 UserService 子进程已退出，未取得它的 cgroup 快照。

这确认了管理器当前被冻结，以及失败启动依赖其 Provider；没有超时当时的完整冻结事件，
因此不能把两者写成已经证实的时序因果，也不能认定 UserService 子进程自身被冻结。

保留实现的 `UserServiceManager` 通过服务端 `Runtime.exec("sh")` 派生子进程，
没有单独迁移 cgroup。`daemon(false)` 只决定客户端回调全失联后的销毁行为，不授予
冻结豁免或前台进程优先级。`ServiceStarter` 发布 Binder 还需要访问管理器 Provider，
所以管理器冻结或 Provider 获取失败也会表现为“终端没响应”。Android 的 cached-app
freezer 会操作 Binder 冻结与进程冻结；厂商还可使用独立 freezer cgroup。
本次设备使用的 `/dev/freezer/frozen` 属于实机状态证据，未定位具体厂商策略触发者。

应用侧已删除 `bindUserService`、连接标签与 `AndroidTerminalUserService`；使用
`AndroidTerminalProcess` 直接启动并向本应用 Provider 发布 nonce 绑定的端点。
发布方 UID 必须与授权 Shizuku 的 UID 一致，接收方按 owner UID 校验每次终端操作。
服务端内置 UserService 源码和兼容 Provider 分支保持保留，应用不再使用。
普通应用直连 shell Unix socket 需要额外 SELinux 权限，因此仍用 Binder 传普通管道 FD。

按用户要求，本轮只读日志和源码审查，没有运行测试、编译、打包或安装新版本。

## 2026-12-01：无线配对与 Debug 内置服务启动验证

- vivo V2055A（Android 14 / API 34）保留数据更新 `app.operit.debug`。
  ADB TLS 改用内置 Conscrypt 2.10.0 的公开接口后，通过系统配对窗口获取配对码，
  在应用通知中输入并发送，18:24:44 应用记录 `Pair succeed`，系统设备列表新增 `operit`。
- 配对期间发现应用进入 vivo 的 `/frozen` cgroup，服务发现回调延迟。
  通过应用“持续任务”入口允许后台运行后，通知正常发现配对服务并完成交换。
- 随后无线启动报 `Embedded service did not connect within 15 seconds`。
  手机原生启动器只允许正式版和模块包名，缺少 `app.operit.debug`；直接执行已安装的
  Debug 启动器返回 64，未产生服务进程。补齐 Debug 包名后重新构建并覆盖安装。
- 19:10:06 从应用“通过无线调试启动”卡片点击“启动”成功，界面显示
  “内置 Shizuku 正在运行”“已授权 · 已启用自动恢复”。`operit_shell` PID 9638
  实际 UID/GID 均为 2000，SELinux 为 `u:r:shell:s0`，有效 capabilities 为 0，
  freezer 路径为 `/`。此验证走应用保存的配对身份、ADB 启动器和 Provider/Binder 回传链。
- Debug 构建通过，相关 Node 检查 8 项通过；复用了现有 Flutter/Rust 产物。
  正式版因签名不同未覆盖安装；未在本轮验证重启恢复。
