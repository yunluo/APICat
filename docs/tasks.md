# 代码审查任务清单（提交 9f19b61）

> 来源：对提交 `9f19b61`（响应字段提取、Runner 预设/报告、文件上传、Cookie 管理器）的代码审查。
> 状态：以下 P1/P2/P3 项均已在 v0.1.85（提交 `8773333`）修复。

## 项目进度（2027-01-02，提交 `7d2cd84`）

- ✅ 已完成 **流式响应正文增量渲染**
  - 非 `text/event-stream` 响应在下载过程中按 8KB / 100ms 批量把正文派发到界面，Response 标签以带行号等宽文本实时显示；完成后由高亮/折叠的最终响应替换。
  - 实现：`crates/apicat-core/src/http.rs`（`StreamSinks`、`read_response_body`、`emit_growth`，多字节字符跨块等完整后再派发）、`crates/apicat-core/src/runner.rs`（`RunOptions.on_body`）、`crates/apicat-core/tests/runner.rs`（本地流式服务测试）、`crates/apicat-gui/src/send.rs`（`SendMessage::Chunk`）、`crates/apicat-gui/src/main.rs`（每个标签保留最新 2000 行、单行 16KB，并记总数）、`crates/apicat-gui/src/response.rs`（实时预览与截断提示）。
  - 剩余：实时预览不高亮、不折叠、无格式选择器；SSE 仍沿用事件列表。

- ✅ 已完成 **Generate Code 对齐 httpsnippet 39 个目标**
  - 下拉列表按官方 `targets.js` 输出 39 个 target/client，Shell-curl 置顶，名称改为官方 `title-client` 命名；每个目标按已解析请求渲染（环境/变量/查询表/认证头，文本、表单、multipart、二进制正文），multipart 自行生成 boundary；GUI 下拉与高亮自动跟随 `Target::ALL`。
  - 实现：`crates/apicat-core/src/codegen.rs`（`Target` 39 项、`label`、`highlight_kind` 与各语言渲染器）、`crates/apicat-core` 测试（JSON/表单/multipart/二进制与列表唯一性）、`crates/apicat-gui/src/dialogs.rs`（读取 `Target::ALL`，无需改结构）。
  - 剩余：各语言按常用库 API 手写生成，不是直接调用 httpsnippet。

- ✅ 已完成 **Python 生成代码改用 urllib.request**
  - `Python-python3` 目标改为标准库 `urllib.request`（`Request` + `urlopen`，异常走 `urllib.error.URLError`）；文本/表单/multipart 正文以 `encode("utf-8")` 传入 `data=`，二进制直接读取文件；multipart 使用自带 boundary 的 Content-Type。
  - 实现：`crates/apicat-core/src/codegen.rs` 的 `python_python3`。

- 已同步文档：`docs/feature-parity.md`/`.zh-CN.md`、`docs/ui-parity.md`/`.zh-CN.md`、`docs/consistency.md`/`.zh-CN.md`、`README.md`/`README.zh-CN.md`。
- 已验证：`cargo fmt --all`、`cargo build`（零警告）、`cargo test --workspace` 全部通过；实跑应用验证了流式正文边收边显示（httpbin `/drip`）与生成代码列表/代码渲染。

## P1

- ✅ 已完成 **P1-1 Cookie 主机匹配把端口当作域名**
  - `bru.cookies` 在 `localhost:8080` 等带端口 URL 上匹配失败，并生成非法 `Domain=localhost:8080`。
  - 修复：`crates/apicat-core/src/script.rs` 中 `cookieHostName` 剥离端口（兼容 IPv6 `[::1]`）。

- ✅ 已完成 **P1-2 后置脚本/测试看不到当前响应设置的 Cookie**
  - `Set-Cookie` 由 HTTP 层写入后 `script_globals.cookies` 未刷新，仅脚本自行修改 Cookie 时才刷新。
  - 修复：`crates/apicat-core/src/runner.rs` 在响应落地后按 `store_cookies` 刷新脚本 Cookie 视图。

- ✅ 已完成 **P1-3 响应字段插入行产生中间空行且写错标签**
  - “Add assertion / Extract variable” 追加在表格尾部空白占位行之后，导致占位行变成中间行并被持久化；点击时写入 `self.active_tab` 而非打开面板时的原始标签。
  - 修复：`crates/apicat-gui/src/response_fields.rs` 将新行插入占位行之前，并记录 `tab` 绑定原始标签。

## P2

