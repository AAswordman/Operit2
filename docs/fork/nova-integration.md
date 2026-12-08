# Operit Nova 自用整合台账

## 范围和发布约束

- 维护分支：`fork/nova`；固定上游基线：`b5b9ee9d61439addc249d92524a6c6a071cc9629`。不整条 merge 旧打包分支，不回退上游新的 JS Promise-scope 和 PTY 架构。
- 本次目标 Android build **2080**，包名 `app.operit.test`、显示名 **Operit Nova**，保留用户 release 签名、DB34、Android debuggable 自救通道、Dart release/AOT 和 Rust release。不是 debug keystore 包。
- 仅发布 prerelease，**不自动覆盖现有安装、不清理用户数据库或插件环境**。其他平台保留上游实现；本次没有桌面/Apple 装机验证。
- `integrated` 表示代码已适配并列明验证强度；`upstream-covered` 表示固定基线有等价调用链，不代表新包实机验收；`pending` 是保留的后续任务，不是删除；`excluded` 仅排除指定实验或诊断。
- 原有分支、救援引用和源码快照保留。上游后续 `17965aa3788ecb1e93bfedbbe85265e34715c26c` 的企业部署重构不在本次固定基线中。

## 已适配（integrated）

| 功能 / 历史来源 | 本次实现与边界 | 验证 |
|---|---|---|
| DB34 兼容；`5c9be5f7f` / `aedb20273` | 结构检测合并两种 DB33；补 usage 列、reset watermark 和两张工具结果 blob 表；DB34 无 blob 表时也幂等补齐。不降低真实库版本。 | 迁移 15 项通过，覆盖上游/分叉 DB33、旧31、已有34及回滚/记录保留。仅隔离 fixture，不改用户库。 |
| 工具结果 blob；`e00452385` | 原 SHA-256 地址和全文保留；长结果只对模型视图做约4000字符预览，canonical/display 正文不变。实时续发和重载按每条结果自己的地址投影，不用当前批次地址当历史开关。 | codec31、工具markup19、read参数1、context6、blob DAO7；不同hash/无hash、Unicode、model_content、幂等及全文地址不被截断覆盖。 |
| `read_tool_result` 公共工具 | 英/中文普通模型目录及内部工具目录、SDK生成输入、runtime转接齐全；0起字符偏移，默认8192/最大65536。持久part引用受同chat隔离，pending受同chat+participant+owner+24小时TTL约束；读全文复核hash后切片。 | DAO7含跨chat/wrong-owner负向断言；公共目录8通过。不自动启用purge；旧库已丢失全文时不承诺恢复。 |
| 延迟压缩；`1b23e9c3c` 的独立部分 | 模型历史保留最近两代摘要，同时改store查询和投影；截止时间内选择锚点，不改摘要后计数语义。 | store历史29、runtime历史投影27通过。 |
| OpenAI Chat自动cache key；`1b23e9c3c` | 仅官方OPENAI Chat补默认key；保留显式参数、兼容端点和Responses已有key路径。 | Provider相关用例随全量实际执行；全量结果及基线失败见下文。 |
| Claude滚动第四断点；`59bf9258e` 的独立部分 | tools/system各一和最近两个有效message块，遵守四断点上限；保留上游并发tool_use修复。 | Provider全量执行，未做真实API计费/命中率评测。 |
| usage写入非致命化；`59bf9258e` 的独立部分 | 插件`callChatModel`成功正文不被token统计或request记录写入失败吞掉，失败记warning；真实模型失败仍传播。 | runtime库check通过；两种统计故障尚无专门注入回归，明确不称全链实机验证。 |
| package_proxy动态params schema；`6142e07cf` | 聚合已激活包工具嵌套属性；数组补显式不约束items，避免新增不完整schema；Rust schema字段及provider转换保留；不是放宽执行权限。 | Provider schema最终定义定向4项、catalog8及runtime check通过；覆盖array/list显式items与最终转发params保真，未声称远端API验收。 |
| 确定性HTTP错误不重试；`39783969c` | 400/401/402/403/404/405/410/413/422立即返回，408/429/5xx及未知传输错误保留重试；接全部既有provider分支。 | LlmRetryPolicy相关用例随Provider全量执行。 |
| 单工具执行总预算；`ba30c15cc` | direct invocation 180秒；`wait_agent`/`package_wait`宽限30分钟；不替换现行package后台registry/前台等待预算。 | tools/runtime编译和上下文回归通过；没有实际180秒超时压力结论，也不能保证同步阻塞线程可被抢占。 |
| ToolPkg catalog缩锁；`15ed6d5c4` | 资源读取前释放catalog锁，之后按source/generation重新核对。保留上游JS完成与scope取消，不恢复旧realm机制。 | runtime check、工具回归通过；无装机并发压力结论。 |
| metadata与工具正文转义；`9507385f3` | provider metadata独立隐藏part，贯穿存储/sync/SDK/CLI/Dart；历史显示仅剥已知provider白名单，工具结果字面标签及实体往返保真。 | codec31、markup19通过；Flutter定向测试在真实CI执行，未用静态模拟替代。 |
| 导入本机身份；`eaa33f3d5` | portable snapshot/native rescue/web排除本机sync journal id；数据库恢复后只清理确实不存在且非删除墓碑的当前选择。沿用注入的Host，不另造全局storage。 | file-selection5、RawSnapshot9、native-storage policy1、独立rescue9项隔离回归通过；rescue独立lock需临时offline解析，测试后恢复原字节，未改用户数据。 |
| 初始化失败可重试；`f9e75e26f` | 只缓存成功的history初始化；真实读取失败恢复后同进程可再初始化。 | 真实SQLite故障恢复集成测试1项通过。 |
| 日志容量与可见错误；`e702ba204` / `da8bd2b77` | 每层32MiB、15代归档，保留新writer；profile/release错误卡片显示原文、展开堆栈、复制，debug保留默认红屏。 | logger26通过；错误卡片交互未装机验收。 |
| 工作区复制全文/分享；`9139d48eb` | 编辑器当前文本一键复制和系统文件分享，异步返回检查mounted；en/fr/zh文案。 | 源码接口核对；本次无系统分享实机结论。 |
| coding-suite脚本指导；`b6a7179f6` | 默认提示建议明确的三步以上操作写短脚本，大输出落文件；不覆写已经持久化的用户自定义提示。 | 真实TypeScript模块/Host边界fixture 12项通过。 |
| 自用身份与发布；`9fa9ba384`及本次补丁 | 严格四个ANDROID_RELEASE_* secrets，签名JSON和Java-properties无损传递。固定Flutter operit.16源码hash校验后，仅Nova入口让release仍走Dart release；单arm64不split防2080被改成4080。实际APK必须过manifest/AOT/双包证书及16KiB校验。 | Nova脚本7（含Windows cp1252环境的真实main入口红→绿回归）、通用release15、native工具链3、native pages8通过；实际CI已成功生成187.3MB APK，后续verifier因locale解码失败而停止，已修复为字节XML与显式UTF-8读写；**仍须新CI完成校验、Flutter测试和发布**。 |

