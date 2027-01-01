# 界面一致性对照（官方 v4.4.0 vs APICat）

[English](ui-parity.md) | **简体中文**

对照方式：并排启动官方可执行版（`D:\GreenSoftware\bruno\Bruno.exe`，Electron）与 `dist\APICat.exe`（打开 `examples/demo-collection`），PrintWindow 截图比对；组件清单取自官方源码 `packages/bruno-app/src/components`。截图存于 `%TEMP%\opencode\ui-compare\`。

## 总体架构差异（最大差距）

| | 官方 | APICat |
|---|---|---|
| 顶层模型 | **工作区优先**：My Workspace → Overview / Environments 工作区标签，集合挂在工作区下 | **集合优先**：一次激活一个集合；标题栏集合菜单可打开/新建并切换最近集合，尚无工作区分组 |
| 侧栏分区 | Collections 树 + **API Specs** + **Mock Servers**，底部 设置/帮助/通知/Ultimate 图标 | 集合 新建/打开/导入 + 搜索 + 请求树 + 底部环境选择器 |
| 状态栏 | 全局 Search、Cookies、Dev Tools、版本 | 左侧：环境、变量/运行器/Git 工具、状态文字；右侧：请求数、版本；布局切换移至标题栏（官方位置），缩放移至偏好设置 → Display |
| 空状态 | 居中图标 + 主行动按钮（Create Environment / Import Environment 等） | 纯文字提示 |

## 逐页面差距清单

| # | 页面/区域 | 官方 | APICat | 差距 | 优先级 |
|---|---|---|---|---|---|
| 1 | 请求标签条 | 标签适配宽度，无截断 | ✅ 已修复：标签条装入横向滚动容器（`scrollable_tabs`），窄窗口可滚动查看，请求/响应/集合设置标签均适用 | 已解决 | 高 |
| 2 | 全局搜索 | GlobalSearchModal：跨集合搜内容（URL/头/体） | ✅ 已实现：`Ctrl+K` / 侧栏搜索按钮打开弹窗，跨请求搜名称/URL/查询参数/头/体/变量/文档，点击结果打开请求 | 已解决（集合名/路径匹配未做） | 高 |
| 3 | 集合 Overview | 集合信息（Location/Version/请求数/环境数）+ Docs 并排 | ✅ 已实现核心：设置 Overview 显示名称、位置（可复制路径）、元数据（Format/Version/Type）、请求/文件夹/环境统计与 Docs 预览/编辑块；集合标签采用官方 Overview/Headers/Vars/Auth/Script/Tests/Settings（无独立 Docs 标签） | 基本对齐（Docs 位于元数据下方，非并排） | 中 |
| 4 | 环境管理 | 工作区 Environments 标签：创建/导入/.env 文件区 | ✅ 已实现核心：环境编辑器采用官方 "Environments" / "Create environment" / "No environments" / ".env Files" / "No .env files" 文案；支持新建/重命名/删除 + 变量/密钥编辑；`.env` 文件区列出并可创建集合根 `.env*` 文件 | 基本对齐（无环境导入/搜索/导出） | 中 |
| 5 | 响应示例 | ResponseExample（2.0，examples 段） | ✅ 已实现：响应区书签保存请求/响应对（`.bru` 的 `example {}` 块 / YAML 的 `examples:` 数组）；侧栏请求行带展开箭头与示例子行（点击打开该请求的 Examples 标签），可 Try 与删除 | 基本对齐（已补侧栏子行；无独立示例编辑标签与示例行菜单） | 中 |
| 6 | 响应体呈现 | CodeMirror 高亮 + 折行控制 + 预览 | ✅ 已实现核心：JSON/XML/HTML/JavaScript 高亮 + 官方 7 种格式切换（JSON/HTML/XML/JavaScript/Raw/Hex/Base64，移除 YAML）+ JSON/XML 折叠；按需求仅保留源码视图（渲染预览已移除） | 基本对齐（无 HTML 渲染/预览） | 中 |
| 7 | 表格批量编辑 | BulkEditor（粘贴多行/Excel） | ✅ 已实现：Params/Headers 纯文本 Bulk Edit（每行一个 `name:value`，`//` 禁用该行） | 已解决 | 中 |
| 8 | Cookies 入口 | 状态栏 Cookies 弹窗（全局） | 集合设置 → Settings 查看/清除；无响应区 Cookies 标签，无状态栏快捷入口 | 状态栏 Cookies 弹窗（集合设置里已有功能） | 低 |
| 9 | 变量提示 | SetAsVariable 菜单、VariableScopeIcon | ✅ 已实现：Params/Headers 行内 `{{}}` 按钮设为变量（范围下拉 / 可选密钥 / 自动替换为 `{{name}}`）；变量侧栏「请求中使用的变量」可一键设为变量 | 已解决（整格值，无编辑器选区右键菜单） | 低 |
| 10 | 分享/迁移 | ShareCollection、MigrateCollectionToYml | 无 | 导出/分享 | 低 |
| 11 | 安全设置 | SecuritySettings（集合级） | 无 | 安全设置页 | 低 |
| 12 | Git 面板 | Git 组件（内嵌 Git 视图） | ✅ 已实现：变更文件、逐文件暂存/撤销/丢弃（丢弃需确认）、增删行着色 diff、fetch/pull/push、冲突提示、忙碌提示；按需求不做分支管理 | 已解决（冲突仅提示，手工解决） | 中 |
| 13 | 工作区 | WorkspaceHome/Sidebar/ManageWorkspace | 🟡 最近集合切换已实现；无工作区分组/重命名/删除 | 工作区模型与存储管理 | 低/中 |
| 14 | API Specs | ApiSpecPanel/Tab（OpenAPI 管理） | 无 | P9/大 |
| 15 | Mock Servers | MockServer 组件 | 无 | P9/大 |
| 16 | AI 请求 | AiChatSidebar/AIAssist | 无 | P9/大（需 API key） |
| 17 | App 预览标签 | AppWebviewPane（webview 渲染） | 省略（无 App 标签 / Enable App 开关） | P9/大 |
| 18 | 编辑器 | CodeMirror：高亮/补全/折叠/查找 | ✅ 已实现核心：自绘代码编辑器（语法高亮、行号、软折行、光标/选区/点击精确对齐、`Ctrl+F` 悬浮查找条、撤销重做、双击选词/三击选行） | 基本对齐（无补全、编辑区无折叠） | 中 |

