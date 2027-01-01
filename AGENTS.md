# AGENTS.md

apicat —— 用 Rust + CPUI 重写的开源接口测试工具 Bruno（Windows 64 位单 exe）

本文件是本仓库的开发规范和行为准则，面向所有在本仓库工作的 coding agent。核心目标：对齐 Bruno 的 **UI 一致性、交互一致性、功能一致性**，用 Rust 实现同等行为。

## 第一原则：以 Bruno 源码为准

- 官方 Bruno 源码参考目录：`D:\Python_Work\ref\bruno`。该目录是**只读参考**：绝不修改、暂存或提交其中任何文件；需要更新时只执行 `git pull`。
- 若参考目录缺少所需包或文件（如 `packages/bruno-app`、`packages/bruno-electron`、`packages/bruno-lang`），不要凭记忆猜测官方行为：改用完整的 Bruno 检出，或先向用户确认。
- 任何需求开工前，先查看 Bruno 对应源码：UI 组件与样式、交互流程、请求/认证/脚本/存储实现、官方文件格式。按**先机械翻译、后对齐、再优化**的顺序落到 Rust；不要自行“改进”官方语义。
- 行为有分歧时，以 Bruno 源码、官方 fixture 和协议/格式规范为准。Rust 侧无法等价实现的，必须在 `docs/feature-parity*.md` 如实标注差距，不能悄悄降级。
- 性能第一：渲染热路径零多余分配/克隆，重活（网络、IO、脚本、批量解析）后台化；性能优化不得改变官方语义。
- 搜索优先使用 `rg`；读文件、列目录使用对应的专用工具。

## 三大一致性（验收标准）

### 1. UI 一致性

- 布局层级、组件结构、视觉比例、间距、图标、字体、颜色与控件状态（hover / active / disabled / focus / error）对齐官方 `packages/bruno-app/src/components` 及对应样式。
- 界面颜色一律取主题 token（`ResolvedColors` / CPUI `Theme`），不在控件中硬编码色值；必须同时支持 light / dark / system 以及内置与自定义主题。
- 所有用户可见文案通过 `crates/apicat-gui/src/i18n.rs` 的 `tr(...)` / 带占位符的 `trf(...)` 获取（key 为英文源串），并同步补充 `hans` 与 `hant` 两套映射；不得残留硬编码提示语。
- UI 改动对照官方组件实现与 `docs/ui-parity*.md`；不引入与官方冲突的视觉语言或装饰。官方没有对应设计时先记录差异并询问，不凭空设计。

### 2. 交互一致性

- 快捷键、菜单、右键菜单、键盘操作、焦点流转、Tab 顺序、拖拽排序、选择/多选、滚动、撤销/重做、确认/取消、关闭/保存提示、toast 与状态栏反馈，均以官方 Bruno 的实际交互为准。
- 键盘焦点只能由当前聚焦控件消费：编辑器、URL、请求名、重命名框、对话框之间不得串键；关闭查找栏或对话框后，焦点回到原控件。
- 统一交互约定：Esc 取消/关闭，Enter 提交，点击外部关闭菜单/弹层，危险操作先确认；禁用态不可触发。
- CPUI 是立即模式 UI：渲染帧只声明界面并收集动作，不在渲染中直接写状态、落盘或发网络请求；上下文菜单每帧声明；控件 ID/key 保持稳定；不在每帧深拷贝整棵树。
- UI/交互改动必须在本地运行应用验证：鼠标路径 + 键盘路径（快捷键、焦点、取消、关闭）+ 窄窗口/溢出 + 中英文切换 + 浅色/深色主题。

### 3. 功能一致性

- 协议与行为对齐 Bruno：HTTP/HTTP2、WebSocket、SSE、认证方式、变量作用域与优先级、脚本/测试/断言、Collection Runner、Cookie、代理与 TLS、导入导出、Git 等。
- 磁盘格式必须兼容官方：`.bru` v2、`collection.bru` / `folder.bru`、`opencollection.yml` / `folder.yml`。读入后再写回应保持官方语义并可往返；官方 fixture 驱动的测试位于 `crates/apicat-core/tests/consistency_official.rs`。
- 覆盖错误与边缘路径：非 2xx、超时、重定向、缺失/循环变量、断线、取消、空响应、大响应、非法文件内容等；不静默吞错，不让用户数据触发 panic。
- 完成或修复功能后，更新 `docs/feature-parity.md` 与 `docs/feature-parity.zh-CN.md`（写前核实代码现状）；涉及格式/解析行为时同步 `docs/consistency*.md`，涉及界面/交互时同步 `docs/ui-parity*.md`。未完成项不得标成 ✅。

