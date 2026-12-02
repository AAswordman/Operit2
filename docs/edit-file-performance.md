# edit_file 文本替换与局部 diff

2026-12-02 的 `operit-edit-file-anr-report-20261202.zip` 提供了 Android ARM64 工具耗时和 HostRuntimeANR 摘录。附件中的建议是分析材料。日志包含 197,906 ms 的失败调用、42,332 ms 的成功调用，以及一次至摘录结束仍未完成的调用。`rawBytes` 是全部参数的总体积，不是 OLD 长度；附件缺少原始文件与 OLD/NEW，无法重放实际业务输入或分摊算法耗时。

## 当前执行链路

```text
edit_file(path, old, new)
  → StandardFileSystemTools.editFile
  → 路径和设备路由
  → VFS.readFile
  → editFileText：唯一文本匹配、生成替换区间、替换、局部 diff
  → VFS 写入与现有文件同步
```

文件工具直接拥有编辑逻辑，不调用模型或 provider 服务。已删除 `FileBindingService.rs`、其模块导出、`RuntimeStructuredEditAction/Operation`、RuntimeSupport 编辑与 diff 方法、类型转换函数，以及 `EnhancedAIService` 的空镜像字段。CLI 的行内高亮函数归还 CLI。

当前 `apply_file` 公共入口只把 create/replace/delete 分发给文件工具本身；`edit_file` 不再绕经 `apply_file`。v1 文件未修改。

## 匹配与替换

参考 [Pi edit-diff.ts，5162b010](https://github.com/earendil-works/pi/blob/5162b010565ffc48f6dcefd06629907b36346645/packages/coding-agent/src/core/tools/edit-diff.ts)：

- 在 LF 视图里做唯一子串查找。精确命中后保留该区间；重复命中，包括重叠出现，报错要求补充上下文。
- 格式兼容仅包括 NFKC、每行末尾空白、弯引号、破折号和特殊空格，然后仍做子串查找。不删除缩进或所有内部空白，不做相似度评分，也不接受拼写不同但相似的代码。
- 格式归一化可能改变 Unicode 字节数。此时将匹配区间扩到实际触及的完整行，把这些行映射回原始 LF 视图；其余行保留原始内容。
- OLD 不能为空；NEW 可以为空，表示删除。无变化时报错，不写文件。
- 写回时将区间映射到原始文件，保留 BOM、区间外的混合换行，并使用被替换行的换行方式插入新内容。

已移除旧的可变行窗口 n-gram 搜索，也移除了此前加入的 4 KiB / 120 行拒绝阈值、工作量限制、时钟熔断和大块粗略 diff 分支。大块 OLD 的成功与失败都走同一套文本匹配算法。

## diff

保留 `FileTextEdit { range, replacement }` 到 diff 层。`edit_file` 只在区间所在整行前后各取 32 行，使用线性工作空间的 Myers 行差异生成带 3 行上下文的 unified hunks。全局行号由窗口偏移恢复，缺失末尾换行有标准标记。详细差异不受 OLD 大小阈值限制。

`write_file`、`create_file` 直接使用同一工具内的 diff 函数；完整写入没有现成的局部编辑区间，因此比较完整内容。文件工具不再调用 RuntimeSupport 来生成 diff。旧 `aiDiffInstructions` 结果字段保持为空，差异只存入 `diffContent`。

## 验证

生产源码的独立 Rust harness 覆盖约 96 KiB 文件中的约 5.6 KiB / 65 KiB 精确替换、大块缺失、OLD/NEW 合计约 65 KiB 的不相似替换、25,000 行文件的局部窗口、详细差异保留、Unicode 长度变化、BOM、混合 CRLF/LF、经典 CR、拼接边界、空 NEW、重复匹配与无变化。独立 patch 应用器检查 diff 能精确重建修改结果。CLI 原有大行 Unicode 高亮也纳入验证。另将生产文件工具方法和参数校验原样纳入内存 VFS 边界 harness，验证成功只写入一次、失败不写入、空 NEW、create/replace/delete 分发。24 项 Rust 验证全部通过。

补充 Node 检查 16/17 通过；失败项是现有 `vfs_dependency_boundary` 对未修改的 `LocalModelProvider.rs` 全文件做文本扫描，误命中测试 fixture 内的 `std::process::id()`，已核对 HEAD 同样包含该行。

未编译完整应用，未重放缺失的业务文件，也未进行 Android ARM64 真机 ANR 与耗时复测。