## 请求编辑器 / 偏好设置对齐检查（2027-01-01）

对照官方 `RequestPane/{Settings,RequestHeaders,Auth/OAuth2,Auth/OAuth1,WSRequestPane,WSSettingsPane}` 与 `Preferences/General`。

| 区域 | 官方 | APICat | 差距 |
|---|---|---|---|
| 请求 Settings 标签 | Tags、URL Encoding、Automatically Follow Redirects、Forward Authorization on Redirect、Enable App、Max Redirects、Timeout (ms)（带继承/覆盖控件） | 官方文案/顺序 + 开关控件；Max Redirects 留空=0；Timeout 带 Override/Inherit 按钮（继承偏好设置超时；显式 0 不超时）；WebSocket Settings 仅显示 Timeout/Keep Alive Interval；Enable App 随 App 预览省略 | App 预览不在范围 |
| 请求 Headers 标签 | Show/Hide Additional Headers (N)、Inherited & Runtime Headers 区（集合/文件夹来源行与默认头）、Request Headers 区、默认头复选框写 omitHeaders、继承行只读、跳转来源链接、展开状态持久化 | Show/Hide Additional Headers (N) 与 Bulk Edit 位于同一底栏；继承/集合文件夹行、Bruno/Axios 默认头（UA/Accept/Accept-Encoding/Connection/Host 与 HTTP/2 说明）及 omitHeaders 开关；继承行与不可省略行复选框禁用；两区可折叠 | 无跳转来源链接、展开状态每次打开重置 |
| OAuth 2.0 面板 | Grant Type 下授权类型选择（Password / Authorization Code / Implicit / Client Credentials）、Configuration/Token/Advanced Settings/Settings 分区、各授权字段、Callback URL/State/PKCE、Token Source/Token ID/Add token to/前缀或查询键、Refresh Token URL、Auto fetch/Auto refresh、Additional Parameters 三页表格（Key/Value/Send In/启用/删除）、令牌查看与运行按钮 | 官方分区标题与 140px 左标签/右输入行；官方文案（Access Token URL、Client Secret、URL Query Key、Add Token to、Auto fetch token），auto fetch 默认不勾选（implicit 默认勾选），Refresh Token URL 为空时禁用 auto refresh；Additional Parameters 页签与行编辑；首次切换写入官方默认值 | 无令牌查看/Get Access Token/Refresh Token/Clear Cache 按钮与系统浏览器设置；授权码/隐式交互流程未执行 |
| OAuth 1.0 面板 | Configuration/Signature/Advanced 分区、Consumer Key/Secret（RSA 时隐藏 Secret）、Token/Token Secret、签名算法含 RSA-*、私钥文本或上传文件、Add Params To、Include Body Hash、Advanced（Callback URL/Verifier/Timestamp/Nonce/Version/Realm） | Configuration/Signature/Advanced 分区与官方文案/顺序、RSA-SHA1/256/512 选项、RSA 隐藏 Consumer Secret、私钥多行输入并提示 `@file(path)`、hash/placement/callback/verifier/timestamp/nonce/version/realm | 私钥用 `@file(path)` 输入代替官方 Upload File 按钮；Advanced 不可折叠 |
| WebSocket Auth / Settings | Auth 菜单 Basic/Bearer/API Key/OAuth2/Inherit/None 与 "OAuth 2 not yet supported …" 提示；Timeout、Keep Alive Interval（毫秒，0=关）与说明；超时回退偏好设置 | 相同模式列表/顺序与提示，Timeout 继承显示偏好设置值，Keep Alive Interval 文案与说明、`0 (zero) = off`；Settings 标签无 Tags/说明 | 后端不获取 OAuth2 令牌（与提示一致） |
| 偏好设置 General | 分组 General Settings / Requests / Certificates / Cookies & Authorization / Auto Save / Response / Default Location；HTTP Version Beta、Request Timeout (ms)、SSL/TLS Certificate Verification、Store/Send Cookies、Enable Auto Save + Auto Save Delay (ms)、自定义 CA、Max Preview Size、Default Location | General Settings / Requests / Certificates / Cookies & Authorization / Auto Save 采用官方分组与文案（HTTP Version Beta、Request Timeout (ms)、SSL/TLS Certificate Verification 开关、Store/Send Cookies 开关、Enable Auto Save + Auto Save Delay (ms)）；APICat 语言/启动/历史项位于下方 Application | 仍为对话框 + 横向标签而非官方 Preferences 编辑标签/竖向侧栏；缺 Proxy/Client Certificates/AI/Cache/Support/Beta 标签及自定义 CA、保留默认 CA、OAuth2 系统浏览器、Max Preview Size、Default Location |