### 范围边界

- Bruno 原有的商业功能不做同步（Workspace/团队/SSO/密钥管理/审计等）；Git 功能需要对齐。
- 已被用户明确移除或排除的功能（如 GraphQL、gRPC、HTML/图片/PDF 响应预览、内置终端、分支切换、命令面板等，以 `docs/feature-parity.md` 为准）不要擅自恢复，除非用户明确要求。

## 开发规范

### 架构与模块

- Workspace 只有两个 crate：
  - `crates/apicat-core`：核心库（格式解析/模型、HTTP、WebSocket、SSE、变量、认证、脚本、runner、导入导出、主题、Git 等），不依赖 CPUI 界面。
  - `crates/apicat-gui`：CPUI 桌面端，二进制名 `apicat`，只负责展示与交互编排。
- 核心逻辑和业务规则下沉到 `apicat-core`；GUI 不复制核心实现。新代码放对应模块，不要把逻辑堆进 `main.rs`。
- 改动前先定位 Bruno 对应源码，常见映射：
  - 格式与往返：`packages/bruno-lang/v2/src`（`bruToJson.js`、`jsonToBru.js` 等）、`packages/bruno-filestore`
  - 网络/认证/WebSocket/脚本：`packages/bruno-electron/src/ipc/network`、`packages/bruno-requests/src/{network,auth,ws}`、`packages/bruno-js/src/{runtime,sandbox}`
  - UI 组件：`packages/bruno-app/src/components`、`packages/bruno-app/src/utils`、`packages/bruno-app/src/providers/ReduxStore`
- Windows 64 位单 exe，驱动静态链接；不用 UPX、不拆 DLL、不做插件。引入依赖前先确认不会破坏单 exe/静态链接与构建时间；优先复用现有依赖。
- 本地只做 debug 构建和测试验证；release/dist 由用户自产或 GitHub CI 处理。**不自行 bump 版本号、打标签、发版或修改发布配置**。工具链基线：Rust 1.89+、edition 2021、Windows 10/11。

### Rust 代码标准

- 统一 `cargo fmt --all`；本次改动不得引入新的编译警告，目标零警告。
- 用户数据、文件、网络和解析路径不得 `unwrap` / `expect` / panic；用 `Result` 返回错误，核心层用 `anyhow::Context`（或 `thiserror`）补充可读上下文，GUI 层展示错误而不是崩溃。
- 写用户文件必须走原子写 `apicat_core::fsutil::write_atomic`，防止半写损坏；不要直接 `fs::write` 覆盖请求、环境或配置。
- 热路径（渲染循环、编辑器、响应解析/高亮/折叠/过滤、变量插值、键盘处理）避免无谓的 `clone` / `String` 分配；优先借用、`&str`、`Arc`。网络、脚本、磁盘、批量解析等重活放到后台线程，通过 channel / waker 回传结果。
- 复用生命周期明确的缓存：HTTP client/TLS/连接池按连接配置缓存；响应高亮/折叠/过滤每次响应只算一次；避免每帧重复解析、排序、搜索或构造。缓存键必须覆盖会影响结果的配置（代理、TLS、连接设置等）。
- 函数短小、命名直白；注释解释“为什么”和对应的官方行为，不写重复代码语义的注释；注释密度与周围代码一致；删除死代码而不是保留。
- 不在渲染/迭代过程中修改正在遍历的集合；不新增未使用代码或仅为“以后可能用”的抽象。

### 数据与文件格式

