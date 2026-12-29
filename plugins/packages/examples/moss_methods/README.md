# 方法簿 · 离线复盘

用户希望每次周报都保留出处，也希望遇到紧急故障时先给结论。方法簿把两种场景分开。每册记录候选做法、可核对的样本和用户主动提交的评价。没有评价时满意度未知。交付、评分和长期选择不会互相代替。

插件默认关闭。导入并启用后，在 MOSS 主对话按需使用 `moss_methods`。工具只接受一个参数 `command`，内容是 JSON 字符串。所有写入使用当前记录的 `version`，首次创建要求编号不存在。示例中的 v1 需换为实际返回版本。

## 先记录，再比较

用 `notebook` 建立周报方法簿。

```json
{"action":"create","id":"weekly","title":"周报","methods":[{"id":"甲","label":"直接汇总"},{"id":"乙","label":"保留出处"}],"criteria":["有出处","数值核对"]}
```

记录一个样本的实际情况。为同一份输入的另一个做法也提交一次记录。不要给缺少的测量随意填入 false。

```json
{"action":"record","id":"weekly","version":"v1","sample":"W1","method":"甲","delivered":true,"observed":{"有出处":false,"数值核对":true},"source":"第一周周报甲第1版"}
```

用 `compare` 比较 1–24 个选定样本和本次指定的标准。标准等权。每个标准为真的一方得一分。只有两边都具有全部测量记录的样本才能计入分母。缺少样本、未测量和测量失败分别可查。交付状态与主观反馈单列。复盘不执行真实工具、不联网、不调用任何模型，也不保存评分。

```json
{"id":"weekly","left":"甲","right":"乙","samples":["W1","W2","W3","W4"],"criteria":["有出处","数值核对"]}
```

## 保留用户决定

- `notebook` 的 `feedback` 使用 `sample,method,helpful,quote` 记录读者主动给出的评价。`record` 修订同一份结果会同时撤销旧评价。`withdraw` 移除指定样本和做法的本册记录。
- `choose` 需要做法编号和明确的长期选择原话，如「以后周报就按乙」。这里保存的是提交给插件的引语，宿主没有为它提供身份签名。它不会改写核心偏好或自动启用技能。
- `resolve` 读取指定场景的 `standing`。可临时传入 `once`，例如「这次用口头版」。下一次读取仍是原有长期选择。
- `list` 可带 `after` 分页。`read` 查当前版本，传 `sample` 还可看该样本。可用 `pause`、`resume`、`erase` 管理某一册。
- 一册支持 2–8 个方法、1–12 个标准和 256 个结果。上下游负责提供真实、可复核、属于同一输入的样本编号和来源说明。本工具不验证第三方回执真伪，也不推断因果。
- `shelf` 默认 `device`，只在当前插件的本机对象库保存。用户明确同意时才选择 `space`。不同场景、设备和空间的选择互不覆盖。插件不需要聊天历史读取权限。工具调用及结果仍可能出现在当前聊天记录中。

## 验证

```powershell
node --test plugins/packages/examples/moss_methods/tests/methods.test.cjs
.\.venv\Scripts\python.exe -B plugins/packages/examples/moss_methods/pack.py
```