## 界面源码对齐（2027-01-01 第二轮）

在第一轮对齐之后，直接对照官方源码组件（`HttpRequestPane`、`WSRequestPane`、`ResponsePane`、`QueryResult`、`TestResults`、`RequestHeaders`、`Auth/*`、`RequestTabs`、`CollectionSettings`、`FolderSettings`、`Preferences`、`Sidebar`、`Environments`、`VariablesSidebar`、`RunnerResults`）逐项复核并修复。

| 区域 | 本轮对齐 | 剩余差距 |
|---|---|---|
| 请求页签 | HTTP 官方顺序 Params/Body/Headers/Auth/Vars/Script/Assert/Tests/Docs/Settings；WebSocket 顺序 Message/Headers/Auth/Settings/Docs；官方指示（计数/圆点，WS Message/Settings 无指示，继承认证参与 Auth 圆点）；默认页签按 `getDefaultRequestPaneTab`（设置了请求体且无启用参数时打开 Body，否则 Params）；Script 无 Pre Request 时默认 Post Response；移除 History 标签 | App 标签/Enable App 未做；Examples 标签仅在有示例时作为 APICat 额外标签保留（官方为 ResponseExample 编辑器；此处侧栏子行点击打开 Examples 标签）；脚本/测试错误圆点状态未提供 |
| URL 栏与请求体 | 官方 HTTP/WS 占位符、Save 仅在有未保存更改时可用、Generate Code 空 URL 提示 "URL is required"；方法列表官方顺序并补 CONNECT 及 "+ Add Custom" 自定义方法输入（自动大写、Enter/失焦提交、Esc 取消）；对齐官方 QueryUrl/WsQueryUrl 外框（`pt-3 pb-4 px-4` 外层、带边框 URL 输入组、无箭头且随方法色着色悬停的方法选择器、图标操作、纯文本 Send 按钮）；支持 cURL 粘贴导入与 URL 去空白；Body 模式选择器强调色标签/14px 箭头，菜单 Form/Raw/Other 分组、Prettify；Params/Headers/Vars/Assert/Path/表单采用官方网格表格（表头底色、35px 行高、网格线、无边框输入、复选框/删除列宽、文字链接式 Bulk Edit/Key-Value Edit）；File/Binary 采用 File/Content-Type/Selected 单选/Description + Add File；Path 名称只读并采用官方帮助文案；Post Response Vars 列表头/占位改为 Expr；断言运算符改为官方平铺顺序、equals/notEquals 文案、一元运算符禁用操作数 | multipart 上传按钮/文件 chips 仍缺；表格列宽拖拽调整、行拖拽排序与列宽持久化未做；移除旧的断言分组菜单以对齐官方平铺下拉 |
| 认证编辑 | 模式菜单官方顺序与文案（AWS Sig v4、NTLM Auth、WSSE Auth；触发器 AWS Sig V4 / WSSE Auth / NTLM）；API Key 使用 Add To + Header/Query Param；No Auth 为纯文案；OAuth2 官方分区、140px 左标签/右输入、字段大小写、auto fetch/refresh 默认值与禁用规则；OAuth1 分区/顺序/文案；EdgeGrid 顺序/文案/Advanced Settings；AWS 文案大小写 | OAuth2 令牌查看、Get Access Token/Refresh Token/Clear Cache、系统浏览器设置；Inherit 只读字段；OAuth1 Upload File 与可折叠 Advanced；OAuth2 交互式授权/PKCE 执行 |
| 响应区 | 标签 Response / Headers(+计数) / Timeline / Tests(+计数)，移除 Cookies/Events 标签（SSE 事件显示在 Response）；响应式标签栏包含格式选择、状态配色（1xx/2xx 绿，其余红）、12px 粗体非等宽状态文案、`Nms`/`N.NNs` 耗时与 `512B`/`1.00KB`+ 大小（官方 8px 间距）、官方顺序 Copy/Save/Download/Clear 操作及提示（窗格变窄时右侧控件折到第二行，对齐官方 ResponsiveTabs）；响应区采用主题底色、`px-4` 左右内边距、1rem 标签内容间距与 1rem 底部内边距；响应体铺满且无独立边框卡片；响应头采用官方圆角带边框网格表（表头行、网格线、奇数行斑马纹）；空态采用 150px 纸飞机图标、距顶部 20% 位置与左右两列快捷键；Response 标签下按行过滤输入框位于标签栏下方；保存示例对话框标题 Save Response as Example；Tests "No tests found" 与 Tests/Assertions 汇总和图标；格式列表移除 YAML；移除空响应占位文案；空 body/headers 不再显示自造占位；WebSocket 响应区沿用相同底色/内边距/间距外框 | Timeline 仍为简化摘要（无筛选 chips/事件卡片/子标签/Clear Timeline）；无响应布局切换/更多操作菜单；格式选择器缺官方格式图标/勾选标记与预览开关；响应过滤仍为按行而非 JSONPath/XPath；预览渲染按需求省略；大响应警告未做；发送中 Cancel 按需求省略 |
| WebSocket | 请求页官方标签顺序/指示、空态 "No WebSocket messages available"、Add Message/Delete/Prettify All 提示、Raw 分组下 JSON/XML/TEXT、图标式 Connect/Close Connection；官方 WsQueryUrl 外框（带边框 URL 输入组、WS 颜色标签、Save/Connect 图标、2px 连接状态条、纯文本 Send）以及和 HTTP 响应区一致的响应外框（底色、`px-4`、1rem 间距）；响应 Messages/Headers(+计数)/Timeline 标签、握手状态/耗时在标签行、Headers Name/Value + "No headers received"、"No messages yet."、移除一次性发送框 | 手风琴消息行/双击改名/行内悬停发送布局未对齐；响应日志展开/格式/复制未对齐；WS 状态文案简化为状态码；WS 响应 Headers/Timeline 表未改为网格样式 |
| 设置 / 框架 | 集合标签官方顺序 Overview/Headers/Vars/Auth/Script/Tests/Settings（Docs 移入 Overview；文件夹标签 Headers/Script/Test/Vars/Auth/Docs/Settings 默认 Headers，文件夹 Settings = Tags）；Headers/Vars 使用 Name/Value/Description 表格 + Bulk Edit；Script 子标签；请求标签右键官方文案/动作（New Request/Clone Request/Revert Changes/Close/Close Others/Close to the Left/Close to the Right/Close Saved/Close All）并移除 pin；侧栏头部官方 Search/Create collection/Open or Import/More 按钮且搜索框位于标题下方（自动聚焦、匹配计数、清空按钮），树排序与空态 "+ Add request" 菜单对齐官方，点击集合/文件夹行展开并打开设置、箭头折叠、请求示例子行、菜单官方文案；变量侧栏默认 Used in request、计数、官方分组标题、隐藏空分组；环境编辑器官方大小写/文案；运行器 Filter by 按钮与 Cancel Execution/Run Again | 官方 CollectionHeader、状态栏按钮（Search/Cookies/Dev Tools/Notifications/GitHub）、工作区模型、API Specs/Mock Servers 分区未做；标签预览斜体/双击固定/中键关闭、拖拽排序、滚动箭头未做；集合/文件夹设置仍为对话框全局保存；偏好设置仍为对话框横向标签并缺官方标签/字段；环境导入/搜索/导出/行操作、变量行内定义/复制/对象展开/跳转未对齐；运行器请求选择面板/响应预览未对齐；侧栏 More 菜单排序/全部关闭/终端/全部保存未对齐；树拖拽悬停指示、多选批量操作与示例行菜单/编辑器未对齐 |

