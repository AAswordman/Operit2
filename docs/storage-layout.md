# 存储目录审计与非共享工作区决策

本次审计先读取当前代码，再决定非共享工作区归属。以下是代码定义的目录结构，不是对某台手机已经存在的文件进行枚举。`A` 为 Host 默认应用数据根，`R`、`W` 为用户配置的 Runtime、工作区基目录，`I` 为客户端身份 ID。默认配置下 Android 的 `A` 为应用 `filesDir`，`R=A/runtime`，`W=A/workspaces`；用户可改变 R/W，所以不能假定它们始终私有或相邻。

## 修改前的现有目录树

```text
A/                                    Host 应用数据根
├── client/                            客户端配置，不属于某个 Core 身份
│   └── link/local_runtime_storage.json # R、W、身份列表、当前身份等
├── runtime/                           默认 R（配置后可能位于别处）
├── workspaces/                        默认 W（配置后可能位于别处）
├── android-runtime/                   Android 终端资产，Host 私有
│   ├── <abi>/rootfs/                  内置终端系统
│   └── distributions/<instance>/      用户安装的终端系统
├── data-rescue/                       维护导入日志、暂存和完成记录
└── projects/<nodeId>/<目录名>/         上一版新增；绕开身份目录，待撤销

R/
└── identities/I/                     当前 Core 的 runtimeRoot
    ├── config/
    │   ├── preferences/
    │   │   ├── workspaces.preferences.json  工作区 ID、名称、folders[]
    │   │   └── *.json                       各业务配置；所有权由各 Store 决定
    │   └── vfs_mounts.json             授权/外部挂载后端记录
    ├── data/
    │   ├── database/operit2.sqlite     聊天等业务表；聊天用 workspaceId 关联登记
    │   ├── chat_outputs/              未绑定工作区的对话产出（同步）
    │   ├── chat_output_bindings/       对话产出位置绑定（同步）
    │   ├── chat_attachments/          旧附件目录（同步）
    │   ├── attachment_sources/        本机附件来源
    │   ├── user_assets/               用户资源
    │   └── memory/                    记忆内容
    ├── extensions/{device,space}/     扩展安装、配置和状态
    ├── plugin_data/{device,space}/    插件持久数据
    ├── space/                        空间成员和拓扑等
    ├── link_access/                  节点身份、授权和协议状态
    ├── sync/                         本机事务日志、文件清单和订阅
    ├── state/                        当前聊天等状态
    ├── websession/                   浏览器书签、历史和下载
    ├── models/local/                 模型与引擎
    ├── cache/                        缓存
    ├── temp/                         临时文件
    ├── exports/                      导出
    ├── logs/                         日志
    ├── terminal/rootfs/               已有部分 Host 的终端系统位置
    └── local_workspaces/<目录名>/     上一版一般 Host 新增；待归并

W/
└── identities/I/                     当前 Core 的 workspaceRoot
    └── <目录ID或旧目录名>/             同步工作区本体
        └── .operit/
            ├── config.json
            ├── sync.json
            └── backups/<聊天作用域>/  文件编辑快照

外部文件夹/                             原位置，不复制进 R/W
```

原生桌面默认 A 分别由 Windows APPDATA、Linux XDG 数据目录、Apple Application Support 决定。Web 使用 Host 管理的浏览器存储和逻辑 runtime/workspaces 根，不能套用 Android 物理目录。

## VFS 和生命周期的已有边界

| 项目 | 当前规则 |
| --- | --- |
| `/operitapp/data/...` | 映射当前身份 R/identities/I 下的 Runtime 相对位置；其中 `/data/data/...` 是现有命名映射，不是多了一层物理 runtime |
| `/operitapp/workspaces/...` | 映射当前身份 W/identities/I；被工作区文件扫描器同步 |
| `/operitapp/outputs/...` | 映射 Runtime 的 data/chat_outputs |
| `/virtual/...` | 平台原生目录或 vfs_mounts.json 中的授权后端 |
| 工作区登记 | 复用 WorkspacePreferenceStore；元数据随 Space 同步，非共享工作区地址保留所属节点 |
| 文件同步 | 只扫描 RuntimeStorageLayout.MANAGED_FILE_ROOTS；不是遍历整个 Runtime；不复制链接、执行位或独立空目录 |
| 数据库备份 | 只复制 operit2.sqlite，不包含独立配置、附件、工作区 |
| Runtime 快照 | 遍历当前 Runtime，按 Host 私有目录策略排除；不遍历独立 W |
| 数据救援 | 遍历全部身份的 R/W 和应用附加目录；拒绝符号链接等不支持的对象；保留目标 Host 私有系统 |
| 删除身份 | 仅移除客户端登记，现有规则保留文件 |
| 删除工作区 | 删除无其他工作区引用的共享本体，保留外部目录；仅根据旧共享路径判断应用所有权 |

主要依据：RuntimeBootstrapManager.pathsForConfig、RuntimeStorageLayout、WorkspacePreferenceStore、PathMapper、NativeRuntimeStorageHost、RawSnapshotBackupManager、NativeRescueHost、WorkspaceUtils.deleteWorkspaceFiles。CoreNode 所有权只决定同步归属，不能代替备份或文件生命周期规则。

## 已确认的问题

上一版同时出现 `runtime/local_workspaces` 与 Android `A/projects/<nodeId>` 两种布局，没有统一逻辑根。后者没有复用身份树；一般 Host 的目录会进入 Runtime 快照，Android 目录不在该快照的 Runtime 范围。显示名称作为目录键会让同名项目复用同一文件夹。已有删除逻辑无法识别新增内部目录。

## 决策

