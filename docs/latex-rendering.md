# 聊天 LaTeX 渲染

聊天的行内和块级公式共用 `apps/flutter/thirdparty/flutter_math_fork` 中的
Dart 解析器与 Flutter 排版组件。支持 `$…$`、`$$…$$`、`\(…\)`、`\[…\]`
外层定界符。块级公式可以水平滚动。

## 常用能力

| 类别 | 语法与行为 |
| --- | --- |
| 数学排版 | 分式、根式、二项式、上下标、积分、求和、极限、运算符、重音、伸缩括号、上下括号与箭头 |
| 文本与字体 | 中文与英文混排；`\text`、`\textbf`、`\textit`、`\textsf`、`\texttt`、`\textnormal`、`\mbox`、`\hbox`；数学字体包括 `\mathnormal`、`\mathbb`、`\mathcal`、`\mathscr`、`\mathfrak`、`\bm` |
| 模式嵌套 | 文本中可用 `$…$`、`\(…\)`、`\ensuremath{…}`；文本和色框中可直接嵌套数学环境，环境结束后恢复文本模式并保留空格 |
| 颜色与边框 | CSS 颜色名称、`#RGB`、`#RRGGBB` 和六位十六进制颜色；`\color`、`\textcolor`、`\colorbox`、`\fcolorbox`、`\fbox`、`\boxed` |
| 删除线 | `\cancel`、`\bcancel`、`\xcancel`、`\sout`；交叉删除线绘制两个方向 |
| 间距与尺寸 | 正负 `\hspace`、`\hspace*`、`\kern`、`\mkern`、常用数学间距、`\rule`、`\raisebox`、`\strut`、`\mathstrut`、`\phantom`、`\hphantom`、`\vphantom` |
| 重叠排版 | `\smash`、`\smash[t]`、`\smash[b]`；`\llap`、`\rlap`、`\clap` 和对应的 `\mathllap`、`\mathrlap`、`\mathclap` |
| 换行 | `\\`、`\newline`、`\\[尺寸]`、`\\*[尺寸]`；普通公式和文本样式内都产生实际的新行 |
| 矩阵 | `array`、`darray`、`matrix`、`pmatrix`、`bmatrix`、`Bmatrix`、`vmatrix`、`Vmatrix`、`smallmatrix`、`subarray`、`\substack`；大矩阵的星号形式接受 `[l]`、`[c]`、`[r]` 指定所有列的对齐方式 |
| 多行环境 | `aligned`、`align`、`align*`、`alignedat`、`alignat`、`alignat*`、`split`、`gathered`、`gather`、`gather*`、`cases` 及其展示和右括号变体 |
| 独立公式与标记 | `equation`、`equation*`、`displaymath`；`\tag{…}` 和 `\tag*{…}` 在整个公式旁显示显式标记 |
| 自定义宏 | `\newcommand`、`\renewcommand`、`\providecommand` 及星号形式；最多九个参数，支持可选首参数及默认值；`\def` 为局部定义，`\gdef` 支持全局定义和分隔参数；定义仅在当前公式解析上下文内有效 |

`\textnormal` 会恢复常规字族、字重和字形。文本中的 `·`、`\cdotp`、
`\textperiodcentered`、`\textbullet`、`\textellipsis` 可以与中文样式组合。

## 范围

这里处理的是嵌入聊天的公式片段。没有文档级计数器，`equation`、`align`
等环境不会自动生成编号；显式 `\tag` 属于整个公式，不实现逐行编号。
完整文档、`\documentclass`、`\usepackage`、TikZ、外部宏包、自定义颜色模型、
定宽段落表格列和任意 TeX 程序不属于本渲染器的完整兼容范围。
未知命令和不合法参数继续报告解析错误。

## 回归检查

在 `apps/flutter/app` 目录运行：

```powershell
fvm flutter test --no-pub test/latex_compatibility_test.dart test/latex_layout_test.dart test/latex_macro_test.dart
```

测试覆盖实际 Flutter 布局和绘制，检查颜色背景、删除线方向、负间距位移、
换行位置、矩阵对齐、盒子尺寸、文本模式恢复、宏作用域、错误输入，
并保留两层数组、中文、颜色和横线组合的卡片回归样例。
