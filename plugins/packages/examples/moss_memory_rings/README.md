# 记忆年轮

这个示例给 MOSS 的「长期记忆」增加一个可选视图。圆环显示各类记忆所占比例，下面的列表可以按数量或更新时间排序。切换排序后，同一类别仍使用原来的颜色。

如果你想接入另一个可搜索的笔记库，请看[只读 Markdown 服务](../moss_markdown_memory/)。这个包只负责画出已经汇总的分类。

## 运行示例

准备好 Node.js 和 TypeScript 编译器，在仓库根目录编译示例并运行测试。

```sh
tsc -p plugins/packages/examples/moss_memory_rings/tsconfig.json
node --test plugins/packages/examples/moss_memory_rings/tests/rings.test.cjs
```

将 [manifest.json](manifest.json) 和编译生成的 `dist/` 一起压缩为 ZIP，扩展名改为 `.toolpkg`。打开压缩包时应直接看到 `manifest.json` 和 `dist/main.js`，不要在外层再包一个项目目录。

在要显示年轮的设备上导入并启用插件。打开「moss → 长期记忆」，点标题，在「插件视图」下选择「记忆年轮」。示例声明为设备级安装，默认关闭。停用后可重新选择内置视图，记忆条目仍然保留。

## 从哪里开始修改

[注册代码](src/main.ts) 先注册 `compose_dsl` 页面，再把同一个路由注册到 `moss_memory_view`。复制示例时，保持清单的 `toolpkg_id` 和路由中的包名一致。宿主只挂载用户选中的入口。

[渲染代码](src/rings.ui.ts) 从初始状态读取以下三个字段。可以先用这组虚构数据设计布局。

```json
{
  "locale": "zh",
  "total": 5,
  "landscape": {
    "human": { "count": 3, "last": 1770000000000 },
    "projects": { "count": 2, "last": 1770086400000 }
  }
}
```

这里「关于我」占圆环的 60%。点「按更新时间」后，「项目」排在前面。时间为 Unix 毫秒，空类别可以缺省。视图未收到任何分类时应显示空态。

这个入口不提供笔记标题、正文、原始证据或会话标识。宿主给其他 SDK 接口的授权仍需独立检查。修改渲染代码时，请保留[自动化用例](tests/rings.test.cjs)对空数据、单类别、排序和输入不变性的检查。

[导航接口](../../../docs/UI_NAVIGATION.md#memory-views) · [MOSS 扩展说明](../../../../docs/moss-extensions.md)
