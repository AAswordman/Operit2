# 只读 Markdown 记忆库

把一份自己选定的笔记目录接入 Operit2 的 MOSS「自定义记忆库」。服务只提供 `moss_recall` 一个查询工具，使用 Python 3.10 及以上版本的标准库。它通过标准输入输出与 MCP 客户端通信，不监听端口、不请求网络、不建立索引，也不创建笔记副本。

## 接入

1. 在存放笔记的设备上准备 Python，将 [server.py](server.py) 放在固定位置。只授权愿意被检索的笔记目录，使用绝对路径。不要选择用户主目录或整个工作区。
2. 复制 [mcp.example.json](mcp.example.json)，把 `command` 改为该设备的 Python 解释器绝对路径，替换 `args` 中的脚本路径和 `--notes` 后的笔记目录。路径含空格时仍作为一个参数。Windows 的 JSON 路径需要双反斜杠，Linux 和 macOS 使用本机绝对路径。
3. 在该设备的 Operit2 MCP 管理页导入配置，启用并启动 `moss-markdown-memory`。确认工具目录中只出现 `moss_recall`。启动由 MCP 客户端负责，不用手工常驻一个控制台。
4. 在 MOSS 扩展页打开「自定义记忆库」（连接器 ID 为 `moss-memory`），将本机服务绑定为 `moss-markdown-memory`。点「保存选择」和「检查设备」，再输入关键词并点「查询」。第一次可以将 `--notes` 指向 [sample-notes](sample-notes/)，查「茶馆」应找到「雨后青」。换到手机查询时按[跨设备示例](../../../../docs/moss-getting-started.md#3-从手机查询电脑上的笔记)操作。
5. 关闭 MOSS 中的绑定可以停用该连接器。若希望停止其他客户端或普通聊天通过 MCP 调用，请在服务所在设备的 MCP 管理页停用服务。变更授权目录后需要重启服务。

**可见范围。** 查询会将相对文件名、原始行号和匹配行的一小段正文返回给调用者。经 MOSS 调用时，这些内容可能进入聊天记录、同步副本和模型请求。服务没有独立的用户认证机制，能够调用这个 MCP 服务的客户端都能搜索同一授权目录。请给不同信任范围分配不同的目录与服务。

## 工具约定

标准输入输出采用 [MCP 2024-11-05 初始化流程](https://modelcontextprotocol.io/specification/2024-11-05/basic/lifecycle) 与 [工具接口](https://modelcontextprotocol.io/specification/2024-11-05/server/tools)。连接成功后发送以下单行请求。

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"moss_recall","arguments":{"query":"植物园"}}}
```

工具结果中 `content[0].text` 是一个 JSON 字符串。假设笔记 `旅行/春天.md` 第 2 行有相关内容，解析后形如

```json
{"matches":[{"file":"旅行/春天.md","line":2,"excerpt":"去植物园拍樱花"}],"truncated":false}
```

- `query` 需包含中文、英文或数字，最多 200 个字符。拒绝附加参数，客户端不能选择目录、路径、通配符或命令。
- 按行匹配，英文忽略大小写，中文按相邻双字召回，完整短语加分。每个文件保留最高分的一行，结果按分数和相对文件名排序。返回最多 3 个文件，片段最多 132 个字符，行号从 1 开始。
- 仅扫描所选目录及最多 6 层子目录中的 UTF-8 Markdown 文件，支持 BOM。跳过以点开头的名称、相对标识超过 160 个字符的条目、符号链接、Windows 重解析点（包括目录联接）、多硬链接文件和非普通文件。在 POSIX 上不遍历跨设备条目。
- 每次查询最多查看 2,048 个目录项、256 个 Markdown 文件、120,000 行和 8 MiB 原文，单个文件上限为 256 KiB。查询不会修改这些文件。遇到超限、无法读取或解码的笔记，或命中的文件超过 3 个时，`truncated` 为 `true`。此时空结果也不能证明整份笔记库都没有相关记录。
- 启动时拒绝磁盘根目录、相对目录、含 `..` 的目录以及包含符号链接或目录联接的路径。请使用本机可信文件系统，避免把网络映射盘、绑定挂载和系统虚拟目录嵌入笔记目录。

## 验证

在 Operit2 仓库根目录运行

```powershell
.\.venv\Scripts\python.exe -B plugins/packages/examples/moss_markdown_memory/test_server.py
```

测试使用临时目录中的示例笔记，真实启动独立进程，经过初始化、工具发现与调用，核对中英文查询、文件定位、查询上限及链接边界。Windows 目录联接用例只在 Windows 上执行。测试不读取用户笔记。

Linux 上可用编译好的 CLI 和本地 Docker 镜像做整链路测试。镜像需含 Bash、D-Bus 和 Python 3.10 以上版本。在示例目录执行以下命令，两个参数分别是本机 CLI 可执行文件的路径和已有镜像名。

```sh
bash test_cli_linux.sh /path/to/operit2 local-test-image
```

脚本在断网临时容器中创建全新身份，用只读挂载的 CLI 和示例服务试查一条合成笔记，核对相对文件位置和原文。容器内还会分别停用 AI 工具和记忆库绑定，检查两种情况下都读不到笔记。测试不挂载用户配置，不修改宿主机的授权。