## 界面实测修复（2027-01-01）

在运行中的应用上按区域逐项实测（请求、响应、环境、搜索、运行器、偏好设置、快捷键、菜单）发现并修复：

- 标签页：菜单 Close 静默保存未保存更改后再关闭（标签 × 与 Ctrl+W 仍弹出保存/放弃确认，对齐官方 `RequestTabMenu` / `useKeybinding`）；Close Others / Close to the Left / Close to the Right / Close All 逐个提示所有未保存标签，点取消或按 Esc 会中止剩余关闭并保留其余标签；从环境编辑器或运行器页点击此前处于激活状态的请求标签可切回该请求，且主区域被环境/运行器占用时请求标签不再显示激活态。
- 请求编辑：只在末尾多出空白占位行的查询表不再被当作改动（打开 GET 请求不再标脏，也不会丢掉 URL 里的查询串）；重命名请求同步更新已打开标签与编辑器的名称。
- 环境编辑器：保存时忽略末尾空白占位行；删除环境前弹出确认对话框；`.env` 展开/折叠提示改为 Collapse/Expand；Name/Value/Content-Type/Auto 等界面文案走 `tr()`。
- 全局搜索：输入时立即基于当前查询刷新结果列表。
- 变量侧栏：宽度调整作用于右侧停靠栏（不再把左侧集合栏撑宽）。
- 断言与脚本：断言右值为带引号字符串时按官方求值器去掉引号并作为字符串比较（`eq "42"` 匹配字符串 `"42"`，未加引号的 `eq 42` 不匹配）；脚本 `req.setHeader` 收到 undefined/null 时忽略该头、其余值转文本后写回；示例集合脚本改用官方 `bru.getEnvVar`，字符串断言使用带引号写法。
- 仍存差距：批量关闭未做官方 `SaveRequestsModal` 列表式确认（此处为逐个标签提示）；关闭临时标签会直接丢弃临时文件（官方会先确认，保存关闭时走保存到集合对话框）。