1. 非共享工作区属于持久业务文件，逻辑根统一为 `runtime/data/local_workspaces`，与现有 `data/chat_outputs` 等文件数据并列，登记为 CoreNode 所有，不进入 MANAGED_FILE_ROOTS。复用 `/operitapp/data/data/local_workspaces`，不再将内部项目表示成平台绝对路径。
2. 物理目录仍由 Host 决定。一般 Host 使用当前身份 Runtime 下该目录；Android 必须以系统 `context.filesDir` 为物理根，固定使用 `filesDir/runtime/identities/I/data/local_workspaces`。`OPERIT_ANDROID_INTERNAL_ROOT` 由 AndroidRuntimeAssets 从 `context.filesDir` 写入，不采用用户配置的 R/W；只从当前 Runtime 根读取身份段。用户把 R/W 自定义到 sdcard 或其他外部存储时，非共享工作区的位置保持不变。VFS 和 RuntimeStorageHost 必须解析到同一位置。

Android 默认 PRoot 的 `filesDir/android-runtime/<abi>/rootfs` 是持久环境。随包镜像仅供首次安装，APK 更新、镜像哈希变化或安装标记丢失都不重装已有目录；安装标记记录最初镜像。首次安装先解压到同级暂存目录，成功后发布；标记存在但目录缺失时报告错误，避免自动创建空白环境。模块版同样保留已经安装的 rootfs。升级更新 APK 原生程序链接，环境内的软件包和文件由用户管理。
3. 按用户要求，新建工作区同时创建共享、非共享两份工作区，两者磁盘目录名均为工作区名称，不新增 UUID。仅接受单层跨平台合法名称；同一身份的工作区名称唯一，创建前检查两处同名冲突，不复用、不覆盖、不自动加编号。工作区登记原有的 ID 保留。共享目录仍为主目录，非共享挂载使用独立相对别名 `<工作区名>（非共享）`，避免现有文件工具路由重名；列表显示相同工作区名及“共享／非共享”标签。
4. 保留工作区登记的既有位置、外部授权登记和共享目录同步协议。节点地址代表位置，不代替身份存储键。后续手动创建内部工作区只允许选择尚未创建的类型，名称取自当前登记的工作区；不接受自定义名称，不创建第三份。卸载挂载保留文件，用户创建非共享或共享工作区时可重新挂回未被其他工作区占用的同名目录。旧工作区不在启动时自动增建目录。
5. 修改时同时核查备份范围、恢复保留规则及删除归属。原有数据不自动移动、不删除，不能将上一版位置当作可丢弃缓存。未部署路径的清理与已存在文件的迁移必须区分。

6. Runtime 快照继续备份配置与运行数据，不扩展为开发项目打包器；与独立共享工作区本体一样，非共享工作区不进入普通 Runtime 快照，恢复快照也不删除非共享工作区。完整数据救援仍包含项目所在的 R 或应用附加目录：普通文件使用已有救援契约，遇到符号链接明确拒绝，不声称该 ZIP 已能无损保存 POSIX 工程。数据库备份的范围不变。
7. 删除工作区清理无其他工作区引用的内部命名目录，外部目录继续保留；解除绑定和移除身份登记均保留文件。旧版路径中的数据与登记保持原样，不擅自做跨文件系统移动。

## 修正后的目录树

```text
R/identities/I/
├── config/preferences/workspaces.preferences.json # 继续登记名称、ID、folder 地址
└── data/
    ├── database/operit2.sqlite
    ├── chat_outputs/...
    └── local_workspaces/<目录名>/                  # 一般 Host 的非共享工作区

W/identities/I/<目录名>/                            # 新共享内部目录

Android context.filesDir/runtime/identities/I/data/local_workspaces/<工作区名>/
                                                 # Android 非共享工作区始终在私有存储
                                                 # R=A/runtime 时就是上面的同一路径
```

统一 VFS：`<所属节点>://operitapp/data/data/local_workspaces/<工作区名>`。`runtime/data/local_workspaces` 仅为存储接口的逻辑键，不能当作可配置 Runtime 根下的 Android 实际路径。典型物理地址为 `/data/user/0/<应用包名>/files/runtime/identities/I/data/local_workspaces/<工作区名>`，代码使用系统提供的 `filesDir`，不硬编码包名或 `/data/user/0`。
Android 即使将 R/W 设置到 sdcard，项目仍在上面的私有身份目录；调整 R/W 不改变该身份私有项目的位置。文件面板和终端使用 Host 的同一映射，RuntimeStorageHost 的读写也指向该位置。Host 未收到正确的身份根目录时明确报错，不猜身份或改放共享存储。

上一版 `runtime/local_workspaces` 与 Android `A/projects/<nodeId>` 不再用于新建；已有记录仍指向原位置。是否在设备上实际产生过这些目录，需要检查那台设备，不能由源码推断。数据救援会按原来的 R/应用附加目录范围处理它们。

本节决策在路径代码修改前写入。已验证命名双工作区创建、重名及重复类型拒绝、解除挂载后重新创建该类型时保留原文件，以及删除时清理两种内部区域。VFS 集成验证覆盖 Host 独立物理根、存储接口与终端原生路径一致、目录可发现及不参与普通快照；快照测试确认恢复时保留目标非共享工作区。Android 内部根来源已核对到系统 `context.filesDir`；Android 目标检查受 V8 下载及 NDK 链接环境阻断，尚未进行 APK 和真机验证。

“选择现有工作区”继续使用已登记的 ID 选择。弹窗按内容收缩，列表最高 320 逻辑像素，超出后滚动；路径使用单行省略，避免少量工作区撑出大片空白。

界面相关 65 个 Flutter 测试和 1 个侧边栏创建测试通过，包括三项选择时的弹窗高度、二十项时的滚动选择、类型标签和挂载绑定。提示词测试通过，确认非共享工作区拥有独立标签与开发任务指引。
