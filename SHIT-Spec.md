# SHIT-Pool 在线排版 LaTeX 规格

本文件描述石库**在线组卷 PDF** 当前提供的 LaTeX 环境。依据 `backend/src/render_jobs/template.rs`、`backend/render/ccho/paper-core.sty`、`backend/render/ccho/Dockerfile` 与 `compile.sh`；更改这些文件时应同步更新本规格。题目详情页的 KaTeX 预览及单题 `tex` 导出使用不同流程，不适用本表的完整宏包承诺。

## 输入与模板

- 排版引擎为 XeLaTeX；唯一可选模板为 `ccho`，文档类是 `ctexart`，纸张为 A4。服务器自动生成导言区、试卷标题、题号和题目版／答案版文件。题干与默认解答按顺序插入文档正文；录入内容应是 **LaTeX 正文片段**，无需 `\documentclass`、`\begin{document}` 或 `\end{document}`。
- 中文正文使用 Noto Serif CJK SC 字体文件；拉丁文字和数学字形由模板中的 `newtxtext`、`newtxmath` 提供。正文支持中文、文字样式、常规数学模式与下列已加载宏包。
- 题目版只包含题干；存在默认解答时，答案版在相应题目后插入该解答。未录入答案的题目在答案版标注“未录入答案”。多个解答中仅默认解答进入在线组卷。

## 已自动加载的扩展

这些宏包由服务器模板预加载，题干和解答中可以直接使用相应正文命令，无需再次写 `\usepackage`。

| 用途 | 宏包 | 常见用法 |
| --- | --- | --- |
| 数学与符号 | `amsmath`、`amssymb`、`mathtools`、`esint`、`newtxmath` | `align`、`cases`、`\xrightleftharpoons`、`\oiint` |
| 化学 | `mhchem`（version 4）、`chemfig`、`siunitx` | `\ce{H2O}`、`\chemfig{...}`、`\SI{2.0}{\mole}` |
| 绘图与图片 | `tikz`、`graphicx`、`adjustbox` | `tikzpicture`、`\includegraphics`、`adjustbox` 环境 |
| 表格 | `array`、`tabularx`、`longtable`、`booktabs`、`diagbox` | `tabularx`、`\toprule`、`\diagbox{行}{列}` |
| 文字与版面 | `xcolor`、`textcomp`、`geometry`、`needspace`、`microtype`、`fancyhdr`、`lastpage`、`newtxtext` | `\textcolor`、`\Needspace`、`\enspace` |

模板还定义了 `\PaperBlank`、`\PaperOptionsFour`、`\PaperOptionsTwo`、`\PaperOptionsOne`、`\PaperFigure`、`paperdatatable` 等 CChO 排版命令；定义以 `paper-core.sty` 为准。`\PaperTitle`、`\PaperSection` 和页眉页脚由服务端控制，题干中通常不需要重复调用。

镜像安装了 `texlive-xetex`、`texlive-lang-chinese`、`texlive-fonts-recommended`、`texlive-fonts-extra`、`texlive-science`、`texlive-pictures` 和 `texlive-plain-generic`。**安装不等于自动加载或兼容性承诺**：若正文需要表中没有的宏包，应先在模板中增加并通过生产 Compose 排版测试；不要在题干中加入新的 `\usepackage`。

## 推荐的题干片段

```tex
计算 $\int_0^1 x^2\,\mathrm{d}x$，并写出 $\ce{H2O}$ 的化学式。

\begin{align*}
  \int_0^1 x^2\,\mathrm{d}x &= \frac13.
\end{align*}
```

配图使用已上传题图返回的路径，例如 `\includegraphics[width=.6\linewidth]{images/<64位小写十六进制哈希>.png}`。当前只接受石库内的 `images/<哈希>.png` 或 `.jpg`；不支持任意本地路径、网络 URL 或直接引用外部文件。单张图上传上限 8 MiB、宽高各不超过 4096 像素；一次组卷最多引用 32 张不同图片，图片总量不超过 24 MiB。

## 执行边界与失败条件

- 每次提交 1–40 道题；每份 PDF 上限 16 MiB。题目版和答案版分别在隔离容器中编译两遍，单次容器执行上限 80 秒。
- 编译容器无网络、只读根文件系统，禁用 shell escape；TeX 文件读取和写入限制为 `openin_any=p`、`openout_any=p`。题干中的代码不会获得服务器文件系统或命令执行权限。
- 未定义命令、缺失图片、XeLaTeX 错误、缺字或 `Overfull ...box` 都可能使任务失败。模板启用了宽松换行，但不能保证任意长公式、宽表格或复杂 TikZ 图都适合 A4 页面。
- 在线排版直接使用题干和默认解答中的 LaTeX；网页 KaTeX 预览可能不支持 `tikzpicture`、`chemfig` 或完整 LaTeX 排版效果。最终以生成的 PDF 为准。

此规格记录当前线上能力，不表示可以在题库内容中执行任意 TeX 文件或加载未列出的宏包。