## 左侧树型结构检查（2027-01-01）

对照官方 `Sidebar/Collections`、`flattenSidebarTree.js`、`search.js` 与挂载树构建器的排序，检查 `crates/apicat-gui/src/sidebar.rs` 与 `crates/apicat-core/src/collection.rs` 并修复：

- 排序：文件夹使用官方 `sortByNameThenSequence` 的按名称再按 seq 槽位算法；请求按 seq 排序，缺失按 1 处理。
- 搜索：搜索框位于标题下方，打开自动聚焦，占位符 "Search requests..."，带清空按钮与实时 `1 match`/`N matches` 计数；只匹配请求名称与 URL（文件夹仅通过命中后代请求显示，绝不因自身名称命中），高亮请求名称的命中部分；无命中时隐藏集合；搜索期文件夹/集合折叠状态独立于持久化折叠状态，查询变化或清空时重置。
- 行与展开：点击折叠的集合/文件夹行会展开（集合同时打开设置，文件夹打开文件夹设置）；打开请求或点击标签（包括当前活动标签）会展开祖先文件夹；集合根行增加悬浮 `⋮` 菜单；空集合与展开的空文件夹显示官方 "+ Add request" 菜单（HTTP/WebSocket；GraphQL/gRPC 按需求不做），创建并打开 `Untitled`/`UntitledN`。
- 示例：带示例的请求显示展开箭头（默认折叠，搜索时自动显示）与缩进的示例子行（书签图标）；点击子行打开该请求的 Examples 面板。
- 外观：侧栏底色对齐官方浅色 mantle / 深色 base；悬停与活动行改用官方中性表面色而非强调色染色；请求方法列最小宽度 34px、条目行补 3px 缩进偏移；侧栏可调宽度范围对齐官方 220–600px。
- 验证：单元测试覆盖文件夹/请求排序、搜索匹配/计数/高亮切分与 Untitled 命名；在运行中的应用实测搜索与重置、空态 CTA 创建、文件夹/集合点击展开、活动标签自动展开、示例展开与打开 Examples 面板。
- 仍存差距：多选与批量操作（feature-parity 已标 ❌）、拖拽悬停上/下/内部指示、示例行 Rename/Clone/Generate Code/Delete 菜单与独立 ResponseExample 编辑器、预览标签双击固定；侧栏持久化状态下文件夹默认展开，未改为官方默认折叠。

