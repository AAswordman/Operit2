# 积温 · MOSS 重逢

这是独立的 Operit2 设备插件。启用后，可在 MOSS 主对话中说「用积温看看前后两次发言隔了多久，给我一个自然的开场建议」。模型可通过 `use_package` 加载 `moss_jiwen`，再调用无参数的 `moss_jiwen:reunion`。

## 使用与停用

1. 在设备的插件管理页导入 `dist/moss_jiwen.toolpkg`，开启「积温 · MOSS 重逢」。工具调用仍遵循现有权限及审批流程。
2. 返回值中的 `gapMs` 是实际间隔，`connection` 是当前模拟值，`tone` 和 `guidance` 只给当前这次回复提供语气建议。它们不能说明用户的心情。用户有具体任务时应直接处理任务。
3. 在插件管理页关闭该插件即可停止后续调用。插件没有后台任务、主动消息、计时器、网络请求或独立状态库。

## 数据边界

0.2.0 使用带有 `Tools.Chat.mossUserTimes()` 的 Operit2 Core，并声明 `moss_inputs: ["user_times"]`。工具以宿主提供的 `getChatId()` 校验 `moss-main`，不接受外部传入的会话、时间或正文。Core 单独核对当前对话、插件身份、启用状态和本机「时间感」开关。该入口只返回最多两个倒序毫秒时间戳。调用及工具结果仍可留在 MOSS 主对话历史里。

采样取本机已同步、未隐藏、原始版本、带已接受提交标记的用户发言。关闭再开启本机「时间感」后，只计重新开启后的发言。时间以各设备上已同步的记录为准。样本不足时返回 `insufficient_history`，权限不足或顺序异常时报告错误。插件自身的停用控制与「时间感」的采样起点各自独立。

每次从中性状态重算，按原引擎单次最多 60 分钟的限制分步推进。当前配置每 24 小时的连接需求增量为 1。达到上限后保留真实间隔，计算最多 24 步。重复调用没有累计效果。原引擎的开口信号只映射为回应风格，不用于主动联系。

## 来源

使用 Clara Shafiq 的 [积温](https://github.com/ClaraShafiq/jiwen)，[图谱项目页](https://www.ailover-atlas.com/projects/jiwen/)。上游包 `@clarashafiq/jiwen` 版本 0.4.0，MIT License，Copyright (c) 2026 Clara Shafiq。

- [原引擎](vendor/jiwen.js) 保留原文件，Git blob 为 `56fa6dc8cd5d922d6146027f8349fb7badf9f73f`。
- [原始授权](vendor/LICENSE) 随插件一同打包，Git blob 为 `8cd1608bb196a97d3985f34e8d18f5fce3440522`。
- 本插件实现了调用方检查、时钟采样、按需推进及中文建议映射，无 npm 运行时依赖。

## 验证和打包

从 Operit2 仓库根目录执行以下命令。测试使用受控的宿主桩和原版积温引擎，不读取真实聊天记录。打包只依赖 Python 标准库。

```powershell
node --test plugins/packages/external/moss_jiwen/tests/reunion.test.cjs
.\.venv\Scripts\python.exe plugins/packages/external/moss_jiwen/pack.py
```