## 采用上游（upstream-covered）

| 功能 | 固定基线中的证据 / 决策 |
|---|---|
| mode-000 proot挂载占位修复 | PR #644 / `843f1456a` 与最终`508bb4a2c`同文件blob。用storage/sdcard白名单+句柄chmod+owner-only权限，不恢复旧任意祖先链chmod。 |
| rootfs清理恢复 | PR #650 / `a0b3bf735`，与fork最终AndroidRuntimeAssets/BootstrapScreen相同。 |
| PTY启动真实错误回传 | PR #648 / `58de78a8e`，采用新的PTY架构，不恢复已删除AndroidTerminalUserService。 |
| JS完成去二次realm往返 | PR #651 / `e95be0a7a`已合，保留unbounded回调及detached结果路径；完整保留b5b9的Promise-scope取消。未把任务存在本身认作泄漏。 |
| Provider流idle-window | PR #653 / `810afcc5e`；保留其后的Claude并发tool_use解析修复。 |
| 文档挂载重复目录 | PR #649 / `daf22e468`，最终文档backend与fork同blob；不与历史namespace guard混淆。 |
| 本机node限定终端路径 | StandardTerminalTools经CoreNodeIdentityStore::localVfsPath识别本机并拒绝异机；不强行剥异机前缀到本机执行。 |
| 通知不阻塞cooperative | PreparedChatDeliveryService及Flutter owner请求已经async/await；不重放旧同步spawn_blocking接口。 |
| after-reply摘要窗口 | 单参与者取持久化currentWindowSize，群聊稳定窗口已随上游；不重复摘`d66f/90c`。 |
| MCP Streamable HTTP别名/启动状态 | 同一RemoteTransport解析器覆盖配置写入、注册和实际握手；重复别名注册保会话；recordStartSuccess/Failure已拆分。旧测试拒绝http的断言不回放。 |
| rescue电池优化说明 | 固定基线文案逐字覆盖；不连带诊断Host标志。 |
| 独立工具批次并发 | 上游join_all机制保留；不复活旧串行turn锁或重放早期只读并发实现。 |

## 保留待适配（pending）