- ✅ 已完成 **P2-4 生成的 XPath 丢失 XML 命名空间**
  - 仅输出本地名，未处理前缀绑定与默认 `xmlns`，带命名空间的响应字段无法被 `res.xpath(...)` 求值。
  - 修复：`crates/apicat-core/src/filter.rs` 与 `crates/apicat-core/src/response_fields.rs` 解析文档命名空间，默认命名空间生成 `d0`、`d1`… 前缀。

- ✅ 已完成 **P2-5 Cookie 管理器编辑丢失属性**
  - 编辑已有 Cookie 时丢失 `expires`/`sameSite`，并把 host-only Cookie 转成后缀/域 Cookie。
  - 修复：`crates/apicat-gui/src/cookie_ui.rs` 草稿保留 `host_only`、`expires`、`same_site`，保存时原样回写。

- ✅ 已完成 **P2-6 `bru.cookies` 匹配与 expires 语义不完整**
  - URL 匹配忽略 `Secure`；`expires` 返回 Unix 秒/null 而非 `Date`/`'Infinity'`；缺少 host-only 匹配。
  - 修复：`crates/apicat-core/src/script.rs` 增加可信源判断（https/wss/file 或 loopback）、host-only 精确匹配、过期过滤，并按官方返回 `Date`/`'Infinity'`。

- ✅ 已完成 **P2-7 负 `maxAge` 被静默忽略**
  - 负数 `Max-Age` 未写入导致保存为会话 Cookie，而不是立即过期/删除。
  - 修复：`crates/apicat-core/src/cookies.rs` 写入负/零 `Max-Age`，解析后对已过期 Cookie 执行删除。

- ✅ 已完成 **P2-8 Runner 环境恢复错误**
  - 恢复上次配置时使用 `unwrap_or(self.env_index)`，上次保存为“无环境”或环境已删除时错误回退到工具栏当前环境。
  - 修复：`crates/apicat-gui/src/runner.rs` 有保存记录时恢复为无环境（0），仅无记录时回退当前环境。

- ✅ 已完成 **P2-9 Runner 预设/配置错误被吞掉**
  - 预设保存/删除失败仍提示成功（`let _ = ...save()`）；`RunnerConfigs::load()` 遇到损坏文件静默回退默认值。
  - 修复：`crates/apicat-gui/src/runner.rs`、`crates/apicat-gui/src/main.rs`、`crates/apicat-core/src/runner_configs.rs` 改为返回/展示错误，并新增 `load_checked`。

- ✅ 已完成 **P2-10 runner_configs 文档注释与实现不符**
  - 注释称移动集合后预设仍可用，实际匹配使用绝对集合路径。
  - 修复：`crates/apicat-core/src/runner_configs.rs` 更正模块文档，说明移动/重命名后从新配置开始。

- ✅ 已完成 **P2-11 缺少运行报告相关 i18n 键**
  - `"Run report saved to {path}"`、`"Could not save run report: {error}"` 未翻译。
  - 修复：`crates/apicat-gui/src/i18n.rs` 同步补充 `hans` 与 `hant` 条目（并补齐预设加载/保存错误键）。

- ✅ 已完成 **P2-12 Runner 预设工具栏行可能溢出**
  - 在 512px 对话框中预设按钮、名称输入框与按钮并排可能挤出。
  - 修复：`crates/apicat-gui/src/runner.rs` 预设名称截断、按钮固定 150px、输入框自适应填充。

## P3

- ✅ 已完成 **P3-13 `apply_changes` 遇错中止导致部分修改丢失**
  - 首个 Cookie 变更失败即返回，之前已应用的修改不会保存。
  - 修复：`crates/apicat-core/src/cookies.rs` 收集错误并继续处理，保存有效修改后汇总返回错误。

- ✅ 已完成 **P3-14 响应字段面板状态管理问题**
  - 面板状态未绑定标签；搜索过滤后仍可能保留不可见的选中项；关闭后未清理状态（最多 2000 条字段）。
  - 修复：`crates/apicat-gui/src/response_fields.rs` 记录 `tab`、搜索后自动切到首个可见匹配、对话框关闭时清空状态。

- ✅ 已完成 **P3-15 含 `]` 的 JSON 键生成不可解析路径**
  - 键名包含 `]` 时生成的 `res.body.[...]` 路径无法被 `split_json_path` 正确拆段。
  - 修复：`crates/apicat-core/src/response_fields.rs` 对含 `]`/`[`/引号/反斜杠的键生成带引号转义的方括号段；`crates/apicat-core/src/vars.rs` 支持引号与转义解析。
