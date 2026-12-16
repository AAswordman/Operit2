# 生图工作台

官方额外插件 `com.operit.image_workbench` 将原先六个独立绘图包收为内部适配器。
在“更多插件”中添加并启用后，侧边栏和工具箱均可打开原生 Compose 工作台，
界面与 AI 调用同一个公共工具。插件随应用附带，默认不启用。

## 从聊天到编辑

在工作台保存默认服务和模型后，可以直接让聊天 AI 画图。工具将请求入队后立即返回
`id`、`status` 和 `xml`，AI 可以直接把返回的 XML 原样输出给用户，也可以调用
`wait_generation` 等到结果后再回复。生成由现有原生 Host 定时调度执行，不依赖页面
是否打开或 AI 是否继续响应。XML 只订阅任务状态，不会发起生成或占用新的模型回合。

```xml
<image-workbench id="返回的任务ID"></image-workbench>
```

横图、竖图请按服务能力传 `size` 或 `aspect_ratio`。生成时的星空画布与成图共用任务比例，
宽度上限 240dp、高度上限 140dp，窄屏等比缩小。编辑时未指定尺寸则按原图比例预留。
若服务返回的比例不同，仅在缩略图中居中裁切，点击后可查看完整原图并圈选编辑。
画布中央的百分比按任务创建时间估算，最多显示 96%，不代表服务端真实进度。悬停或长按数字可查看估算提示。

点击聊天图片或作品库图片，打开原生 Compose DSL 全屏编辑弹窗。可以圈选多处区域、
撤销或清空圈选，再填写修改要求；没有圈选时编辑整张图片。聊天中的“发给 AI 修改”
将修改要求及原图、透明 PNG 蒙版附件发回原会话，由 AI 调用 `edit_image`。
工作台中的编辑直接调用同一工具。修改结果另存新版本，保留原图。

聊天通过现有的 XML 插件钩子显示 `image-workbench` 标签，工具调用仍使用原生工具行。
插件只接受严格格式的任务 ID。重新打开聊天、作品库或刷新界面不会重新提交生成请求。
任务失败会显示服务错误；进程重启时已认领但未完成的任务明确标记中断，不会自动重试
可能已经计费的请求。未执行的队列仍由原提交节点处理，其他同步节点只观察结果。

## 统一工具

- `image_workbench:list_methods`：列出生图方式、默认模型、支持的选项与密钥配置状态，不返回密钥。
- `image_workbench:generate_image`：通过 `provider` 选择 `openai`、`qwen`、`zhipu`、`xai`、`minimax`、`nanobanana`，省略时使用保存的默认服务。
- `image_workbench:edit_image`：OpenAI 兼容图片编辑，使用 `image` 原图 VFS 路径、可选 `mask` 透明 PNG 路径和 `prompt` 修改要求，可指定 `model`、`size`、`file_name`。
- `image_workbench:get_generation`：按任务 ID 立即读取当前状态，完成后包含结果。
- `image_workbench:wait_generation`：按任务 ID 异步等待，`timeout_ms` 为 0–120000，默认 30000；超时返回当前状态，不取消、不重提。
- `image_workbench:generate_video`：保留原 xAI 视频生成与编辑能力，当前 `provider` 固定为 `xai`。

所有图片请求共用 `prompt`、`model`、`file_name`。数量使用 `count`，参考图片使用
`reference_images`（公网 URL 或 VFS 路径数组），提示词优化使用 `optimize_prompt`。
尺寸统一为 `宽x高`，MiniMax 内部转换为宽高参数；Nano Banana 的 `resolution` 为
`1K`、`2K` 或 `4K`。不支持的参数会报错，避免用户以为某个选项已经生效。
`list_methods` 返回各方式实际支持的字段。

提交和查询统一返回 `{success, message, data: {id, status, operation, ratio, created_at, xml, result?}}`。
状态为 `queued`、`running`、`completed` 或 `failed`；失败时包含 `error`。
完成的 `result` 为 `{id, provider, kind, prompt, model, assets, markdown, created_at, source?}`。
长等待仍遵循宿主现有的 `package_proxy` / `package_wait` 协议：若宿主先返回
`execution_id`，使用 `package_wait` 继续观察这一次等待，或按生图任务 ID 输出 XML。
生图任务 ID 和宿主执行 ID 是不同标识，不能互换。

每个 asset 有 `uri` 和 `markdown`，文件通过现有 Host 文件工具写入插件 VFS 目录。
媒体、每次生成的独立索引和蒙版保存在 `ToolPkg.getSpaceDataDir()` 对应的空间目录下，
由现有空间同步机制管理；作品库分页读取持久化记录，包含从聊天生成的作品。
`source` 记录编辑所用原图的路径。任务状态使用空间对象存储同步，执行队列和原子认领
位于 `ToolPkg.getLocalDataDir()`，同步到其他设备不会重复执行付费请求。

OpenAI 兼容响应支持 `b64_json`、`url` 或同时返回两个字段。同时存在时使用 `b64_json`
写入 VFS；仅返回 `url` 时下载该图片；两者均缺失或为空时会报错。

## 配置

首次打开工作台时直接选择服务并填写 API Key；自定义接口和模型在折叠项中配置。
保存时设置默认服务和图片模型，聊天工具调用无需重复填写这些参数。
配置保存在统一的 `image_workbench`
环境变量命名空间，原独立包命名空间中的配置需要在这里重新保存。各方式分别配置，
使用一种方式无需填写其他方式的密钥。支持自定义地址的方式可配置对应接口地址。

图片编辑当前使用 OpenAI 兼容 `/v1/images/edits` 的 multipart 接口，需要配置 OpenAI
API Key；其他服务生成的图片也能用此接口编辑。原图及蒙版通过 Host HTTP 直接上传到
配置的编辑服务，不经过 Beeimg。OpenAI 地址可填写 API 根地址、`/v1`，或完整的
`/v1/images/generations`、`/v1/images/edits` 地址，生成与编辑共用同一服务配置。

MiniMax 和 Nano Banana 的本地参考图会上传到 Beeimg，因此需要配置 `BEEIMG_API_KEY`；
工作台会在参考图输入旁显示此行为。使用公网图片 URL 不需要上传本地文件。
xAI 图生视频通过服务原有 data URL 输入能力处理本地图片。

## 检查与打包

```sh
corepack pnpm install --frozen-lockfile
corepack pnpm run check
corepack pnpm test
corepack pnpm run pack:toolpkg
```

标准插件同步器会打包本目录，并从 external 附带资源中移除已经删除的六个独立入口。
服务端真实生成需要有效密钥，自动测试使用可检查请求与文件写入的 HTTP/Host 夹具。