| 项目 / 来源 | 未带入本次的具体原因 / 后续验收 |
|---|---|
| 工作交接STATE/PROJECT摘要尾块；`1b23e9c3c` | 须适配当前注入式VFS/存储和node归属，限每文件6000字符；不得使用已删除FileUtils或默认全局history。保留现行结构化摘要。 |
| 跨请求工具面冻结；`1b23e9c3c` | 旧chat+language+exposure键缺参与者/权限、失效和删除清理；须先补scope/失效方案，不能仅为缓存命中冻住错误权限。 |
| SQLite poison自愈；`59bf9258e` | `into_inner`不证明连接/事务可继续安全使用，须故障注入并核回滚一致性，不将吞poison当无条件修复。 |
| VFS历史namespace/resource guard；`17dc558bf`/`f8fc1386c`/`d3109cc72`/`46c599f98` | native入口防御仍有差异；旧Android拒绝encoded resource会破坏合法document backend。须逐入口/handle/transfer/archive和五平台路径语义测试，不整串摘回。 |
| 冷启动、Root探测、Host池/PTy容量 | 保留优化目标；旧PTY服务已删，新统一executor不适合直接搬16→32常量或6会话限额。须新架构实测首帧与容量。 |
| chroot属主预检；`682b39f71` | 当前已有真实启动错误回传；属主不等于有效访问权限。须验证可读root属主目录/ACL及降权边界，避免误拦合法环境。 |
| 翻页后摘要到达窗口；`8eba25b43` | 当前reload已携previousMessages/hasNewerDisplayHistory定位；先做真实paged-back回归，不能仅见reload就认丢修复。 |
| 零高度消息行/局部重绘历史workaround | Flutter operit.16与旧引擎不同；保留复现与渲染回归需求，不盲搬旧widget workaround。 |
| rescue todo_list独立插件七文件 | 不依赖核心DB34，但包注册、CRUD持久化和keepAlive跨runtime更新未验收；现装todo插件不作为Git快照验收证据。 |
| APK debuggable后处理后备 | AXML/ZIP重写、重签、对齐与原证书相等尚未完整验收；本次采用固定SDK模式补丁，**不启用**此后处理。 |
| Host轻量跨平台compile-check | 旧workflow注册在fork main，本轮未移入新维护分支并跑全部host；本机runtime库检查不等同五平台编译完成。 |

## 明确排除（excluded）

- 用户取消的 **78/79 专用定位打点**（scheduler/FFI/exit-info等）；不因此移除自救身份、DB兼容或日志容量。
- `exp/batch-size-1` 通知定位实验容量，不默认为正式性能方案。
- 已被上游替换的旧JS/PTY整文件、历史出包号和不必要的重复实现。原分支引用保留，不删除救援证据。

## 本次验证的实际强度

本地使用固定整合工作树和隔离fixture；没有读取/迁移真实用户数据库，没有安装APK。主要有效命令：

```sh
# Rust命令从core workspace执行，CARGO_TARGET_DIR在本机私有目录
cargo test -p operit-model --lib MessagePartCodec
cargo test -p operit-store --lib migration_tests -- --test-threads=1
cargo test -p operit-store --lib blob_tests -- --test-threads=1
cargo test -p operit-store --lib ChatHistoryManager::tests -- --test-threads=1
cargo test -p operit-tools --lib ConversationMarkupManager
cargo test -p operit-tools --lib read_tool_result
cargo test -p operit-tools --lib ToolExecutionManager
cargo check -p operit-runtime --lib
cargo test -p operit-runtime --lib AIMessageManager -- --test-threads=1
cargo test -p operit-providers --lib -- --test-threads=1
# 以下从仓库根执行
node --test tools/tests/builtin_tool_catalog.test.mjs
node --test tools/tests/coding_suite.test.mjs
python3 -B tools/tests/test_nova_release.py
python3 -B tools/tests/test_release_artifacts.py
python3 -B tools/tests/test_android_native_toolchain.py
python3 -B tools/tests/test_android_native_pages.py
```

**Provider全量不是全绿：328通过、2失败、1忽略。** 两项失败为：

1. `DeepseekProvider::dsml_tests::tag_whitespace_does_not_rewrite_parameter_values`：首尾空白被trim。
2. `ProviderHttp::tests::claude_streams_tool_arguments_with_split_surrogate_pairs`：输出空。

这两项在独立固定上游 `b5b9ee9d61439addc249d92524a6c6a071cc9629` 工作树、仅修复异步测试夹具后，以相同断言/输出真实复现。本次不为全绿修改无关产品行为，不隐藏基线失败。

真实CI须执行插件解析与完整Android bridge/Flutter release构建、定向Flutter测试；生成的`nova-provenance.json`记录实际commit、SDK补丁hash、APK SHA-256和签名证书。最终以实际run与资产核验为准，不能用这份源码台账或release target_commitish替代制品证据。发布后也不宣称装机/压力回归完成。
