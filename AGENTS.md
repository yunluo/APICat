# AGENTS.md

apicat —— Rust + cpui，参考开源接口测试工具 Bruno

## 第一原则

D:\Python_Work\ref\bruno 这里是Bruno 源代码,后续开发本项目的第一原则是必须查看Bruno源代码实现,UI实现,翻译为rust,先按照机械翻译转换,实现对齐(ref/ 只读,绝不改/提交,可以 git pull)。性能第一:渲染热路径零多余分配/克隆,重活后台化。

- Windows 64 位单 exe,驱动静态链接,不用 UPX、不拆 DLL、不做插件;**本地只 debug 构建+测试验证**,release/dist 由用户自产/GitHub ci,不自行 bump 版本号/打标签。

- 对齐表 `docs/***.md` 随每个完成的功能更新对应行(写前先核实代码现状);locale `en.yml`/`zh-CN.yml` 键一致,文案一律 `t!`,
- 每次代码改动收尾:`cargo fmt --all` → checkout 还原 fmt 噪声文件→ `cargo build`(debug)→ `cargo test --workspace`,零警告。
- 版本变更时 CHANGELOG.md 与 CHANGELOG_zh.md 同 commit 双语各记一段(一行一条用户可见结果)。
- commit 英文主题夹中文术语;多行 message 用 `git commit -F <文件>`(cmd 多行 -m 会截断);push origin(gitee)与 github 分开跑。
- Bruno 原有商业功能不做同步，但是 git 功能需要
