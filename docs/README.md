# Operit2 设计与模型

[中文技术白皮书](Operit2技术白皮书.pdf) · [Technical whitepaper](Operit2-Technical-Whitepaper.pdf) · [用户协议与隐私政策](privacy-policy-zh.md)

## 多设备协作

- [执行归属](core-node-space-binding-architecture.md)：多台设备都持有对话时，谁有权继续下一轮？
- [节点通信](link-access-architecture.md)：为什么连接、信任和业务路由必须分开？
- [路由与分发](device-net-routing-distribution.md)：怎样选择路径，哪些订阅能共享上游？
- [权限边界](permission-access-architecture.md)：为什么远端身份、用户批准和系统授权不能互相替代？

## 数据一致性

- [持久化同步](sync-architecture.md)：为什么传输完成仍可能没有收敛？
- [事务模型](transaction-model.md)：怎样证明迁移、重放和历史合并保持语义？
- [同步与迁移的情形推演](transaction-sync-contract.md)：并发修改、删除、离线和格式变更相遇时，结果应当是什么？