## 右侧地址栏与请求/响应区检查（2027-01-01）

对照官方 `RequestTabPanel`、`QueryUrl`、`HttpMethodSelector`、`SendButton`、`HttpRequestPane`、`RequestHeaders`、`QueryParams`、`RequestBodyMode`、`EditableTable`、`ResponsePane`、`QueryResult` 与 `ResponseHeaders`，检查 `crates/apicat-gui/src/{request,response,ws,main,tabs}.rs` 并修复：

- 布局外框：地址栏采用官方 `pt-3 pb-4 px-4` 外层，32px 带边框 URL 输入组（6px 圆角）与右侧 8px 间距、同高 32px 的纯文本 `Send` 按钮（最小宽度 66px）；请求区和响应区采用官方底色、`px-4` 左右内边距、标签下 1rem 间距与底部 1rem 内边距；分栏最小尺寸为左侧 350px / 右侧 490px、上下各 150px，默认值 505px / 380px。
- 响应区宽度问题：响应区不再在首帧用可能回退到窗口宽度的 `available_width()` 预留标签栏宽度（此前会把地址栏 Send 按钮、响应空态与右侧控件挤出窗口）；改为按窗口布局（窗口 − 侧栏 − 分隔条 − 分栏宽度）计算后传入 `response_panel`。
- 地址栏：方法配色对齐官方浅/深色（GET/POST/PUT/PATCH/DELETE/OPTIONS/HEAD/WS）；方法选择器隐藏下拉箭头、悬停按方法色着色，并新增 "+ Add Custom" 行内输入（输入时自动大写，Enter 提交空值回退 GET，失焦提交大写或恢复原方法，Esc 取消）；URL 输入在带边框输入组内无边框显示，编辑时去除首尾空白，并支持粘贴 `curl ...` 命令原地导入 URL/方法/请求头/请求体/认证且状态栏给出成功/错误反馈；WebSocket 地址栏使用同一带边框外框，含 WS 标签、Save/Connect 图标、连接中 2px 状态条与纯文本 Send 按钮。
- 请求区：Params/Vars 分区标题改为 11px 弱化文字与 12px 间距，并移除把后续分区推到窗口底部的 spacer；表格采用官方 EditableTable 网格样式（圆角带边框容器、表头底色、35px 行高、1px 网格线、无边框输入且整格可点击聚焦、25px 复选框列、57px 删除列、占位空白行、右对齐文字链接 Bulk Edit）；移除 Assertions 标题以对齐官方纯表格；Body 模式选择器改为强调色标签与 14px 弱化箭头且无边框。
- 响应区：响应体铺满底色且移除边框卡片；Headers 标签改为官方圆角带边框 Name/Value 网格表（4px/8px 内边距与奇数行斑马纹）；状态文案改为 12px 粗体非等宽，与耗时/大小保持 8px 间距；静态空态改为 surface2 色调的 150px 纸飞机图标、距顶部 20% 与左右等分快捷键列；WebSocket 响应区沿用相同底色/内边距/间距外框。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）与 `cargo test --workspace`；在运行中的应用上以浅色与深色主题实测 HTTP 地址栏、方法菜单及 "+ Add Custom" 的 Enter/Esc、cURL 粘贴、Params/Headers/Assert/Vars 表格、真实响应的正文与响应头、WebSocket 地址栏/响应外框。
- 仍存差距：multipart 文件选择器/chips；表格列宽拖拽调整、行拖拽排序与列宽持久化；响应格式选择器缺官方格式图标/勾选标记与预览开关（预览按需求省略）；响应过滤仍为按行而非 JSONPath/XPath；自定义方法输入文字使用前景色而非方法色（CPUI 文本输入不支持单独文字颜色）；WS 响应 Headers/Timeline 表尚未改为网格样式。

