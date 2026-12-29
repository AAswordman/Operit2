# Operit2 设计与模型

[中文技术白皮书](Operit2技术白皮书.pdf) · [Technical whitepaper](Operit2-Technical-Whitepaper.pdf) · [用户协议与隐私政策](privacy-policy-zh.md)

## MOSS 个人 Agent

- [从第一条消息到跨设备协作](moss-getting-started.md) · 设置、任务、成果、记忆与常见问题
- [设备设置](moss-node-settings.md) · [执行策略与回执](moss-execution-policy.md) · [跨端同步](moss-space-sync.md)
- [记忆与成长](moss-memory.md) · [学习和长期关注](moss-lifecycle.md) · [多库授权](moss-libraries.md)
- [扩展与记忆视图](moss-extensions.md) · 独立启停、跨设备 MCP 查询与可替换的展示插件
- [外部 Agent](moss-external-agents.md) · [Codex 历史](moss-codex-history.md) · [文件与终端](moss-file-terminal-tools.md)
- [上下文](moss-context.md) · [用量与诊断](moss-usage-ui.md)

- [形象、成果与浏览器](moss-results.md) · 参考图动作、文件预览和跨设备验收
- [架构与调用链](moss-architecture.md) · 按功能定位源码，理解前台交接、工具选路、任务恢复、记忆与同步

## 多设备协作

- [执行归属](core-node-space-binding-architecture.md)：多台设备都持有对话时，谁有权继续下一轮？
- [节点通信](link-access-architecture.md)：为什么连接、信任和业务路由必须分开？
- [路由与分发](device-net-routing-distribution.md)：怎样选择路径，哪些订阅能共享上游？
- [权限边界](permission-access-architecture.md)：为什么远端身份、用户批准和系统授权不能互相替代？

## 数据一致性

- [持久化同步](sync-architecture.md)：为什么传输完成仍可能没有收敛？
- [事务模型](transaction-model.md)：怎样证明迁移、重放和历史合并保持语义？
- [同步与迁移的情形推演](transaction-sync-contract.md)：并发修改、删除、离线和格式变更相遇时，结果应当是什么？
