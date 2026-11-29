# 聊天状态动画

顶部状态胶囊与“节点与路由”面板的循环动画使用 Flutter AnimationController。

- 运算图标的外圈正向旋转、内圈反向旋转，每轮均为完整一圈，使循环边界的位置和运动方向连续。此前内圈每轮旋转 1.4 圈，控制器从 1 重置到 0 时会突然改变角度。
- 路由光效通过 `TopBarDynamicCapsule.dart` 中的 `paintRoutingFiberPulse` 共同绘制。光点抵达终点后，拖尾继续离开路径，完整结束后才开始下一轮；光点在路径两端渐入渐出。交接时错开的两条光效分别完成自身循环。此前只移动光点到终点便重置，仍在路径中的拖尾和光点会突然消失。
- 顶部交接图标的扩散环在一轮两端透明，避免循环开始时突然出现。交接周期为 1500ms，面板周期为 1600ms，为拖尾离开终点留出时间，维持接近原来的移动速度。

`chat_status_animation_loop_test.dart` 对真实顶部图标在连续两轮边界前后的绘制结果进行像素比较，并验证光点到达后拖尾仍继续运动、最终完整消失。设备行和弹层布局由现有 `chat_context_stats_device_rows_test.dart` 与 `chat_context_stats_popup_geometry_test.dart` 覆盖。
