# 界面一致性对照（官方 v4.4.0 vs APICat）

[English](ui-parity.md) | **简体中文**

对照方式：并排启动官方可执行版（`D:\GreenSoftware\bruno\Bruno.exe`，Electron）与 `dist\APICat.exe`（打开 `examples/demo-collection`），PrintWindow 截图比对；组件清单取自官方源码 `packages/bruno-app/src/components`。截图存于 `%TEMP%\opencode\ui-compare\`。

## 总体架构差异（最大差距）

| | 官方 | APICat |
|---|---|---|
| 顶层模型 | **工作区优先**：My Workspace → Overview / Environments 工作区标签，集合挂在工作区下 | **集合优先**：一次激活一个集合；标题栏集合菜单可打开/新建并切换最近集合，尚无工作区分组 |
| 侧栏分区 | Collections 树 + **API Specs** + **Mock Servers**，底部 设置/帮助/通知/Ultimate 图标 | 集合 新建/打开/导入 + 搜索 + 请求树 + 底部环境选择器 |
| 状态栏 | 全局 Search、Cookies、Dev Tools、版本 | 左侧：环境、变量/运行器按钮、状态文字；右侧：Git 按钮、请求数、版本；布局切换移至标题栏（官方位置），缩放移至偏好设置 → Display |
| 空状态 | 居中图标 + 主行动按钮（Create Environment / Import Environment 等） | 纯文字提示 |

## 逐页面差距清单

| # | 页面/区域 | 官方 | APICat | 差距 | 优先级 |
|---|---|---|---|---|---|
| 1 | 请求标签条 | 标签适配宽度，无截断 | ✅ 已修复：标签条装入横向滚动容器（`scrollable_tabs`），窄窗口可滚动查看，请求/响应/集合设置标签均适用 | 已解决 | 高 |
| 2 | 全局搜索 | GlobalSearchModal：跨集合搜内容（URL/头/体） | ✅ 已实现：`Ctrl+K` / 侧栏搜索按钮打开弹窗，跨请求搜名称/URL/查询参数/头/体/变量/文档，点击结果打开请求 | 已解决（集合名/路径匹配未做） | 高 |
| 3 | 集合 Overview | 集合信息（Location/Version/请求数/环境数）+ Docs 并排 | ✅ 已实现核心：设置 Overview 显示名称、位置（可复制路径）、元数据（Format/Version/Type）、请求/文件夹/环境统计与可视化 Docs 编辑器；集合标签采用官方 Overview/Headers/Vars/Auth/Script/Tests/Settings（无独立 Docs 标签） | 基本对齐（Docs 位于元数据下方，非并排） | 中 |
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
| 请求 Settings 标签 | Tags、URL Encoding、Automatically Follow Redirects、Forward Authorization on Redirect、Enable App、Max Redirects、Timeout (ms)（带继承/覆盖控件） | 600px 宽 FieldList（字段间距 16px、底部留白 24px）、11px 弱化说明、Tags 输入框（34px）位于 26px 带边框 chip 上方（标签图标 + 移除按钮）、12px 中等字重标签 + 11px 弱化提示、列间距 24px；开关行内对齐；Max Redirects 96×34px 输入框（留空 = 0）；Timeout 行内布局，继承时显示 96×34px 禁用输入框占位继承值，下方为 Override 链接 + 信息图标提示 / Inherit 链接提示，输入清空按 0 处理，Override 恢复继承值并聚焦输入框；WebSocket Settings 采用全宽两列网格（左侧标签 + Help 提示，右侧全宽输入）；Enable App 随 App 预览省略 | Enable App 开关（App 预览不在范围）；Tags 继承标签区域与校验错误、信息提示中的 Preferences 可点击跳转未实现 |
| 请求 Headers 标签 | Show/Hide Additional Headers (N)、Inherited & Runtime Headers 区（集合/文件夹来源行与默认头）、Request Headers 区、默认头复选框写 omitHeaders、继承行只读、跳转来源链接、展开状态持久化 | Show/Hide Additional Headers (N) 与 Bulk Edit 位于同一底栏；继承/集合文件夹行、Bruno/Axios 默认头（UA/Accept/Accept-Encoding/Connection/Host 与 HTTP/2 说明）及 omitHeaders 开关；继承行与不可省略行复选框禁用；两区可折叠 | 无跳转来源链接、展开状态每次打开重置 |
| OAuth 2.0 面板 | Grant Type 下授权类型选择（Password / Authorization Code / Implicit / Client Credentials）、Configuration/Token/Advanced Settings/Settings 分区、各授权字段、Callback URL/State/PKCE、Token Source/Token ID/Add token to/前缀或查询键、Refresh Token URL、Auto fetch/Auto refresh、Additional Parameters 三页表格（Key/Value/Send In/启用/删除）、令牌查看与运行按钮 | 带淡色图标框的分区标题（Grant Type / Configuration / Token / Advanced Settings / Settings / Advanced Options / Additional Parameters）与官方边距、紧凑强调色 Grant Type 选择器、各授权类型官方字段顺序、140px 标签 + 16px 间距、控件最宽 400px、State/PKCE/自动获取/自动刷新行与 Help 提示、紧凑布局/令牌来源选择器（官方显示文案与隐式默认值）、胶囊式附加参数页签与带边框网格表（保留空行，存在空行时禁用添加） | 无令牌查看/Get Access Token/Refresh Token/Clear Cache 按钮与系统浏览器设置；授权码/隐式交互流程与 PKCE 执行未支持；附加参数重新加载后按 Send In 分组 |
| OAuth 1.0 面板 | Configuration/Signature/Advanced 分区、Consumer Key/Secret（RSA 时隐藏 Secret）、Token/Token Secret、签名算法含 RSA-*、私钥文本或上传文件、Add Params To、Include Body Hash、Advanced（Callback URL/Verifier/Timestamp/Nonce/Version/Realm） | Configuration/Signature/Advanced 图标标题、140px 标签 + 最宽 400px 输入行与 16px 间距、紧凑签名方法/参数添加位置选择器、RSA 时隐藏 Consumer Secret、可折叠 Advanced（默认折叠）、Body 放置提示、私钥多行文本 + Upload File（原生文件对话框，保存为相对集合的 `@file(path)` 文件 chip，可清除）；规范化 `placement` / `callback_url` / `include_body_hash` 字段 | PEM 文本未默认掩码（CPUI 无掩码多行输入）；仍接受旧式 `@file(...)` 文本输入；未实现敏感字段警告 |
| WebSocket Auth / Settings | Auth 菜单 Basic/Bearer/API Key/OAuth2/Inherit/None 与 "OAuth 2 not yet supported …" 提示；Timeout、Keep Alive Interval（毫秒，0=关）与说明；超时回退偏好设置 | 相同模式列表/顺序与提示、紧凑强调色模式选择器、Inherit 显示来源行与只读字段（不支持的继承模式显示官方提示），未设置时 Timeout 继承偏好设置值，Keep Alive Interval 文案与说明、`0 (zero) = off`；Settings 标签采用全宽两列网格（16px 间距），左侧中等字重标签 + Help 提示，右侧全宽输入框，无 Tags/说明 | 后端不获取 OAuth2 令牌（与提示一致） |
| 偏好设置 General | 分组 General Settings / Requests / Certificates / Cookies & Authorization / Auto Save / Response / Default Location；HTTP Version Beta、Request Timeout (ms)、SSL/TLS Certificate Verification、Store/Send Cookies、Enable Auto Save + Auto Save Delay (ms)、自定义 CA、Max Preview Size、Default Location | General Settings / Requests / Certificates / Cookies & Authorization / Auto Save 采用官方分组与文案（HTTP Version Beta、Request Timeout (ms)、SSL/TLS Certificate Verification 开关、Store/Send Cookies 开关、Enable Auto Save + Auto Save Delay (ms)）；APICat 语言/启动/历史项位于下方 Application | 仍为对话框 + 横向标签而非官方 Preferences 编辑标签/竖向侧栏；缺 Proxy/Client Certificates/AI/Cache/Support/Beta 标签及自定义 CA、保留默认 CA、OAuth2 系统浏览器、Max Preview Size、Default Location |

## 界面源码对齐（2027-01-01 第二轮）

在第一轮对齐之后，直接对照官方源码组件（`HttpRequestPane`、`WSRequestPane`、`ResponsePane`、`QueryResult`、`TestResults`、`RequestHeaders`、`Auth/*`、`RequestTabs`、`CollectionSettings`、`FolderSettings`、`Preferences`、`Sidebar`、`Environments`、`VariablesSidebar`、`RunnerResults`）逐项复核并修复。

| 区域 | 本轮对齐 | 剩余差距 |
|---|---|---|
| 请求页签 | HTTP 官方顺序 Params/Body/Headers/Auth/Vars/Script/Assert/Tests/Docs/Settings；WebSocket 顺序 Message/Headers/Auth/Settings/Docs；官方指示（计数/圆点，WS Message/Settings 无指示，继承认证参与 Auth 圆点）；默认页签按 `getDefaultRequestPaneTab`（设置了请求体且无启用参数时打开 Body，否则 Params）；Script 无 Pre Request 时默认 Post Response；移除 History 标签 | App 标签/Enable App 未做；Examples 标签仅在有示例时作为 APICat 额外标签保留（官方为 ResponseExample 编辑器；此处侧栏子行点击打开 Examples 标签）；脚本/测试错误圆点状态未提供 |
| URL 栏与请求体 | 官方 HTTP/WS 占位符、Save 仅在有未保存更改时可用、Generate Code 空 URL 提示 "URL is required"；方法列表官方顺序并补 CONNECT 及 "+ Add Custom" 自定义方法输入（自动大写、Enter/失焦提交、Esc 取消）；对齐官方 QueryUrl/WsQueryUrl 外框（`pt-3 pb-4 px-4` 外层、带边框 URL 输入组、无箭头且随方法色着色悬停的方法选择器、图标操作、纯文本 Send 按钮）；支持 cURL 粘贴导入与 URL 去空白；Body 模式选择器强调色标签/14px 箭头，菜单 Form/Raw/Other 分组、Prettify；Params/Headers/Vars/Assert/Path/表单采用官方网格表格（表头底色、35px 行高、网格线、无边框输入、复选框/删除列宽、文字链接式 Bulk Edit/Key-Value Edit）；File/Binary 采用 File/Content-Type/Selected 单选/Description + Add File；Path 名称只读并采用官方帮助文案；Post Response Vars 列表头/占位改为 Expr；断言运算符改为官方平铺顺序、equals/notEquals 文案、一元运算符禁用操作数 | multipart 上传按钮/文件 chips 仍缺；表格列宽拖拽调整、行拖拽排序与列宽持久化未做；移除旧的断言分组菜单以对齐官方平铺下拉 |
| 认证编辑 | 模式菜单官方顺序与文案（AWS Sig v4、NTLM Auth、WSSE Auth；触发器 AWS Sig V4 / WSSE Auth / NTLM）；无说明句的紧凑强调色模式选择器；最宽 400px 输入框与紧凑下拉；API Key Add To + Header/Query Params/Query Param；No Auth 为纯文案；OAuth2 官方图标分区、140px 标签/16px 间距行、字段大小写、auto fetch/refresh 默认值与禁用规则、附加参数网格表；OAuth1 分区/顺序/文案、可折叠 Advanced、Upload File 文件 chip；EdgeGrid 顺序/文案/Advanced Settings/提示与 Base URL 请求回退；Inherit 来源行 + 只读字段与设置/复制链接；集合/文件夹认证说明与集合菜单不含 Inherit | OAuth2 令牌查看、Get Access Token/Refresh Token/Clear Cache、系统浏览器设置；OAuth2 交互式授权/PKCE 执行；OAuth1 掩码 PEM 输入；敏感字段警告 |
| 响应区 | 标签 Response / Headers(+计数) / Timeline / Tests(+计数)，移除 Cookies/Events 标签（SSE 事件显示在 Response）；响应式标签栏包含格式选择、状态配色（1xx/2xx 绿，其余红）、12px 粗体非等宽状态文案、`Nms`/`N.NNs` 耗时与 `512B`/`1.00KB`+ 大小（官方 8px 间距）、官方顺序 Copy/Save/Download/Clear 操作及提示（窗格变窄时右侧控件折到第二行，对齐官方 ResponsiveTabs）；响应区采用主题底色、`px-4` 左右内边距、1rem 标签内容间距与 1rem 底部内边距；响应体铺满且无独立边框卡片；请求发送期间保留上一响应与标签行且不显示 "发送中…" 文案，首个请求仅显示安静加载图标；响应头采用官方圆角带边框网格表（表头行、网格线、奇数行斑马纹）；空态采用 150px 纸飞机图标、距顶部 20% 位置与左右两列快捷键；响应体右下角悬浮过滤控件（默认折叠为漏斗图标，点击悬浮展开且不挤压正文，关闭清空过滤；JSON 响应使用 JSONPath，XML 响应使用 XPath）；保存示例对话框标题 Save Response as Example；Tests "No tests found" 与 Tests/Assertions 汇总和图标；格式列表移除 YAML；移除空响应占位文案；空 body/headers 不再显示自造占位；WebSocket 响应区沿用相同底色/内边距/间距外框 | Timeline 仍为简化摘要（无筛选 chips/事件卡片/子标签/Clear Timeline）；无响应布局切换/更多操作菜单；格式选择器缺官方格式图标/勾选标记与预览开关；预览渲染按需求省略；大响应警告未做；发送中 Cancel 按需求省略 |
| WebSocket | 请求页官方标签顺序/指示、空态 "No WebSocket messages available"、Add Message/Delete/Prettify All 提示、Raw 分组下 JSON/XML/TEXT、图标式 Connect/Close Connection；官方 WsQueryUrl 外框（带边框 URL 输入组、WS 颜色标签、Save/Connect 图标、2px 连接状态条、纯文本 Send）以及和 HTTP 响应区一致的响应外框（底色、`px-4`、1rem 间距）；响应 Messages/Headers(+计数)/Timeline 标签、握手状态/耗时在标签行、Headers Name/Value + "No headers received"、"No messages yet."、移除一次性发送框 | 手风琴消息行/双击改名/行内悬停发送布局未对齐；响应日志展开/格式/复制未对齐；WS 状态文案简化为状态码；WS 响应 Headers/Timeline 表未改为网格样式 |
| 设置 / 框架 | 集合标签官方顺序 Overview/Headers/Vars/Auth/Script/Tests/Settings（Docs 移入 Overview；文件夹标签 Headers/Script/Test/Vars/Auth/Docs/Settings 默认 Headers，文件夹 Settings = Tags）；Headers/Vars 使用 Name/Value/Description 表格 + Bulk Edit；Script 子标签；请求标签右键官方文案/动作（New Request/Clone Request/Revert Changes/Close/Close Others/Close to the Left/Close to the Right/Close Saved/Close All）并移除 pin；侧栏头部官方 Search/Create collection/Open or Import/More 按钮且搜索框位于标题下方（自动聚焦、匹配计数、清空按钮），树排序与空态 "+ Add request" 菜单对齐官方，点击集合/文件夹行展开并打开设置、箭头折叠、请求示例子行、菜单官方文案；变量侧栏默认 Used in request、计数、官方分组标题、隐藏空分组；环境编辑器官方大小写/文案；运行器 Filter by 按钮与 Cancel Execution/Run Again | 官方 CollectionHeader、状态栏按钮（Search/Cookies/Dev Tools/Notifications/GitHub）、工作区模型、API Specs/Mock Servers 分区未做；标签预览斜体/双击固定/中键关闭、拖拽排序、滚动箭头未做；集合/文件夹设置仍为对话框全局保存；偏好设置仍为对话框横向标签并缺官方标签/字段；环境导入/搜索/导出/行操作、变量行内定义/复制/对象展开/跳转未对齐；运行器选择面板用上下移按钮代替官方拖拽手柄、选中项不持久化；侧栏 More 菜单排序/全部关闭/终端/全部保存未对齐；树拖拽悬停指示、多选批量操作与示例行菜单/编辑器未对齐 |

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
- 请求区：Params/Vars 分区标题改为 11px 弱化文字与 12px 间距，并移除把后续分区推到窗口底部的 spacer；表格采用官方 EditableTable 网格样式（圆角带边框容器、表头底色、35px 行高、1px 网格线、无边框输入且整格可点击聚焦、25px 居中复选框列、57px 删除列、占位空白行、右对齐文字链接 Bulk Edit）；独立变量行和继承请求头行的首列勾选框也居中；移除 Assertions 标题以对齐官方纯表格；Body 模式选择器改为强调色标签与 14px 弱化箭头且无边框。
- 响应区：响应体铺满底色且移除边框卡片；Headers 标签改为官方圆角带边框 Name/Value 网格表（4px/8px 内边距与奇数行斑马纹）；状态文案改为 12px 粗体非等宽，与耗时/大小保持 8px 间距；静态空态改为 surface2 色调的 150px 纸飞机图标、距顶部 20% 与左右等分快捷键列；WebSocket 响应区沿用相同底色/内边距/间距外框。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）与 `cargo test --workspace`；在运行中的应用上以浅色与深色主题实测 HTTP 地址栏、方法菜单及 "+ Add Custom" 的 Enter/Esc、cURL 粘贴、Params/Headers/Assert/Vars 表格、真实响应的正文与响应头、WebSocket 地址栏/响应外框。
- 仍存差距：multipart 文件选择器/chips；表格列宽拖拽调整、行拖拽排序与列宽持久化；响应格式选择器缺官方格式图标/勾选标记与预览开关（预览按需求省略）；自定义方法输入文字使用前景色而非方法色（CPUI 文本输入不支持单独文字颜色）；WS 响应 Headers/Timeline 表尚未改为网格样式。

## 窗口边框检查（2027-01-01）

- Windows 下 CPUI 的无边框可调整窗口保留左、右、下三边的 DWM 强调色边框，但移除了顶部非客户区边框，导致顶边缺少颜色边框。
- 标题栏现在在窗口位于前台且未最大化时绘制 1px 顶边线，颜色取活动窗口的 DWM 强调色边框色（系统高亮强调色向其最亮通道的灰色混合 1/9，与 DWM 边框完全一致）；窗口失焦时隐藏，与系统边框行为一致。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）与 `cargo test --workspace`；运行应用实测浅色/深色主题：活动状态顶部边缘像素为 `#1883D7`，与左/右 DWM 边框相同；切换到其他窗口后顶部线条消失。单元测试覆盖强调色色调计算（`0x0078D7` → `0x1883D7`）。

## 底部状态栏检查（2027-01-01）

对照官方 `StatusBar` 与 `AppTitleBar`，检查 `crates/apicat-gui/src/chrome.rs` 并修复：

- 从状态栏移除 `− 100% +` 界面缩放控件；界面缩放仍保留在偏好设置 → Display（80%–150%），状态栏不再重复。
- 请求/响应布局切换按钮移至标题栏动作区（对齐官方 `AppTitleBar` 位置），位于历史按钮之后、窗口按钮之前，仍保存 `horizontal_layout`。
- 状态栏外框对齐官方 `StatusBar`：采用侧栏底色（浅色 mantle / 深色 base）、顶部 1px 细线、16px 左右内边距，版本号前加细分隔线；保留 32px 点击目标高度。
- 重新平衡左右两侧：左侧放置环境下拉、变量侧栏 / 运行器按钮与临时状态文字；右侧放置 Git 按钮、请求计数、分隔线与版本号。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`；在运行中的应用上用浅色/深色主题检查标题栏布局切换与清理后的状态栏。
- 仍存差距：官方状态栏按钮（左侧 Preferences/Theme/Notifications/GitHub，右侧 Search/Cookies/Dev Tools）未实现；设置/主题/历史仍在标题栏，全局搜索在侧栏。

## 二级界面对话框间距检查（2027-01-01）

对照官方 `ui/Modal`（内容区 `px-4 py-4`、底栏 `p-4`、NewRequest 底栏 `mt-8`）、`Sidebar/NewRequest`、`Preferences/SettingsLayout` 与 `Preferences/{General,Display,Keybindings}`，检查 `crates/apicat-gui/src/{dialogs,runner,git_panel,env_editor}.rs` 并修复：

- 弹窗节奏：各对话框底栏（设置、偏好、新建请求/文件夹/集合、URL 导入、生成代码、重命名/删除、关闭标签、保存示例/临时请求、设为变量、输入提示、全局环境、运行器配置、Git 关闭/丢弃、环境重命名/删除）现在保留官方的内容到底栏 32px 间距（对话框 16px 间距 + 16px 上外边距），Cancel/Close 按钮改用官方 ghost 样式，不再带边框 outline。
- 新建请求 / 新建文件夹：移除固定的 240px 最小高度预留（此前在 HTTP/WebSocket 模式下会于底栏上方留下大块空白），对话框随字段高度自然收缩。URL 字段改为单个 32px 带边框控件，方法选择器与无边框 URL 输入之间用 1px 分隔线连接（对齐官方 `NewRequest`），Options 改为带箭头的文字链接，底栏为右对齐的 32px Cancel/Create 按钮。
- 偏好设置：General 改用官方 `SettingsGroup`/`SettingsField` 节奏——13px 粗体分组标题、标签下方 2px 的 11px 提示、控件距标签 6px、字段间距 8px、标题到内容 12px、下拉/数字输入最大 224px，Beta 紧跟 HTTP Version 标签，提示位于控件上方而非下方；General 内容在固定高度的内部滚动区（默认窗口高度下 600px）滚动，标签栏与 Close 底栏保持可见。Display 使用相同的 Layout/Font/Zoom 分组与字段。Keybindings 行压缩为带分组间隔的固定高度滚动列表，Reset all 与 Close 保持可见。
- 集合设置：Overview 文档编辑器高度保持 150px，在底栏间距调整后整个对话框（含 Cancel/Save）仍能完整显示在窗口内。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`；在运行中的应用上检查了新建请求、偏好设置 General 与集合设置。
- 仍存差距：偏好设置仍为横向标签的对话框，而非官方带竖向图标栏的偏好设置页面；CPUI 对话框使用统一的 20px 面板内边距且标题位于面板内部，没有官方带底色的弹窗标题条；Themes/About 以及集合/文件夹设置其余标签仍保留较松的对话框间距。

## 请求 Settings 界面检查（2027-01-01）

对照官方 `RequestPane/Settings/{index,StyledWrapper}.js`、`RequestPane/Settings/Tags`、`TagList`、`WSSettingsPane`、`ui/patterns/{FieldList,FormField}`、`SettingsInput` 与 `InheritableSettingsInput`，检查 `crates/apicat-gui/src/request.rs`（`settings_tab`、`tags_editor`）并修复：

- HTTP Settings：改为单个最大 600px 的字段列表，采用官方 16px 字段间距与底部 24px 留白，保留 11px 弱化说明并将 Tags 置于首位。标签输入框在 chips 上方，chip 为 26px 带边框胶囊（标签图标、中等字重文案与移除按钮）。移除底部的 `spacer` 和旧长句说明，不再把 Timeout 推到面板最下方留出大块空白。
- 字段布局：标签统一 12px 中等字重、下方 2px 的 11px 弱化提示；开关行采用官方 24px 列间距；Max Redirects 与 Timeout 采用行内两列布局，右侧控件列内右对齐 34px 高、96px 宽输入框。Timeout 继承时输入框禁用并以占位显示继承值，下方 6px 状态行为 `Override` + 信息图标（提示“继承自偏好设置”）或 `Inherit` 链接（提示“从偏好设置继承（N 毫秒）”）。Override 恢复继承超时并聚焦输入框；清空输入按官方行为映射为 0。
- WebSocket Settings：全宽两列网格（16px 间距），左侧中等字重标签 + Help 提示按钮，右侧全宽输入框，分别为 Timeout 与 Keep Alive Interval；Keep Alive 提示包含官方说明与 `0 (zero) = off`。
- 国际化：补充 “Inherited from Preferences”、“Inherit from Preferences ({timeout} ms)” 与 “Override the Preferences timeout ({timeout} ms) for this request” 的简繁中文；超时说明文案对齐官方（去掉句尾句号）。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`；在运行中的应用上用中文检查了 HTTP Settings（继承 → 覆盖往返、超时输入框聚焦描边、提示）与 WebSocket Settings（两列网格与 Help 提示）。
- 仍存差距：Enable App 开关随 App 预览省略；Tags 的继承标签折叠区与校验错误（非法字符、重复、继承标签）未实现；继承信息提示中的 Preferences 为纯文本，不能点击跳转偏好设置；标签自动补全提示未实现。

## 认证子页面检查（2027-01-01）

对照官方 `RequestPane/Auth/{index,AuthMode,AuthFields,BasicAuth,BearerAuth,ApiKeyAuth,DigestAuth,NTLMAuth,AwsV4Auth,WsseAuth,EdgeGridAuth,OAuth1,OAuth2,InheritedAuth}` 与 `CollectionSettings/Auth`，检查 `crates/apicat-gui/src/{request,dialogs,main}.rs` 及 `apicat-core` 的 OAuth1 归一化/路径辅助：

- 公共外框：Auth 改为紧凑的强调色模式选择器（非全宽方框，集合设置中不显示勾选标记），Inherit 来源行紧贴其下；移除非官方变量说明句与分隔线。Basic/Bearer/Digest/NTLM/WSSE/AWS/API Key 采用 12px 弱化标签（距控件 4px）、控件最宽 400px、字段间距 12px、30px 紧凑输入框、官方眼睛图标方向（隐藏 EyeOff / 显示 Eye），API Key Add To 使用紧凑带边框下拉（触发器“查询参数”，菜单“查询参数”）。
- OAuth1：Configuration/Signature/Advanced 标题带淡色图标框，140px 标签 + 最宽 400px 输入行与 16px 间距，RSA 隐藏 Consumer Secret，紧凑签名方法/参数添加位置选择器，可折叠 Advanced（默认折叠），Body 放置提示，Include Body Hash 位于控件列，私钥多行文本 + Upload File 链接（打开原生文件对话框，保存为相对集合的 `@file(path)` 文件 chip，可清除）；`.bru` 改写官方 `placement` 字段并兼容归一化旧式 `add_params_to`/`queryparams`/camelCase 字段。
- OAuth2：Grant Type 图标标题 + 紧凑强调色选择器；授权码/密码/客户端凭证/隐式四个子页面的字段顺序与官方一致；分区图标标题与官方边距；140px 标签 + 16px 间距、控件最宽 400px；紧凑布局/Token Source 选择器（官方菜单/触发器文案及隐式默认值 `credentials`、`Bearer`、`access_token`）；State 提示、Use PKCE 行、自动获取/自动刷新行与 Help 提示（刷新 URL 为空时禁用自动刷新）；隐式页 Advanced Options 与默认勾选的 Auto fetch；Additional Parameters 胶囊页签、带边框网格表（Key/Value/Send In/启用/删除），添加时保留空行且存在空行时禁用添加按钮。
- EdgeGrid：中等字重标签与 Info 提示（Base URL/Nonce/Timestamp/Headers to Sign/Max Body Size）、输入最宽 400px、Base URL 未设置时显示请求 URL 作为默认值、Advanced Settings 图标标题、Max Body Size 仅保留数字。
- Inherit / 设置：Inherit 显示来源 + 带外链图标的可点击模式标签以及 50% 透明度只读继承字段；WebSocket 不支持的继承模式显示官方提示；文件夹来源打开文件夹设置 Auth，集合来源打开集合设置。集合/文件夹 Auth 标签显示官方说明文案，集合菜单不含 Inherit，文件夹 Inherit 只读显示集合字段并可跳转集合 Auth。
- 格式/数据：新增 `apicat_core::fsutil::relative_path`（含测试）计算相对集合的密钥路径；Upload File 写入 `private_key: @file(相对路径)` 且不额外写入 `privateKeyType`；OAuth1 归一化统一 `placement`、`callback_url`、`include_body_hash`、`private_key` 及旧式拼写；YAML OAuth1 解析/写回使用同一规范键。
- 国际化：补充 EdgeGrid/OAuth1/OAuth2 提示与标签的简繁中文；修复 “Add Token to”、“URL Query Key”、“Advanced Options”、“Upload File”、“Select File”、“Clear file”、Body 放置提示、WebSocket 不支持继承认证提示、集合/文件夹认证说明及“认证继承自”的译法。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`（335 项测试）。在浅色/深色与中文界面下实测 Inherit 只读字段与来源链接（打开集合设置 Auth）、Basic、API Key、OAuth1 HMAC 与 RSA（展开 Advanced、Upload File 选择 `key.pem` 显示文件 chip，保存文件输出 `placement: body` 与 `private_key: @file(key.pem)`）、OAuth2 授权码（切换密码凭证、Additional Parameters 令牌页、添加参数空行）、隐式、EdgeGrid 及集合设置 Auth。
- 仍存差距：未实现 OAuth2 令牌查看器、Get Access Token / Refresh Token / Clear Cache 按钮与 System Browser 设置；授权码/隐式交互流程及 PKCE 执行仍不支持；OAuth1 PEM 为普通多行文本，无官方默认掩码的眼睛开关（CPUI 不支持掩码多行输入），且仍接受旧式 `@file(...)` 文本；未实现密钥明文旁的敏感字段警告；缺少官方 OAuth2 “Use system browser for OAuth” 行；附加参数因按段存储，重新加载后按 Send In 分组；密码输入使用 CPUI 圆点而非官方掩码层。

## 响应过滤检查（2027-01-01）

对照官方 `ResponsePane/QueryResult/{index,StyledWrapper,QueryResultFilter/index}.js`、`utils/common/index.js`（`formatResponse`、`applyJSONPathFilter`）与 Redux `tabs` slice，检查 `crates/apicat-gui/src/{response,main}.rs` 与 `apicat-core/src/filter.rs` 并修复：

- 位置与可见性：移除响应标签栏下方的行过滤输入行。过滤控件对齐官方 `QueryResultFilter`：绝对定位于响应体右下角，不占据布局空间，显示或隐藏都不会把响应内容下移；在 Response 标签下对 JSON（官方 `queryFilterEnabled` 条件）与 XML 响应显示，其他格式与 SSE 事件下隐藏。
- 折叠/展开状态：默认折叠只显示漏斗图标；点击后在正文上方原地展开输入框与关闭（X）图标；关闭时清空查询并重新折叠。查询文本与展开标记保存在每个标签独立的 `Editor` 中，对应官方 Redux 的每标签 `responseFilter`/`responseFilterExpanded`。
- 样式：输入框采用 30px 高的 `theme.background` 外框、1px `theme.border_strong`（theme border2）边框与 `radius_sm`，对齐官方 `.response-filter input` 覆写；漏斗/X 使用 ghost 图标按钮与主题弱化前景色。
- 语义：JSON 通过 `apicat_core::filter::filter_json`（`jsonpath_lib2`）执行 JSONPath，将匹配值输出为带 2 空格缩进的 JSON 数组（对齐官方 `JSONPath(...)` + `safeStringifyJSON(..., true)`），非法路径按官方 catch 行为回退为未过滤正文；XML 通过 `apicat_core::filter::filter_xml`（`xpath` over `roxmltree`）执行 XPath 1.0，元素/注释/处理指令保留 XML 源码并由 `format_xml` 重新缩进，属性保留 `name="value"`，文本节点返回文本，标量结果使用 XPath 字符串转换，非法文档或表达式同样回退。占位符与提示采用官方文案：`$.store.books..author` / “Filter with JSONPath” 与 `/store/books//author` / “Filter with XPath”。
- 缓存：`ResponseBodyCache` 保存基础 `BodyView` 与可选过滤 `BodyView`（正文、高亮、折叠）；JSON 在首次使用过滤时解析一次，仅在查询或格式变化时重建视图，不逐帧计算。
- 国际化：简繁中文新增 “Filter with JSONPath” 与 “Filter with XPath”，移除旧的 “Filter lines” 与匹配计数文案；占位符采用官方代码示例。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`（338 项测试）。在浅色/深色主题与中英文界面下运行应用检查：右下角默认显示折叠漏斗且不占行；JSON 示例响应以 `$.slideshow.slides..title` 过滤得到高亮/可折叠的 JSON 数组 `["Wake up to WonderWidgets!", "Overview"]`；XML 示例响应以 `//slide/title` 过滤得到格式化 `<title>` 元素；关闭清空并恢复完整正文；切换到 Raw 后漏斗隐藏且布局稳定。
- 仍存差距：官方当前代码仅对 JSON 启用过滤，APICat 额外对 XML 响应启用官方已有的 XPath 文案/占位；`jsonpath_lib2` 支持标准 JSONPath（递归下降、过滤、切片、并集等），但不支持 `jsonpath-plus` 的全部脚本/父节点扩展；XPath 除 `xml` 前缀外未绑定命名空间前缀，此类表达式会回退为完整正文。

## APICat 已有而官方没有/不同的点

- 请求页 **Examples** 标签：官方从侧栏子行打开独立 ResponseExample 编辑器；此处已有侧栏子行（点击打开请求内 Examples 标签），并仅在有示例时保留请求内列表标签。
- 请求 **History**：APICat 在标题栏与应用菜单保留历史弹窗；官方无请求内 History 标签（此处已移除）。
- 主题系统（JSON 主题文件、VS Code 配色导入）、三语界面：官方为英文 + 少量 i18n。
- Runner 批次取消：运行器有 Cancel Execution；单请求取消按钮已按需求移除。
- 响应过滤：APICat 对 XML 响应也启用官方已有的 XPath 模式（官方当前代码仅对 JSON 启用过滤，XML/XPath 文案未被使用）；JSON 使用官方 JSONPath 语义。

## 勾选框居中与表格外框检查（2027-01-01）

对照官方 `EditableTable`（`.table-container` 1px 外框 + `overflow: clip`、`thead` 侧栏底色、25px 列中 14px 复选框）检查 `request.rs`、`env_editor.rs` 与 `git_panel.rs`：

- CPUI `Checkbox` 即使标签为空也会保留 8px 标签间距，使居中单元格中的方框左偏 4px，并在行内产生多余尾随间距；`bare_checkbox` 用等量负右外边距抵消，用于 Params/Headers/Assert/表单表格、独立 Vars 行、继承请求头行、环境变量行、OAuth2 附加参数与 Git 文件列表。
- 表格容器改为 1px 内边距，避免 CPUI 画在子节点下方的边框被表头底色覆盖，并把表头顶部圆角收至内半径，使浅/深色下的表头四周都保留官方 `.table-container` 的 1px 外框。
- 请求区接近 350px 最小宽度时文本列按比例收缩（下限 40px，值列至少 56px），表格、删除列与表头外框在窄窗口不再被裁切；表头文案过长时省略显示。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`；运行应用在浅/深色与中/英文下检查 Params、Headers、Assert 表格：复选框在单元格内居中（280–304 内容区中像素范围 285–300），表头四边外框完整显示，鼠标点击与 Space 均可切换勾选，960×600 最小窗口下所有表格列与外框仍完整可见。

## 可视化 Docs 编辑器检查（2027-01-02）

对照官方 `components/Documentation/{DocsEditor,DocsAction,useDocsEditingState}`、`ui/RichTextEditor/*` 与 `components/ModeSwitch`，检查 `crates/apicat-gui/src/{markdown,docs_editor,request,dialogs}.rs`：

- 渲染后的 Docs 视图可直接原地编辑（点击定位光标、拖拽与双击选词、输入法、粘贴/复制/剪切、撤销/重做），替代官方“只读预览 + Edit 按钮”的两段式；单行工具栏对齐官方 MenuBar：标题下拉（正文 / 标题 1–6）、粗体、斜体、删除线、链接、无序/有序/任务列表、插入表格与行列菜单、行内代码、语法高亮代码块、引用、撤销/重做，窄窗时溢出到 `…` 菜单。右上角单个模式切换按钮采用 ModeSwitch 文案，在富文本与 Markdown 源码之间切换；集合/文件夹设置的 Docs 共用同一编辑器。
- 交互：Enter 拆分段落/标题/引用/列表项（空列表项退出列表）；在标题、引用、列表项开头按 Backspace 转成段落或并入上一块；Tab/Shift+Tab 缩进列表或在表格单元格间移动（最后一个单元格再按 Tab 新增一行）；编辑按键仅在编辑器聚焦时生效；点击工具栏后焦点回到文本；工具栏 Link 打开行内 Text/URL 弹层，支持 Insert/Save 与 Remove link。
- 存储格式仍是 Markdown：`markdown.rs` 将块与内联样式解析为可编辑模型，并把每次修改按规范序列化写回；标题、粗体/斜体/删除线/行内代码/链接/图片、列表与任务、引用、围栏代码（保留语言）、带对齐的表格与分隔线均可往返；原始 HTML 块保持只读。
- 与官方 TipTap 的差距：行内图片以链接样式的 alt 文本显示而非图片；原始 HTML 块不可编辑；Ctrl+A 仅选中当前块而非整篇文档；不支持跨块选区、表格列宽拖拽/对齐设置、代码块语言选择/复制按钮、链接悬停/复制弹层与拖放；撤销会把连续输入和相邻删除合并为一组（比 ProseMirror 粗）。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`；离屏 CPUI 输入测试覆盖点击定位编辑、中文输入、Enter 拆分/Backspace 合并、撤销重做、工具栏粗体/斜体/列表/引用/代码块/链接、表格单元格编辑与 Tab 增行、表格行列操作，以及所有块在窄宽度下的渲染；离屏渲染快照在浅色主题下目视检查（单行工具栏、表格列、语法高亮代码块、任务勾选框）。

## 跨平台复查（2027-01-02）

远程 CI 中 `Test (macOS x64)` 失败，而 Linux/Windows 测试与 Windows/Linux/macOS 各架构构建均通过，据此复查：

- 修复 macOS 测试失败：`fsutil::tests::relative_paths_keep_case_distinct_names_apart` 原先并排创建 `keys/` 与 `Keys/`，默认大小写不敏感的 macOS 卷会把它们合并为同一目录。测试改为比较不存在的路径，既验证 POSIX 大小写敏感规则，又不依赖卷特性；生产代码 `relative_path` 行为不变（存在的路径仍先 canonicalize）。
- 快捷键偏好页原先显示存储形式 `mod-s` 而不是快捷键标签；`binding_text` 改用 CPUI 的平台显示（Windows/Linux 为 `Ctrl+S`，macOS 为 `⌘S`）。“示例已保存”状态提示与翻译改用当前 Save 绑定生成的 `{shortcut}`，不再写死 `Ctrl+S`，并移除未使用的同款旧文案。
- 可视化 Docs 工具栏改为用 `Font::ui` 度量标题与表格菜单标签宽度后再决定可见动作数量，避免中文/繁体标签以及 macOS/Linux 字体下低估宽度导致溢出按钮被裁切。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`（357 项全部通过）、`cargo check --workspace --all-targets`（`i686-pc-windows-msvc` 与 `aarch64-apple-darwin`，无警告）。本机无法运行 macOS 测试；测试修复针对观察到的 macOS CI 失败，macOS 上 `binding_text` 的 `⌘S` 断言依赖 `cfg(target_os = "macos")`。

## Git 快捷键检查（2027-01-02）

对照 PyCharm 默认键位（Global VCS actions）与官方 Bruno 的 `providers/Hotkeys/keyMappings.js`（官方没有 Git 快捷键）：

- 偏好设置 → 快捷键新增 Git 分区，按 PyCharm 风格映射：更新项目（`mod-t`，Windows/Linux 为 Ctrl+T、macOS 为 ⌘T）执行 `git pull`；显示提交窗口（Windows/Linux 为 `Alt+0`，macOS 为 `⌘0`）打开 Git 窗口并在状态加载后聚焦提交信息框；推送（`mod-shift-k`，Ctrl+Shift+K / ⌘⇧K）执行 `git push`；获取默认未绑定（PyCharm 也没有默认键），可自行录入；显示 Git 窗口（Windows/Linux 为 `Alt+9`，macOS 为 `⌘9`）打开 Git 窗口且不抢焦点。
- PyCharm 的 Commit... `Ctrl+K` 故意未使用：官方 Bruno 与 APICat 已将 `Ctrl+K` 绑定为全局搜索。回滚（`Ctrl+Alt+Z`）与 VCS Operations 弹层未加入，因为 APICat 的 Git 面板只提供逐文件 Discard（带确认）且没有操作弹层。
- 快捷键在后台线程执行（`run_git_shortcut` 检查是否已打开集合、是否有任务在运行、是否为 Git 仓库），完成与失败都通过状态栏/Toast 反馈，与 Git 对话框按钮路径一致；菜单、侧栏和状态栏入口共用 `open_git_dialog`。
- 验证：`cargo fmt --all -- --check`、`cargo build`（无警告）、`cargo test --workspace`（358 项全部通过）、`cargo check --workspace --all-targets`（`i686-pc-windows-msvc` 与 `aarch64-apple-darwin`，无警告）。本地用临时 Git 集合验证：Ctrl+T 拉取了远端提交，Ctrl+Shift+K 成功推送本地提交到测试远端，Alt+0 打开 Git 窗口并聚焦提交信息框，Alt+9 打开 Git 窗口但不聚焦，快捷键页显示 Git 分区（Ctrl+T / Alt+0 / Ctrl+Shift+K / 未设置 / Alt+9）并可录制与重置“获取”。

## 响应历史评审（2027-01-02）

官方 `packages/bruno-app/src/components` 没有响应历史，也没有两次响应之间的对比（`VisualDiffViewer` 对比 Git 跟踪的文件，`DiffView` 对比 AI 改动），因此 History 标签是 APICat 扩展，没有官方布局可抄。它沿用响应区自身的视觉语言：

- 标签行：在 Tests 之后新增第五个 `History` 标签，有留存记录时带上条数；沿用现有 `>>` 溢出与宽度预算，格式选择、状态、耗时/大小与操作按钮保留原有预留空间，标签激活时会换入最后一个可见槽位。
- 在 History 标签下隐藏当前响应的格式选择、事件计数、状态/耗时/大小与复制 / 保存示例 / 下载 / 清空操作：这些都属于实时响应，而不属于留存记录。
- 面板：左侧 232px 列表，12px 行（`px-8 py-4`、悬停浅底、选中项使用主题强调色边框），显示本地时间、官方绿/红状态与耗时；右侧显示选中记录的正文或对比结果，因此选中一条即可预览。
- 对比：unified diff 呈现，`@@ -a,b +c,d @@` 分块头使用弱化等宽字，双行号列、`-`/`+` 标记、`danger.alpha(0.12)` / `success.alpha(0.12)` 行底色与对应文字色，正文与响应体同为 12px 等宽；新增/删除行数显示在头部行。
- 选择：点击切换某行；选第三条时丢弃最早的一条，因此总是对比最近两次点击；无论点击顺序，较旧的记录始终在左侧；被新发送淘汰的选中记录会在下一帧自动移出选择。
- 空态：该请求没有留存记录时显示居中的 12px 弱化提示（附每请求上限），两次正文相同时显示官方 "No differences" 文案，正文被历史容量截断时显示提示；不引入卡片或额外装饰边框。
- 验证：`cargo fmt --all`、`cargo build`（无警告）、`cargo test --workspace` 全部通过；单元测试覆盖 diff（相同正文、修改/新增/删除行、行号、分块、CRLF）与选择顺序，渲染测试在浅色/深色主题、420px 与 1200px 宽度下绘制列表与对比。实跑的桌面应用把 `Overview/Home` 的三次发送写入 `examples/demo-collection/.bruno/response-history.json`（三条 200 记录，正文完整），History 标签显示 `历史 3` 与本地时间/状态/耗时，选中一条显示该次正文，再选一条切换到对比（`@@ -1,194 +1,3 @@` 与红色删除行），两条相同正文显示 "无差异"。

## 流式响应正文与生成代码检查（2027-01-02）

对照官方 `ResponsePane`、`GenerateCode` 与 `utils/codegenerator/targets.js`，检查 `crates/apicat-gui/src/{send,response,main,dialogs}.rs` 与 `apicat-core/src/{http,runner,codegen}.rs`：

- 流式预览：`apicat-core/src/http.rs` 在读取非事件流响应时增量派发正文文本（每 8KB 或 100ms 一批，多字节字符等完整后再派发）；`RunOptions.on_body` 把它传到工作线程，由每个标签的 `Editor` 追加最新完整行（最多 2000 行、单行 16KB，另记总数以便丢弃旧行后行号仍正确）。Response 标签按行号等宽、可选中显示已到达内容，不高亮、不折叠；首批文本到达前保持安静加载图标。SSE 响应仍显示事件列表，完成后由高亮后的最终响应替换预览。
- 取消会在两次读取之间中断；读超时保留已收正文并标记截断。状态栏安静提示“正在接收响应…”，不会每批弹一次 toast。
- 生成代码：下拉列出 20 个与官方 httpsnippet 一致的目标/客户端，Shell-curl 置顶，数据来自 `Target::ALL`；名称采用官方 `title-client` 规则；每个目标按同一套变量/查询/认证/正文语义渲染已解析请求，multipart 正文自行生成 boundary，并按语言族选择最接近的高亮（C 系/JavaScript、Python/Ruby/PowerShell、Shell/PHP、原始 HTTP 为纯文本）。保留目标为 Shell-curl、C、C#-httpclient、Go、HTTP、Java-okhttp、JavaScript-axios/fetch/jquery/xhr、Kotlin、Node-axios/fetch/native、PHP-curl、PowerShell-restmethod、Python-python3/requests、Ruby-native、Rust；官方列表中的冷门语言/库目标已移除。
- 地址栏宽度：方法/URL 组合框按主栏宽度（窗口减去侧边栏）定宽，而不是取内容宽度，因此非最大化窗口里填入超长 URL 时，“生成代码”“保存”和“发送”仍完整可见；WebSocket 请求共用同一套宽度。
- 验证：`cargo fmt --all`、`cargo build`（无警告）、`cargo test --workspace` 全部通过；实跑应用时 Drip 流式响应在下载完成前就显示状态“正在接收响应…”、带行号的正文与截断提示，生成代码对话框列出新的目标名称并渲染出高亮代码。
- 仍存差距：实时预览为纯文本，不高亮、不折叠，也没有格式选择器；各语言代码为手写生成而非调用 httpsnippet，可能落后于对应库的最新 API。

## 运行器请求选择面板与响应预览（2027-01-02）

对照官方 `RunnerResults/RunConfigurationPanel`、`RunnerResults/index.jsx` 与 `RunnerResults/ResponsePane`，检查 `crates/apicat-gui/src/{runner,response,tabs,main}.rs` 与 `apicat-core/src/runner.rs`：

- 选择面板：运行对话框下半部分列出目标下全部请求，顺序与官方 `flattenRequests` 一致（先递归文件夹、再按 seq 列请求），每行勾选框 + 方法徽标 + 名称 + 相对集合根的文件夹路径；头部为 "{已选} of {总数} selected" 计数，右侧 Select All / Deselect All 与 Reset（title "Reset selection and order"，恢复选择与原始顺序）；只运行勾选项并按其顺序发送，Run 按钮显示 "Run N Requests"，未勾选任何请求时禁用。
- 排序：CPUI 没有拖拽实现，改为每行末尾的上移/下移图标按钮（官方为左侧拖拽手柄 + 拖放指示线），属已知差异；勾选状态也不随集合持久化（官方写入 `runnerConfiguration`）。
- 结果页：左半为结果列表（保持原有状态/失败数/耗时/单请求重跑），状态码改为链接样式按钮，点击即在右半打开该请求的响应；右半头部显示请求名与成功/失败/跳过图标和 Close，标签行 Response / Headers / Timeline / Tests（无官方请求页的 History 标签）沿用 `>>` 溢出，右端为状态码、耗时、大小；未选中时显示官方 "Click on the status code to view the response" 空态。
- 响应正文复用请求页渲染：按内容类型选格式，正文高亮、折叠、JSONPath/XPath 过滤一致，并按响应缓存（`ResponseBodyCache` 以 epoch 作为失效键），不在每帧重算；跳过或失败的请求显示对应提示与错误行。
- 并发数（APICat 扩展）：对话框在迭代/延迟旁新增「并发数」输入，并在下方说明 > 1 时并行发送、延迟与 setNextRequest/stopExecution 只在顺序模式生效。
- 验证：`cargo fmt --all`、`cargo build`（无警告）、`cargo test --workspace` 全部通过；新增核心测试覆盖选择顺序、目标外路径忽略、并发结果顺序与并发取消；实跑应用检查选择面板勾选/全选/上下移、运行后点击状态码查看四个标签。

## 建议排期（下一批起）

1. 编辑器补全（CodeMirror 级别）
2. 冲突自动解决与 Git 凭据管理
3. 长期：工作区分组管理、Mock Server、AI、OpenAPI 同步、App 预览、Devtools
