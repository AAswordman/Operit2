# 事务同步与迁移

## 一、准则

**业务修改以事务为单位原子提交，由后来修改生效；最终同步后，两个文件一致。**

**历史遗忘原则。** 任何历史，只要它与其他历史之间的区别不再影响任何合法的未来业务结果，就应当允许被遗忘。

遗忘的是无法再区分的过去，不是已经生效的修改。完整历史定义正确结果；等价状态可以替代原文。哪些区别仍有意义，取决于业务允许的后续操作，见[事务模型中的推导](transaction-model.md#历史遗忘与最小充分状态)。

**事务时效性原则。** 设备空间决定可直接重放的事务保存期，默认 **7 天**。超过保存期、且已经由可导出的基线完整承接的事务，不再作为独立修改传播。副本缺少这部分历史时，对相应数据集的增量资格过期；重连时合并基线差异和未覆盖修改，再接续增量。过期不删除设备、成员资格或业务数据。

保存期按正整数天设置，一天为 24 小时。以 Unix 纪元起算，按保存期等宽分块，保留当前块和上一个完整块；默认 7 天时每笔事务至少保留 7 天，通常在 7～14 天之间进入候选。有 `network.policy.update` 权限的成员可在设备空间修改，或用 `operit2 cli link control policy set sync.transactionRetentionDays 14` 设为 14 天；`operit2 cli link control policy list` 查看当前值。延长保存期不会还原已封存的原文。

两端完成迁移和本轮增量交换后，比较最终同步内容。各端以自己的导出范围检查比较是否过期；有新事务则继续增量交换。内容仍有差异时，对每个 owner 优先以同步业务内容字节数更大的一方为权威；大小相同时按业务修订、节点优先序决定。强制校正并保存同一条初始化事务，再比较确认一致。

## 二、定义

| 名称 | 定义 |
| --- | --- |
| 数据接口 f | DataStore、SQL 和普通文件共有的逻辑访问与变换接口，暴露路径、归属、字段和值，以及设置、删除、增量等操作语义。 |
| 事务 | 以 SQL 记录承载的一组原子修改，含固定身份、顺序、目标和操作；目标数据可为 DataStore 或 SQL。 |
| 修改顺序 | 因果上后发生的修改排在后面；并发修改按统一逻辑时间和稳定身份排序。文件新旧取最后业务修改的顺序。 |
| preference 迁移 | 格式迁移：转换同一数据集内部的字段、类型和编码，例如 `name → displayName`。 |
| layout 迁移 | 归属迁移：移动路径、转交模块或明确退休旧来源；本机持有执行进度。 |
| SQL 迁移 | 格式迁移：转换表结构及行的表示；数据库结构版本与业务修改版本分别记录。 |
| merge | 将两端事务按统一顺序和规则计算为一致的业务状态。 |
| 事务合并 | 用等价的较新事务或完整基线替代已覆盖历史，持久保存覆盖身份后删除旧 payload；后续外来修改保持相同业务结果。 |
| merge rule | 数据所属模块声明的合并策略，包括冲突、删除、内容判同和引用处理。 |

类型、运算、迁移等价、高阶事务和收敛公式见 [事务模型](transaction-model.md)。以下情况表沿用其中的记号。

## 三、情形推演

格式例子：v1 的 `name` 在 v2 改为 `displayName`。记 $d=\text{displayName}$，$W_1(x,r)$、$W_2(x,r)$ 分别为两个版本对该字段写入 x、业务修订为 r 的事务；$V$ 为本机支持的格式版本。下表均指相应处理完成后的结果。

| 情况 | 文字期望 | 符号表达 |
| --- | --- | --- |
| 乱序、重复到达或离线修改 | 按统一顺序合并，每个事务效果计入一次。 | $R(\mathcal H)=R(\pi(\mathcal H\Vert\mathcal H))$ |
| $T_1$ 写 $x=x_1,y=y_1$，较新的 $T_2$ 只写 $x=x_2$ | x 取后者，y 保留前者；各事务整体发布。 | $\rho(T_1)<\rho(T_2)\Rightarrow R([T_1,T_2])[x]=(x_2,\rho(T_2)),\ R([T_1,T_2])[y]=(y_1,\rho(T_1))$ |
| 同一字段先赋值 A、再赋值 AB | 保留 AB 的原身份和顺序，删除被覆盖的 A；外来更高顺序的写入仍生效。 | $r_1<r_2\Rightarrow[W(k,\text{A},r_1),W(k,\text{AB},r_2)]\xrightarrow{\mathsf M}[W(k,\text{AB},r_2)]$ |
| 旧事务同时修改 x、y，新事务仅覆盖 x | y 仍有效，旧事务整体保留。 | $T_1=(x:=\text{A},y:=1),\ T_2=(x:=\text{AB})\Rightarrow T_1\in\mathcal H_c$ |
| 合并后收到乱序、重复或离线事务 | 已覆盖身份按空效果确认，其余按原顺序处理，结果等价于完整历史。 | $R_b(\mathcal H\cup_{\mathrm{id}}\mathcal U)\equiv R_{b_c}(\mathcal H_c\cup_{\mathrm{id}}(\mathcal U\setminus K_c))$ |
| A 写丙30，B 的旧格式乙20晚到 | 两端保留丙30。 | $R([W_2(\text{丙},30),W_1(\text{乙},20)])[d]=(\text{丙},30)$ |
| A 写丙30，B 在旧版写乙40后升级 | 两端采用乙40。 | $R([W_2(\text{丙},30),W_1(\text{乙},40)])[d]=(\text{乙},40)$ |
| A 写丙30，B 最后迁移甲10 | 甲仍是修订10，两端保留丙30。 | $m_F(W_1(\text{甲},10))=W_2(\text{甲},10);\ R([W_2(\text{丙},30),W_1(\text{甲},10)])[d]=(\text{丙},30)$ |
| 本地 v2 收到 v1 | 同一规则转换状态和旧事务，保留业务修订。 | $m_F(W_1(x,r))=W_2(x,r)$ |
| 收到未来格式 | 原文进入待处理，升级就绪后应用。 | $v(T)>V\Rightarrow T\in P;\ \operatorname{ready}(T)\leadsto(T\in E\land T\notin P)$ |
| 旧路径事务晚到 | 按 layout 映射交给当前归属。 | $\operatorname{loc}(T)=p_{\mathrm{old}}\Rightarrow\operatorname{loc}(m_L(T))=p_{\mathrm{new}}$ |
| layout 明确退休旧来源且迁移已完成 | 历史事务按空效果确认，账本保留原文；当前业务数据保持原值。 | $m_L(T)=\epsilon;\ \operatorname{Apply}(m_L(A),\epsilon)=m_L(A)$ |
| 新路径归属尚未识别 | 保存原文，layout 升级就绪后应用。 | $\neg\operatorname{ready}_L(T)\Rightarrow T\in P;\ \operatorname{ready}(T)\leadsto T\in E$ |
| 旧路径与旧格式同时出现 | 完成两种转换，保留原事务身份和顺序。 | $m_A(\mathcal T)=(m_F)_{m_L(A)}((m_L)_A(\mathcal T))$ |
| 强制校正后合并该文件的历史 | 以完整文件及所有条目建立可导出的初始化事务，覆盖范围内旧 payload 可回收；保留原业务修订及覆盖凭据。 | $\mathsf M^*(A_0^*,K^*)=((A_0^*,K^*),[])$ |
| 漏记、漏传或漏应用 | 从原始历史、另一端或有版本依据的检查点补齐。 | $\mathcal H'=\mathcal H\cup_{\mathrm{id}}\mathcal H_{\mathrm{missing}};\ C(A_f)=C(B_f)=C(R(\mathcal H'))$ |
| 迁移或应用中断 | 按本机进度恢复，完成项保持幂等。 | $\operatorname{resume}_m(A_j,j)=m(A);\ R(\mathcal H\Vert\mathcal H)=R(\mathcal H)$ |
| 内容相同、ID 不同 | 按模块规则判同，持久映射供后续旧 ID 写入使用。 | $x\sim_\mu y\Rightarrow\alpha(\operatorname{id}(x))=\alpha(\operatorname{id}(y));\ \alpha\circ\alpha=\alpha$ |
| 引用先到、目标后到 | 保留引用，可选记忆库暂按空库读；目标到达后解析。 | $i\notin A\leadsto(\operatorname{ref}(q)=i\land\operatorname{readOptional}(i)=\varnothing);\ i\in A\leadsto\operatorname{resolve}(q)=A[i]$ |
| 删除后收到较早写入 | 保留删除事实；较新恢复由声明规则决定。 | $\rho(T_{\mathrm{write}})<\rho(T_{\mathrm{delete}})\Rightarrow R([T_{\mathrm{delete}},T_{\mathrm{write}}])[k]=\dagger$ |
| 一个数据集待处理，另一个已就绪 | 独立数据集继续提交。 | $T_a\in P\land\operatorname{ready}(T_b)\land\operatorname{owner}(T_a)\ne\operatorname{owner}(T_b)\leadsto T_b\in E$ |
| 二阶事务修改一阶事务 | 保留原文，求有效视图并重算受影响结果。 | $T_a^{\mathrm{eff}}=\operatorname{Apply}_{\mu_T}(T_a,[T_{T_a}])$ |
| 同版本、本轮增量已交换且比较未过期，内容仍不同 | 判为同步错误，选权威快照覆盖并再次比较。 | $C(A')\ne C(B')\leadsto C(A_f)=C(B_f)=C(X^*)$ |
| 校正期间出现新事务 | 使用最新历史重新同步，再比较和决定校正。 | $(\nu'_A,\nu'_B)\ne(\nu_A,\nu_B)\leadsto R(\mathcal H\cup_{\mathrm{id}}\mathcal H_{\mathrm{new}})$ |

$i\in A$ 表示身份 i 的记录存在，$\operatorname{id}$ 取记录身份；$v(T)$ 为目标数据格式版本，$\operatorname{loc}$ 为路径及归属，$\operatorname{ready}_L$ 为 layout 就绪；$x\sim_\mu y$ 表示规则判定两条记录内容相同。$T_{\mathrm{write}}$ 与 $T_{\mathrm{delete}}$ 操作同一位置 k，表中未列出的值保持原状态。