- 解析器和写回器必须保持 round-trip；新增语法支持前先读官方源码并补 fixture/测试，再改实现。
- 区分用户持久化数据与运行时状态；临时请求放临时目录（沿用现有 transient 机制），不要写入用户 collection。
- 路径处理按 Windows 语义兼容 `/` 与 `\`；集合根目录识别沿用 `bruno.json` / `opencollection.yml` 现有规则。
- 不修改、不移动用户已有文件，除非是功能本身要求的保存/重命名/删除操作；破坏性操作必须先确认。

### 国际化

- 新增文案先以英文源串调用 `tr("...")` / `trf("...", &[...])`，并同时在 `hans` 和 `hant` 中补翻译；两套 map 的 key 保持一致。
- 带占位符的文案使用 `trf`，翻译中保留 `{name}` 占位符；不要拼接未翻译的英文提示或硬编码中文。
- 术语对齐项目现有译法和官方中文/繁体用语，同一概念只用一种叫法。

### 测试与验证

- 纯逻辑、解析、协议、认证、变量、导入导出等改动：在 `crates/apicat-core` 对应模块或 `tests/` 补单元/集成测试；修 bug 先写能稳定复现的测试。
- 官方一致性测试依赖 Bruno 参考源码 fixture：`crates/apicat-core/tests/consistency_official.rs`，默认指向 `D:\Python_Work\ref\bruno`，也可用 `OFFICIAL_BRUNO_HOME` 指向完整 Bruno 检出。fixture 缺失时测试会直接返回，**不要把跳过当作通过**；必要时明确说明未覆盖。
- 涉及 UI/交互/主题/键盘/对话框/拖拽的改动：本地运行 `cargo run -p apicat-gui -- examples\demo-collection`，按三大一致性逐项实测；有条件时截图对照官方。
- 每次代码改动收尾：
  1. `cargo fmt --all`；检查 diff，剔除无关文件的格式化噪声（只保留与本改动相关的格式化）。
  2. `cargo build`（debug）；本次改动不新增警告。
  3. `cargo test --workspace`；全部通过。不能只跑单个测试就宣称完成。
- 本地调试产物（`dist/`、`out/`、`build_out.txt`、`.peek`、临时截图/日志）不得进入提交。

### 文档同步

- 功能/修复完成：更新 `docs/feature-parity.md` 与 `docs/feature-parity.zh-CN.md` 对应条目，状态按代码现状如实填写（✅ / 🟡 / ❌）；写前先核实实现。
- 格式/解析/往返行为变化：同步 `docs/consistency.md` 与 `docs/consistency.zh-CN.md`。
- UI/交互变化：同步 `docs/ui-parity.md` 与 `docs/ui-parity.zh-CN.md`。
- 用户可见能力变化：同步 `README.md` 与 `README.zh-CN.md`，双语保持一致，不夸大未实现能力。
- 版本变更时，按用户要求同步 `CHANGELOG.md` 与 `CHANGELOG_zh.md`（双语同 commit，一行一条用户可见结果）；未得到版本变更指示时不自行 bump 版本号。

### Git 与提交

- 只在用户要求时提交；提交前检查 `git diff`，确保只包含本次相关改动，不带 `target/`、`dist/`、临时文件或参考目录内容。
- 提交主题用英文、可夹中文术语（如 `.bru`、变量等），一行说明用户可见结果；多行 message 用 `git commit -F <文件>`（cmd 下多行 `-m` 会被截断）。
- 推送只在用户要求时执行；如仓库配置了多个远端（如 GitHub 与 Gitee），各远端分别检查并单独推送，不混为一次。
- 开发直接在 `main` 主分支进行，不新建功能分支；除非用户明确要求建分支。
- `ref/bruno` 是只读参考，绝不修改、暂存或提交。

## 行为准则（Agent 工作方式）

- **先读后写**：动手前先读相关现有代码、测试、文档与 Bruno 对应实现；不确定就查源码，不猜。参考源码缺失或与预期不一致时，先向用户报告。
- **先对齐再优化**：先机械翻译并对齐 UI/交互/功能，再做性能优化；优化不能改变行为。
- **最小必要改动**：不重构无关模块，不顺手改格式、命名或注释；每处改动都应能对应到需求或一致性缺口。
- **如实报告**：未实现、部分实现或未验证的内容要明确说明；不以测试全绿掩盖功能差距；声称完成前必须实际运行构建、测试与必要的手工验证，并确认输出。
- **遵守已确认的产品取舍**：商业功能不同步；已移除功能不擅自恢复；范围外需求先确认再做。
- **规范服从仓库现实**：若本文件与仓库实际结构、用户最新指示冲突，以当前代码结构和用户指示为准，并在回复中说明差异，不机械照抄。
