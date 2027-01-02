# TalkBack 交互修复后续与验证记录

原始 [PR #717](https://github.com/AAswordman/Operit2/pull/717) 已由维护者合并。本后续改动在其聊天导航修复基础上，补齐聊天输入、共享设置、媒体预览和附件导入的标准读屏信息与操作。本文记录本后续改动的最终行为、验证边界和仍待定位的问题。

## 最终行为

- 消息定位条通过标准滑块动作逐条跳转，当前值和相邻值只提供消息序号。连续调节按时间戳保持位置，到边界停止，保留左右布局与直接拖动。消息正文、发送者、收藏标记和总数不进入数值。
- 输入菜单的“控制”“插件”提供标签页角色与选中状态，退出页面不参与语义遍历；权限项提供互斥单选状态，流式输出及插件开关提供开关状态。发送方式以简短标题表达动作，浏览或取消不发送，激活一次执行一次。
- 有交互内容的流式 Markdown 段落保留组件身份，避免输出结束时替换链接节点；上下文入口固定名称与动态值分离；有详情的工具记录提供展开、收起动作，无详情时不提供点击动作。
- Agent 与经典聊天输入区的主按钮按真实分支提供语音输入、发送、加入队列、取消和宿主状态名称。共享自绘按钮提供按钮角色、可用状态和一次点击动作，内部图标与进度不再重复提供子节点。
- 共享设置开关提供 `toggled`；整行可点击项与内部小开关合并。互斥分段选项提供 `checked` 和 `inMutuallyExclusiveGroup`，外观页面自绘切换芯片提供相同状态。
- 自绘数值条保留原绘制和触摸逻辑，提供 slider 角色、独立名称、当前及相邻值、增减动作、端点和禁用处理。语义调节同时调用 `onChanged` 和 `onChangeEnd`，确保预览与持久化使用既有逻辑。字体缩放按 5%、界面缩放按档位、语音留白按秒、长文本阈值按既有步长变化。
- 模型选择弹窗的思考强度保留原绘制与触摸选择，标准增减动作逐档调整，与触摸共用选择逻辑。
- 音视频的播放和暂停使用标准提示名称；共用进度 Slider 提供“播放进度”及本地化的“当前位置 / 总时长”。视频进度组件已由 `VideoProgressIndicator` 更换为该 Slider；未知时长时禁用定位。
- 技能导入附件的移除按钮按文件名命名。附件列表改为有 140 高度上限的 `SingleChildScrollView` 与 `Column`，避免 `AlertDialog` 固有尺寸测量触发原布局断言。
- 语音识别及合成的状态、错误提示提供“关闭提示”名称。新增资源覆盖中、英、法、俄四种语言。

标准 `IconButton` 使用 Flutter tooltip 语义字段；自绘按钮使用显式 label。测试按实际语义树输出检查角色、名称、状态和动作，而不把角色或状态拼入名称。

## 验证环境与已有结果

测试环境为 Android ARM64 上的 PRoot Linux，使用本地 Flutter `3.41.10-ohos-0.0.2-beta.operit.17` 和 Linux ARM64 测试运行器；本文记录的原 PR 验证当时项目固定 SDK 为 `operit.18`。本次 rebase 后，`upstream/main` 将应用固定版本更新为 `operit.21`。本地测试环境不能替代固定 SDK 的 CI 或 Android 真机验证。

原 PR 解决此前上游冲突后，七个原 PR 测试文件实际为 114 项通过。加入 Markdown 表格、聊天气泡、图片预览后为 206 项通过、1 项失败。唯一失败是 `markdown_table_layout_test.dart` 的 `long formulas fit their columns and remain scrollable`，报 `Bad state: Too many elements`；在同一上游提交、没有本次改动的独立副本中复现了相同错误。原 PR 说明中旧的“117 项”不应作为这组结果。

本轮 01–08 组增量在 PR 源码上运行七个文件共 30 项通过，覆盖开关节点合并、单选、数值步长与保存、边界及禁用、主按钮各分支、思考强度、媒体定位、指定附件移除和语音配置。测试替身仅用于原生桥或媒体后端，语义动作通过实际 Widget 执行。

另有 Preview 53 TalkBack r4 独立测试包：实际移植后的构建源码运行 14 个文件共 151 项通过。它从 Preview 53/r3 源码移植无障碍增量、重新编译 ARM64 Dart 应用库，复用匹配的官方 Android 宿主、引擎和原生库，并非当前 PR HEAD 的全量原生构建；没有执行安装、启动或真机 TalkBack 复测。r4 测试数不能与 PR 源码测试数相加。

本次 rebase 后，当前源码的媒体、聊天输入和设置语义测试共 15 项通过；测试使用仓库缓存的 Flutter 测试运行器和本机 `.17` SDK，并以 `--no-test-assets` 跳过原生资源构建。直接运行项目的标准 Flutter 测试命令时，native asset hook 在插件同步阶段需要 Corepack 在线获取 pnpm；当前 PRoot 无法连接 npm registry，因此标准测试入口未能完成。测试期间按当前 Core 源码生成的代理文件及 `.fvm/flutter_sdk` 链接均为本地忽略文件。相关 5 个 Dart 文件的格式检查无改动，定向 `dart analyze` 无问题。

## 已知问题与维护者需知

### 会话主界面偶发完全无法取得读屏焦点

用户报告读屏开启时，会话主界面有概率无法聚焦任何控件，清后台重新打开后恢复。目前没有确定受影响版本、最小复现步骤或故障时的 Android 无障碍树和日志，本 PR 未确认解决。

现有组件测试验证正常关闭侧栏、覆盖式工作区和模态窗口后背景重新可读，不能据此排除长时间运行或异常状态。建议后续记录版本、故障前的前后台切换、TalkBack 开关和面板操作，并采集故障前后的树和日志。

### Android 无障碍触摸探索路径的 NPE

曾观察到 `AccessibilityBridge` 调用 `android.opengl.Matrix.invertM` 抛出 `NullPointerException`，堆栈与 Flutter [#184810](https://github.com/flutter/flutter/issues/184810) 高度一致。日志直接证明 NPE，没有证明内存耗尽。

Flutter 修复 [#186826](https://github.com/flutter/flutter/pull/186826) 已合入，提交为 `c7f49fe0fd7d372dc4e06e58267b5a3846119d46`；核实时 `main` 仍保留过滤命中测试子节点的逻辑。[同类报告的后续确认](https://github.com/flutter/flutter/issues/190274#issuecomment-5129916811) 表示当时最新 master 无法复现。是否升级、选择哪个兼容项目平台的 SDK 版本，由维护者决定；本 PR 没有升级 SDK 或回补此修复，也未证明它与整页失焦具有相同根因。

### 表格在无障碍重新开启后的节点重连

此前独立 Flutter SDK 补丁在 `RenderTable.clearSemantics()` 清理行、单元格和节点索引缓存，解决旧节点复用的可复现测试问题。该补丁未包含在本应用 PR 中，本地测试环境及 r4 沿用过该补丁。不能把这项测试通过视为整页失焦已解决。

### 后续条目

工作区标签的状态、终端快捷键、设置折叠分组和时间范围日期语义尚未纳入本轮；图表数据点、终端正文及文件树提示仍需真机核查。

## 真机复核步骤

1. 在 Agent、经典输入样式下，检查空输入、附件输入、生成中、草稿输入及不可用状态的按钮名称与动作。
2. 连续调节设置数值及思考强度，检查边界、播报、保存后重新进入的值。
3. 在“控制”“插件”间切换，检查角色与选中状态；调节消息定位条，检查相邻跳转与首尾。
4. 输出包含链接的回复，生成期间聚焦链接，完成后直接激活；再检查工具详情展开和收起。
5. 检查音视频播放、暂停和位置调节；导入多个附件，按名称移除其中一个并检查剩余内容和焦点。
6. 长时间使用并切换前后台、菜单、工作区，记录任何整页失焦及恢复方式。

本后续改动已 rebase 到当前 `upstream/main`；本次验证边界与结果见上文。


## 2026-12-23 预览分支完整性补齐与新增问题

本轮基于预览分支 `test/talkback-accessibility-preview-20261223` 的 `8cb8fc6`，不是修改或合并原 PR #753。旧 APK 与该远端提交一致；问题在于部分历史名称及插件类型生成源没有汇总完整，不能仅以提交继承或旧测试文件存在来声称全部保留。

### Markdown 表格的聚焦跳动

当前作者实现对单元格的每次 `didGainAccessibilityFocus` 无条件调用 `ensureVisible(alignment: 0.5)`。这不区分线性遍历与触摸探索，即使文本已经可见也会居中，导致手指下的内容横向跳动。新增定向用例在修复前实测：聚焦可见的 D 列后，偏移从 0 变为约 124.2。

现改为：完全可见或部分可见的单元格保持当前位置；只有完全位于视口外的目标才沿最近边缘显露。保留作者的列顺序、表头与单元格角色、屏外列遍历、正文链接等独立动作，不滚动外层会话。原 r11 的应用表格补丁 PR #783 已主动撤回、以维护者修复为准，因此不以恢复旧整格标签为由回退作者实现。本问题也不同于独立 SDK 的 `RenderTable.clearSemantics()` 缓存补丁。

实际检查：`markdown_table_layout_test.dart` 中原有的有序语义/屏外目标用例与新增稳定性用例，2 项通过。新增用例检查已可见及部分可见目标不滚动、屏外目标在边缘显露、重复聚焦不再移动、反向遍历仍可达及外层滚动位置不变。两个表格文件的 `dart analyze` 为 `No issues found`。

### 聊天主操作名称

已恢复 Agent 与经典样式空输入时的 `chatVoiceInput`，四种语言与测试同步，删除了允许空名称的测试预期。现有 `chat_priority_semantics_test.dart` 和 `chat_composer_send_action_menu_test.dart` 共 9 项通过，保留发送、附件发送、队列、取消、宿主分支、禁用状态和实际语义回调。

以上组件测试使用本机缓存的桌面 Flutter 测试入口，不包含 Android 真机 TalkBack 验收。标准 Flutter 命令曾被原生资源 hook 的本机 Cargo 链接环境阻塞；不能把该环境失败记为测试通过。


### 媒体、附件和提示名称

恢复 `mediaPlay`、`mediaPlaybackProgress`、`mediaPlaybackPosition`、`removeAttachment`、`dismissNotice` 及四语占位符声明，保留此前新增的 `chatVoiceInput`。音视频进度使用“播放进度”和本地化时间值；移除附件操作包含目标文件名；STT/TTS 提示关闭与窗口关闭区别命名。原有回调、未知时长禁用和布局不变。

本地化生成成功。仅运行两个现有测试文件中的三个相关用例：媒体名称与操作、未知时长禁定位、按文件名移除指定附件，3 项通过。本组 6 个 Dart 文件的定向分析为 `No issues found`。


### 角色卡与 Compose 生成契约

此前仅手改 v201 声明而未同步 Rust 契约，插件同步会先由 Rust 重生成声明，导致语义字段再次丢失或编译失败。本轮在 Rust 源补齐 `ComposeSemanticsProps`、公共 `semantics` 与 Tab `semanticsLabel`，再由现有生成器生成 v201；没有修改通用生成器、协议或 v100/v200。

恢复角色行的结构化选中态、关闭按钮的显式名称与后代合并/去重、实体页 Tab 的稳定名称，沿用现有 Flutter 生产渲染器。生成一致性检查和严格 TypeScript 类型契约检查通过；5 个受影响 Node 用例及 3 个 Flutter 语义用例通过，覆盖最终可点击节点的状态/名称、关闭取消和忙碌行为、Tab 选中/禁用/一次点击回调。未运行原生全量构建或设备安装。


### 主页面窗口名称

主导航由缓存页面 Stack 切换，不经过常规 `PageRoute`；包管理/市场等已有本地化标题，但原来仅绘制在顶栏。现给共用页面槽增加独立的 `scopesRoute`、`namesRoute` 和当前标题，排除退场页面语义，不重新挂载缓存页面，也不手动发 announce、原生事件或移动焦点。

已核对本机 Flutter `AccessibilityBridge.java`：路由节点身份或数量变化触发窗口名更新；Android 9+ 设置 `accessibilityPaneTitle`，旧版使用 `TYPE_WINDOW_STATE_CHANGED`。只在一个全局稳定节点上改变 label 不足以覆盖切页。

增强后的缓存导航现有用例与现有包管理导航用例均通过，覆盖切页名称/节点身份、普通更新身份稳定、退场语义排除及返回状态保留；两个改动 Dart 文件定向分析无问题。这里证明共用主导航的路由语义，不声称每个插件自绘子视图都有独立窗口，也未采集 Android 真机事件或实听 TalkBack。

本轮按行为分组的最小检查最终共 19 项 Flutter 用例、5 项 Node 用例通过，另有本地化生成、Rust→v201 一致性检查、严格 TypeScript 类型契约检查和改动范围分析；不是全仓库测试或真机验收。新预览产物必须使用本轮提交重新构建，旧 `8cb8fc6` APK 不包含这些修改。


## 2026-12-30 正式 RC4 冲突解决（PR #753）

本轮将正式 `v2.0.0-rc.4`（`679528111ae6fbcdf1d16e3144b8a7edae88c4fb`）合入原 `fix/talkback-followup` 分支，合并前 PR HEAD 为 `56d1b89aa8240cc5c143946ac01ba3648a3fb0df`。解决六个文件的八处文本冲突；不是重新提交旧 PR，也没有丢弃 RC4 的整文件实现。本节结果仅适用于本轮合并，不把上文的历史 Flutter 结果当作当前源码已复测。

### 合并取舍

- 音频保留 RC4 的播放切换和异步 seek 错误处理，将 `_seek` 接口改为 `Duration` 以复用音视频进度 Slider，保留播放/暂停名称、时间播报和未知时长禁定位。
- 手机侧栏在 RC4 的稳定 drawer 子树外保留路由名称与作用域，保留新版淡入、滑动动画和系统安全区域结构。
- 角色卡保留 Satin 紧凑布局、四分段、pager、头像和用户档案代码；补回展开字段的 tooltip、选择行的结构化选中态和关闭按钮去重。共享 Satin 分段的实际可点击节点提供 `selected` 和后代合并，名称由唯一的正文 Text 提供，不再额外叠加相同 label。测试适配四个真实分段，并断言滑动、点击后的 selected/pager 对应关系。
- 未新增 Compose SDK API，也未扩展实现此前只读审查中列出的其他新页面问题。

### 本轮实际检查

在 Android ARM64 PRoot Linux、Node `v24.18.1` 下：

1. 在 `plugins/packages/buildin/character_cards` 运行 `node --test --test-concurrency=1 tests/entity-native.test.mjs tests/selector-ui.test.mjs`：**43 项中 40 项通过、3 项失败**。通过项包含本轮分段名称来源、选中状态、四页联动、展开编辑、选择行及关闭/取消行为。三个失败项分别为 `native avatar frame is previewed, saved and cleared independently`、`native user portrait and nickname stay separate from the character`、`native avatar gallery previews each frame and restores the default portrait after removal`；三者的保存路径均先报 `ENOENT .../resources/avatar.wasm`。该文件是需 Cargo 构建的生成资源，当前工作树没有此资源且环境没有 Cargo，因此未验证这三项运行行为，未用替身或跳过断言掩盖失败。
2. 同目录运行 `node --input-type=module -e 'import { checkProject } from "./scripts/check.mjs"; process.exitCode = checkProject("tsconfig.json") === 0 ? 0 : 1;'`：**严格主运行时 TypeScript 检查通过**，包含现有类型契约测试；未运行整个仓库的测试。
3. 七个冲突解决相关文件的 `git diff --cached --check` 通过，Git 无未合并路径。第七个文件为补回真实点击节点语义的 `src/ui-satin.ts`。
4. 按贡献指南尝试 `python3 plugins/tools/sync_plugin_packages.py --source runtime --no-hot-reload`：在 SDK 类型生成阶段因 `Required executable is not available on PATH: cargo` 中止，**插件完整同步/生产加载器验证未完成**。

角色卡依赖从本地 pnpm 缓存恢复；Node 生产 bootstrap fixture 还需要 workflow 包的同版本 `esbuild@0.25.10`，本地仅在忽略的 `node_modules` 中链接既有缓存，未修改依赖清单或锁文件。

当前环境没有 `fvm`、`flutter` 或 `dart` 可执行文件，也没有找到可用的缓存 Flutter SDK，因此 `test/workspace_media_semantics_test.dart` 与 `test/phone_layout_test.dart` 本轮未运行，Flutter 分析、原生构建及 TalkBack 真机验收亦未完成。需要维护者在具备项目固定 SDK 和 Cargo 的环境继续执行这些检查；不能将本轮文本冲突已解决视为全量编译或无障碍真机验收通过。


## 2026-12-30 RC4 新增交互语义补齐（PR #753）

本轮在 RC4 合并提交 `5ed78c670bbedeebf1bad61c3dfec1a2a33b7923` 之后补齐此前静态审查确认的五项调用端缺口；继续使用原 `fix/talkback-followup` 分支，不新增 SDK API、用户配置或依赖。

### 本轮改动

- **模型请求参数**：七个数值编辑框局部绑定各自的参数名称，保留范围 hint、原生编辑语义、输入校验及完成/失焦提交逻辑，不改通用数值组件的其他调用。
- **请求压缩**：仅给“不压缩 / gzip”提供互斥组选中态和一次语义点击动作，排除内部重复节点；保留原文字、视觉和保存回调，不改其他计费选项。
- **离线救援插件管理**：将插件 ID、作用域、默认状态与唯一原生开关/停用操作合为一个语义节点，保留 toggled、忙碌禁用及原业务回调，避免操作与目标分离。
- **最近会话**：共用标题提供 button 和真实 expanded 状态，保留原点击、折叠偏好和搜索期间强制展开的行为，不把搜索时的偏好切换误报为列表已经折叠。
- **语音助手气泡**：保留 Box、唯一 Tooltip、56×56 Canvas 和原展开手势，名称包含当前阶段和“展开为半屏”，错误阶段包含错误详情；复用既有阶段文案，补齐中、英、法、俄的等待提问、朗读、结束、错误及展开动作文案。名称不含麦克风 level，不新增主动 announce，也不改半屏/全屏布局。

### 图片预览误报更正

此前审查曾将 `ToolDisplayComponents.dart` 的图片正则误判为“只有一个捕获组却访问第二组”。重新读取原始文件并转义尖括号后，确认正则中的图片 link 标记原先被工具展示隐藏；源码实际上同时捕获文件路径与图片 ID。仅含文本头的结果不会匹配完整正则，原越界结论不成立。本轮没有修改正确的图片预览实现；这不是声称上游刚修复了它，也不是图片预览运行测试通过的结论。

### 本轮实际检查与限制

在仓库根目录实际运行：

```sh
node plugins/packages/buildin/character_cards/node_modules/typescript/bin/tsc -p plugins/packages/external/voice_assistant/tsconfig.json
node --test --test-timeout=20000 plugins/packages/external/voice_assistant/tests/assistant.test.mjs
```

两条命令均退出 0；语音助手现有测试文件 **5 项通过**。新增用例检查编译后的 screen 节点属性：各阶段及四语言的气泡名称、错误信息、唯一展开动作、外观结构保持，以及麦克风电平变化不改变名称。该 Node 检查不等同于 Flutter 语义树或 TalkBack 实听验收。TypeScript 生成的 `dist` 为本地忽略文件，未提交。改动的 `git diff --check` 通过。

按贡献指南再次运行 `python3 plugins/tools/sync_plugin_packages.py --source runtime --no-hot-reload`，仍在 SDK 类型生成阶段因缺少 `cargo` 退出 1；**完整插件同步及生产加载器验证未完成**。

当前无可用的 `fvm`、`flutter`、`dart`，因此本轮没有执行 Dart 分析、格式化或 Flutter 组件测试。已在以下现有用例补入针对性语义/动作断言，留待具备项目固定 SDK 和生成资源的环境运行，不将它们记为通过：

```sh
# 在 apps/flutter/app 中执行；这些命令本轮未运行。
fvm flutter test --no-pub \
  test/model_settings_capability_refresh_test.dart \
  test/provider_limit_fields_validation_test.dart \
  test/data_rescue_app_test.dart \
  test/drawer_history_preview_test.dart \
  --name 'request parameters save numeric overrides and clear independently|provider limit fields reject non-integer text and save integers|manages plugins|desktop recents combine|desktop search reveals folds'
```

这些断言覆盖七字段名称与编辑保留、压缩语义动作与选择结果、救援操作目标及一次请求/禁用状态、最近会话点击和搜索时的真实展开态。未运行本轮原生构建、安装或 TalkBack 真机验收，也没有生成新 APK；不与上节或其他历史版本的测试数累加。


## 2026-12-30 Token 报告触摸探索的大焦点分组

本轮基于 `c113071aaa1f1e95abedda139b52d194767752e2`，处理用户实测的“触摸报表主体时大量模块数据连在一个焦点朗读，滑动却仍可到达内部按钮/选中项”。这不同于控件完全无名，也不据此认定普通触摸手势被父布局截获。

### 源码依据与最小改动

`UsageStatisticsDetailScreen` 的整个 analytics/quotas 主体位于同一个 `ListView` 列表项中。已核对项目固定 SDK `3.41.10-ohos-0.0.2-beta.operit.25.10` 的 `SliverChildListDelegate`、`RenderIndexedSemantics` 及语义配置：默认列表索引会引入语义注释，缺少显式子节点分界的静态文字可向同一祖先贡献标签，而已有独立语义的交互控件仍可保留。这与用户的触摸/滑动差异相符；尚未采集故障现场的 Android 树，不能将静态依据表述为设备命中根因已经实测证实。

应用源码只在 `UsageStatisticsDetailScreen.dart` 增加两处语义包装：

- 主体 `AnimatedSwitcher` 外增加无 label、无 action 的 `Semantics(container: true, explicitChildNodes: true)`，让这个大列表项仅保留结构职责，不再作为跨模块文本的汇总朗读目标。没有对复杂图表或整页使用 `MergeSemantics`，也没有排除内部内容。
- 纯展示的 `_MetricCard` 各自增加 `Semantics(container: true)`，把本卡标题、数值、badge、说明保持在一起，避免把数字打散或串入其他 KPI。名称来自既有 Text，不再手写重复标签。

没有修改共享 Bento 控件、ListView/Column 排列、尺寸/间距、文字/颜色、图表绘制、动画、滚动/缩放、普通指针手势或业务回调。未新增可见控件、用户配置或 SDK API，也未扩展到图表逐数据点访问；图表细粒度语义是另一个问题，不将其记为本轮已解决。

### 实际检查及未验证部分

- 对应用源码执行针对性还原断言：仅移除新增的两个 `Semantics` 包装及其注释/缩进后，整个生产文件与本轮起点 **逐字节一致**。断言通过，证明本轮没有夹带布局、样式、绘图、手势或业务代码改动；这不是渲染截图对比或真机验证。
- `git diff --check` 通过。
- 在现有 `usage_statistics_detail_screen_test.dart` 中增加一个聚焦回归用例 `keeps report text out of the large list item semantics`：检查组装后语义树没有跨 KPI/图表标题的大标签、外层结构节点无 label/tap、四张 KPI 各保留自身文字和独立尺寸，以及顶部页签和内部热力图选中项的动作/选中态仍可用；另检查启用语义前后现有 KPI/热力图几何尺寸保持不变。
- **当前没有 fvm/flutter/dart，本轮 Flutter 测试、Dart 分析/格式化未执行。新增断言不能记为已经通过，源码还原检查也不能替代实际语义树命中或视觉验收。**具备项目固定 SDK 和依赖后，最小命令为：

```sh
# 在 apps/flutter/app 执行；本轮未运行。
fvm flutter test --no-pub test/usage_statistics_detail_screen_test.dart \
  --name 'keeps report text out of the large list item semantics'
```

尚需在同一版本、同一数据下确认 TalkBack 触摸每张卡片/模块时不再整串播报，滑动仍可遍历既有控件；普通滚动、图表操作及视觉对照也尚未进行设备验收。没有构建、安装或生成新 APK，不声称设备问题已验证消失。

## 2026-12-30 同步 RC4 后的 main：最近会话折叠状态（PR #753）

将 `a45907f59d675e3d245646e6d646304f96041347` 合到包含 Token 报告修复 `457654b6` 的分支。唯一冲突位于 `DrawerContentList.dart` 的“最近会话”标题。沿用上游 `_toggleSection('recent')` 和手机、桌面各自的持久化偏好，语义 `expanded` 与箭头共用 `open`：搜索时按实际展开状态播报，其余时间读取 `_isCollapsed('recent')`，不增加点击处理器。

- 源码还原断言通过：移除该标题的 `Semantics(button: true, expanded: open)` 包装并还原缩进后，整个文件与上游逐字节一致。此检查不代表渲染或读屏实测通过。
- 在上游已有的手机和桌面重开侧栏用例中增加断言：折叠后重开，“最近会话”的语义仍为收起。既有搜索和语义点击用例保留。
- 上游已将 Flutter 固定版本更新为 `3.41.10-ohos-0.0.2-beta.operit.25.11`。本机没有 FVM、Flutter 或 Dart，未运行 `fvm flutter test --no-pub test/drawer_history_preview_test.dart test/usage_statistics_detail_screen_test.dart`，也未构建 APK 或进行真机 TalkBack 验收。

## 2026-12-31 同步 main 至 RC5 build 84：语音助理（PR #753）

基于 `c9e4288b` 合入上游 `7f7a3e97`。`strings.ts` 保留上游中、英、法、俄四语的思考、工具调用计数、结果和错误文案，另列出光球阶段及展开提示。`assistant.test.mjs` 保留上游流式回答、分句朗读、静音和关闭测试；光球测试从新版本的 `Assistant.snapshot()` 取初始状态。保留上游的半屏、全屏、工具详情与自动滚动实现，不新增手势或可见控件。

- `node plugins/packages/buildin/character_cards/node_modules/typescript/bin/tsc -p plugins/packages/external/voice_assistant/tsconfig.json` 通过。
- `node --test --test-timeout=20000 plugins/packages/external/voice_assistant/tests/assistant.test.mjs`：7 项通过，0 项失败。包含四语光球阶段名称、麦克风电平不改变名称及单一展开手势的节点属性断言。
- 本轮未做插件完整同步、Flutter 测试、APK 构建或 TalkBack 真机验收；Node 测试不代表设备端播报或渲染验证。


## 2027-01-01 同步 main 至 RC6 build 85：保留用量报告语义分组（PR #753）

本轮基于原 PR HEAD `8de85dbde569f61260b1265bdb0596f72252ed20`，合入上游 `7403290a5a08f525ed480082279dc3de59e06725`。唯一文本冲突为 `UsageStatisticsDetailScreen.dart`：上游将配额中心改为 `FutureBuilder<_QuotaData>` 按需加载，原 PR 在同一位置增加了报表语义边界。

合并后完整保留上游报表的数据查询、配额异步加载、加载提示、图表、动画、布局和手势；报表主体仍由无 label/action 的 `Semantics(container: true, explicitChildNodes: true)` 分组，KPI 仍各自有独立语义边界。没有用旧配额调用覆盖上游实现，也没有把热力图逐数据点可访问性记为已解决。

本次检查直接针对该冲突应保留的行为：

- 先核对原 PR 的生产文件：移除既有两处语义包装后，与本次 merge-base 完全一致，确认没有应保留而遗漏的其他 PR 实现。
- 对当前解决后的生产文件执行相同还原断言：仅移除两处语义包装及其注释/缩进后，与 `7403290a5` 的完整文件逐字节一致；断言通过。同步检查新的 `FutureBuilder` / `_quota ??= _loadQuota()` 以及既有 `keeps report text out of the large list item semantics` 回归用例仍保留。
- 上述结果证明生产源码在语义包装以外的上游实现不变，不等于 Dart 编译、渲染截图对比或真实读屏命中验证。
- 本机 `command -v fvm/flutter/dart/cargo` 均未找到可执行文件，因此本轮未执行 Flutter 回归用例、Dart 分析/格式化、插件完整同步、原生构建或 TalkBack/天坦真机验收。既有 Flutter 回归用例由 Git 自动合并保留，未把用例存在记为通过。

在具备仓库固定 SDK 和生成资源的环境，相关最小运行检查为：

```sh
cd apps/flutter/app
fvm flutter test --no-pub test/usage_statistics_detail_screen_test.dart
```

格式检查范围：整个合并的 `git diff --cached --check` 报告 `ChatVoiceInputSession.dart` 八处行末空白；已比对 index 与 `7403290a5` 的 blob SHA 完全相同，属于本轮原样合入的上游内容，未为消除此既有问题顺便修改语音输入实现。本轮手工处理的报表文件及新增验证记录另作定向差异格式检查。

## 2027-01-01 引用反馈 #891：补齐工具显示模式的语义参数

核对 PR 引用的反馈时，确认 `_ToolDisplayControl` 调用 `SatinScrubCapsule` 漏传 `semanticStep` 和 `semanticValueFormatter`，与构造函数的两个 required 参数不匹配。本次仅在该调用处补入步长 `1`，并按既有四档枚举映射到同一套本地化模式名称；没有修改布局、拖动/点击、草稿或保存逻辑。

- 在现有 `voice_input_settings_section_test.dart` 的四档预览用例中补充步长为 `1`、四档语义格式化结果与可见名称一致的断言。底层调节动作、保存回调、禁用及边界断言仍见 `settings_satin_semantics_test.dart`。
- 针对性源码断言通过：移除本次新增的两个命名参数后，完整生产文件与本次起点 `eb82fcf90` 逐字节一致；四档映射均使用原有本地化 key。定向 `git diff --check` 通过。这些是静态检查，不是 Dart 编译或 Flutter 测试通过。
- 本机仍缺项目所需 FVM / Flutter / Dart；未运行新增断言、analyze、格式化、构建或天坦/TalkBack 真机验收。可用工具链环境的最小命令如下，本轮未运行：

```sh
cd apps/flutter/app
fvm flutter test --no-pub test/voice_input_settings_section_test.dart \
  test/settings_satin_semantics_test.dart
```

模式顺序仍为“详细 → 运行时展开 → 标准 → 最简”，语义调节在两端钳制、不循环；因此不能将 #891 的“最简继续上滑回到详细”写为已实现。#890 的真实 section/action tile 组合焦点问题另行保留，不由本次补参宣称解决。

## 2027-01-01 再次同步 main：无会话发送守卫与语音名称（PR #753）

基于原 PR HEAD `4e722ec0597a3b9f3c1a061259fc921e639b8c99`，合入上游 `e3798673d34882132ae941c39bafff4169dc62ee`（自 `7403290a5` 起新增 5 个提交），继续更新原分支和 PR，不重开、不强推。

本轮仅有两处文本冲突，分别位于 `AgentChatInputSection.dart` 和 `ClassicChatInputSection.dart` 的主操作按钮。上游新增无当前会话时的发送禁用状态，原 PR 在相邻位置补充空输入时的语音输入名称。解决后同时保留：

- 上游 `currentChatId` 发送条件、禁用图标及“请先创建新会话”提示；`sendDisabled` 时 `onPressed` 仍为 `null`。
- 有会话且无草稿时的本地化“语音输入”名称，以及原发送、排队、取消、缺少 host 等分支和业务回调。
- 原 PR 的模型、设置、附件弹层名称；不修改上游按钮布局、尺寸、颜色、动画或手势。

在现有 `chat_priority_semantics_test.dart` 的 Agent／Classic 主按钮用例中追加无会话场景：有草稿但 `currentChatId == null` 时，按钮具名、禁用且没有语义点击动作；原语音、发送、排队和取消断言保留。

本轮实际检查：

- 针对两份冲突源码执行同一条最小还原断言，未解决冲突时按预期失败；解决后通过。逐一保留各文件原有的 6 处 PR 语义增量，仅移除这些增量后，两份完整文件均与本次上游逐字节一致，证明没有顺带改变上游业务或视觉代码。此为源码不变性检查，不是 Dart 编译或 Flutter 测试。
- Git 无未合并路径，完整合并的 `git diff --cached --check` 通过；除两份冲突源码、对应既有回归测试及本记录外，没有改动 Git 自动合并的结果。实际提交和远端 PR 状态见本轮交付回执。
- 当前环境无 FVM／Flutter／Dart，因此未运行以下回归命令，也未执行 analyze、Dart 格式化、原生构建或 TalkBack／天坦真机验收，不把新增测试断言记作运行通过。

```sh
cd apps/flutter/app
fvm flutter test --no-pub test/chat_priority_semantics_test.dart \
  --plain-name 'main action name follows its real branch'
```


## 2027-01-02 同步 main：接受工作流原生界面迁移（PR #753）

本轮基于原 PR HEAD `cce819aee46c2aa00efa76223dd663f3575a670e`，同步上游 `6e9fa97a39c8e6322ab9fdb8d9e4f319b1dfe7fb`，上游相对前次基线新增22个提交。继续更新原 `fix/talkback-followup` 分支，不重开 PR、不强推、不升级版本或构建号。

仅有两处修改／删除冲突：`plugins/packages/buildin/workflow/web/app/WorkflowApp.tsx` 与 `web/components/WorkflowCanvas.tsx`。上游已将工作流完整替换为宿主 Compose DSL 原生界面，并删除 React 页面、浏览器入口及其构建依赖；本次接受这两份旧文件的删除，不把失去入口和依赖的旧网页重新带回，也不为保留旧网页专用修复而回退上游架构。旧网页的焦点陷阱和 ReactFlow 图标标签修复随对应实现退役，本轮没有将其冒称为新原生画布的无障碍验收。

其余自动合并结果保留：上下文用量弹层的名称、Compose Rust契约与v201生成声明中的既有语义字段，以及此前其他读屏改动。工作流整目录与本次上游逐项Git对象一致，原生路由、节点表单、画布、草稿保存和运行实现没有额外修改。

本轮实际检查：

- 最小源码断言在解决前因旧网页残留而预期失败；解决后通过。逐项核对工作流整目录与上游一致，仅移除上述两个冲突文件；三份同时被双方修改的共享源码仅剥离既有PR语义增量后，均与本次上游逐字节一致。
- `node plugins/packages/buildin/character_cards/node_modules/typescript/bin/tsc -p plugins/packages/buildin/workflow/tsconfig.json` 退出0，使用既有本地TypeScript依赖，未安装或升级依赖。
- `node --test --test-timeout=15000 tools/tests/workflow_ui.test.mjs`：13项通过，失败0、跳过0，覆盖原生路由不携带浏览器文档、表单／节点／连线编辑、单次草稿保存、执行与日志，以及原生画布几何。测试中的“缺少触发节点”错误输出来自既有失败路径用例，不是测试失败。
- 完整合并的 `git diff --cached --check` 通过。没有运行Flutter／Dart／Cargo检查、插件完整同步、APK构建或TalkBack／天坦真机验收；Node测试不等于设备端读屏验证。

构建号口径：`tools/release/build_release.py` 仅在包含App的发布构建步骤成功返回后，将 `pubspec.yaml` 的构建号加一，作为下一次构建的值；现有Android CI读取该文件并传入 `--build-number`，不会每次推送自动加一。本次只处理PR冲突，保持上游版本与构建号。
