# 2026-12-08 CChO 组卷排版失败事故报告

## 影响

- 线上任务 `d5718060d6c068e9962e6edc280fa6b4`，标题“分析化学-32届及之前决赛真题”，包含 38 道题。
- 任务状态为 `failed`，错误码为 `render_compile_failed`；题目版 PDF 在编译阶段失败，用户无法下载。
- 这次任务没有已录入的答案，故没有答案版 PDF。

## 排查与根因

工作进程最初只记录到 `tex_compile_error`，没有保留 XeLaTeX 的首条错误和题目位置。对该任务做服务器端定向统计后，发现第 15 道题（题库 ID 723）使用 `adjustbox` 环境。旧模板没有加载它。第一次部署宏包修复后，原卷越过编译阶段，但随后被缺字检查拦下。第二次部署的诊断给出缺字编号 `U+81DC`（“膜”）：旧的 Fandol 中文字库不能完整覆盖这份化学试卷。第一次 Noto 字体修复仍然失败：镜像虽已安装字体，但 `openin_any=p` 禁止 TeX 读取绝对路径，模板因此回退到 Fandol。

## 修复

- 模板加载 `adjustbox`；并根据线上 4,528 道公开题目与现有解答的命令统计，补充 `mathtools`、`diagbox`、`esint`、`siunitx`、`chemfig`、`textcomp`。这些宏包均在生产渲染镜像中存在。
- 为长题干启用 `\sloppy` 和 `\emergencystretch=3em`，减少普通换行导致的整卷溢出失败。
- 编译失败时向工作进程提供首条 TeX 错误类型与行号；日志过滤掉题目正文，便于以后定位兼容问题。
- 对缺字只记录 Unicode 编号。渲染镜像安装 Noto CJK，通过工作目录内的相对符号链接加载 Noto Serif CJK SC，保留 `openin_any=p` 的文件读取限制；缺少该字体的本地环境仍可回退到原字库。
- CI 的真实 Compose 排版样例加入“膜”，让中文覆盖问题在发布前暴露。
- 扩充编译回归样例，覆盖 `adjustbox`、`diagbox`、`\oiint`、扩展箭头和 `chemfig`。

## 验证与恢复

- 本机 `cargo test --locked --manifest-path backend/Cargo.toml render_jobs::`：通过。
- 本机 XeLaTeX/Poppler 合成题目版和答案版编译测试：通过。
- GitHub Actions 对修正版 `f222756` 的 Rust、前端、生产 Compose 实际排版与 PDF 下载检查通过；线上已部署该版本，`/api/health` 返回 API 正常且数据库已连接。
- 服务器上以原任务快照重排生成任务 `1c9a302732fb64a7f6fced7ab9476c1a`，状态 `completed`，无错误；题目版 PDF 为 24 页 A4、1,086,688 字节。下载副本保存在本地忽略目录 `data/ccho-analytical-38-questions.pdf`。PDF 可打开，文字抽取能检出“膜”，首页目视没有明显乱码或缺字。这次任务无答案，因此没有答案版。
- 部署时 VPS 的 19 GB 系统盘一度被 Docker 测试构建缓存和排查镜像占满，导致镜像层解压失败。清除了 6.518 GB 未使用的构建缓存，以及本次排查创建的 `ccho-*-debug` 测试镜像后，部署完成；生产容器与数据库卷未清理。部署后剩余约 3.1 GB。

## 后续防护

新题可能引入当前未使用的 TeX 宏或自身存在语法错误。宏包覆盖只能解决已知环境与常用命令，不能代替上传时的编译检查。发生新错误时，工作进程现在会记录可定位的错误类别和行号，同时保持题目正文不进入日志。