## 底部状态栏检查（2027-01-01）

对照官方 `StatusBar` 与 `AppTitleBar`，检查 `crates/apicat-gui/src/chrome.rs` 并修复：

- 从状态栏移除 `− 100% +` 界面缩放控件；界面缩放仍保留在偏好设置 → Display（80%–150%），状态栏不再重复。
- 请求/响应布局切换按钮移至标题栏动作区（对齐官方 `AppTitleBar` 位置），位于历史按钮之后、窗口按钮之前，仍保存 `horizontal_layout`。
- 状态栏外框对齐官方 `StatusBar`：采用侧栏底色（浅色 mantle / 深色 base）、顶部 1px 细线、16px 左右内边距，版本号前加细分隔线；保留 32px 点击目标高度。
- 重新平衡左右两侧：左侧放置环境下拉、变量侧栏 / 运行器 / Git 按钮与临时状态文字；右侧仅保留请求计数、分隔线与版本号。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`；在运行中的应用上用浅色/深色主题检查标题栏布局切换与清理后的状态栏。
- 仍存差距：官方状态栏按钮（左侧 Preferences/Theme/Notifications/GitHub，右侧 Search/Cookies/Dev Tools）未实现；设置/主题/历史仍在标题栏，全局搜索在侧栏。

## 二级界面对话框间距检查（2027-01-01）

对照官方 `ui/Modal`（内容区 `px-4 py-4`、底栏 `p-4`、NewRequest 底栏 `mt-8`）、`Sidebar/NewRequest`、`Preferences/SettingsLayout` 与 `Preferences/{General,Display,Keybindings}`，检查 `crates/apicat-gui/src/{dialogs,runner,git_panel,env_editor}.rs` 并修复：

- 弹窗节奏：各对话框底栏（设置、偏好、新建请求/文件夹/集合、URL 导入、生成代码、重命名/删除、关闭标签、保存示例/临时请求、设为变量、输入提示、全局环境、运行器配置、Git 关闭/丢弃、环境重命名/删除）现在保留官方的内容到底栏 32px 间距（对话框 16px 间距 + 16px 上外边距），Cancel/Close 按钮改用官方 ghost 样式，不再带边框 outline。
- 新建请求 / 新建文件夹：移除固定的 240px 最小高度预留（此前在 HTTP/WebSocket 模式下会于底栏上方留下大块空白），对话框随字段高度自然收缩。URL 字段改为单个 32px 带边框控件，方法选择器与无边框 URL 输入之间用 1px 分隔线连接（对齐官方 `NewRequest`），Options 改为带箭头的文字链接，底栏为右对齐的 32px Cancel/Create 按钮。
- 偏好设置：General 改用官方 `SettingsGroup`/`SettingsField` 节奏——13px 粗体分组标题、标签下方 2px 的 11px 提示、控件距标签 6px、字段间距 8px、标题到内容 12px、下拉/数字输入最大 224px，Beta 紧跟 HTTP Version 标签，提示位于控件上方而非下方；General 内容在固定高度的内部滚动区（默认窗口高度下 600px）滚动，标签栏与 Close 底栏保持可见。Display 使用相同的 Layout/Font/Zoom 分组与字段。Keybindings 行压缩为带分组间隔的固定高度滚动列表，Reset all 与 Close 保持可见。
- 集合设置：Overview 文档预览高度改为 150px，在底栏间距调整后整个对话框（含 Cancel/Save）仍能完整显示在窗口内。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`；在运行中的应用上检查了新建请求、偏好设置 General 与集合设置。
- 仍存差距：偏好设置仍为横向标签的对话框，而非官方带竖向图标栏的偏好设置页面；CPUI 对话框使用统一的 20px 面板内边距且标题位于面板内部，没有官方带底色的弹窗标题条；Themes/About 以及集合/文件夹设置其余标签仍保留较松的对话框间距。

## APICat 已有而官方没有/不同的点

- 请求页 **Examples** 标签：官方从侧栏子行打开独立 ResponseExample 编辑器；此处已有侧栏子行（点击打开请求内 Examples 标签），并仅在有示例时保留请求内列表标签。
- 请求 **History**：APICat 在标题栏与应用菜单保留历史弹窗；官方无请求内 History 标签（此处已移除）。
- 主题系统（JSON 主题文件、VS Code 配色导入）、三语界面：官方为英文 + 少量 i18n。
- Runner 批次取消：运行器有 Cancel Execution；单请求取消按钮已按需求移除。
- 响应过滤按行（APICat）vs 官方 JSONPath/XPath 过滤。

## 建议排期（下一批起）

1. 编辑器补全（CodeMirror 级别）
2. 冲突自动解决与 Git 凭据管理
3. 长期：工作区分组管理、Mock Server、AI、OpenAPI 同步、App 预览、Devtools
