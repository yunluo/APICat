# APICat 功能对照清单

[English](feature-parity.md) | **简体中文**

> 对照基准：官方 Bruno 2.x（`D:\Python_Work\ref\bruno`，2026-12 快照，`packages/bruno-app`）
> 当前实现：Rust 工作区 0.1.85（2027-01-02：流式响应正文预览与 httpsnippet 对齐的 20 个生成代码目标；响应字段提取生成断言/变量、Runner 运行预设与 JUnit/JSON/HTML 报告导出、multipart/File 文件选择器与拖拽上传、Cookie 管理器与 `bru.cookies` 脚本 API，以及 Cookie/XPath/响应字段/Runner 审查修复；同期完成 Docs 渲染视图可视化编辑、参考 PyCharm 的可自定义 Git 快捷键、跨平台路径与 32 位修复；此前，0.1.83：Windows、Linux 与 macOS 跨平台构建与发布包；此前，0.1.81：响应过滤改为官方悬浮折叠控件并支持 JSON 的 JSONPath 与 XML 的 XPath 1.0（官方占位符/提示、非法过滤回退完整正文）；CI 预热主支缓存并并行执行测试与发布构建；此前，0.1.80，2027-01-01：请求设置与认证子页面对齐；状态栏 Git 按钮移至右侧——Git 按钮移到请求计数、分隔线与版本号所在的右侧分组；请求设置采用官方 600px 字段列表、34px 输入框、行内超时控件与两列 WebSocket 网格；认证各子页面按官方 Bruno 对齐：紧凑强调色模式选择器、最宽 400px 输入框、紧凑下拉、EdgeGrid 提示与请求 URL 回退、OAuth1 可折叠 Advanced 与 Upload File `@file(path)` 文件 chip 及规范 OAuth1 字段键、OAuth2 图标分区标题与附加参数网格表、Inherit 只读字段与来源链接以及集合/文件夹认证说明；此前，0.1.79，2027-01-01：状态栏左右重排——左侧为环境下拉、变量侧栏 / 运行器 / Git 按钮与临时状态文字；右侧为请求计数、分隔线与版本号；此前，0.1.78，2027-01-01：状态栏与二级界面——移除状态栏界面缩放控件（缩放保留在偏好设置 → Display），请求/响应布局切换移至标题栏（对齐官方 AppTitleBar）；状态栏采用官方侧栏底色、顶部细线、16px 内边距与版本分隔线；发送按钮与 32px 地址栏输入组同高（最小宽度 66px）；新建请求对话框去掉固定 240px 最小高度空白，方法选择器与 URL 合并为一个 32px 带边框控件并使用文字链接 Options；弹窗底栏采用官方 32px 内容间距与 ghost Cancel/Close 按钮；偏好设置 General/Display 按官方 SettingsGroup/SettingsField 间距重构，General 与 Keybindings 使用内部滚动区；集合设置文档预览高度调整以保证弹窗完整显示；此前，0.1.77，2027-01-01：左侧树型结构对齐——文件夹按官方树构建器规则先按名称再按 seq 槽位排序、请求按 seq 排序，搜索框位于标题下方并自动聚焦、实时请求匹配计数、仅匹配请求名称/URL 并高亮名称命中片段、搜索期折叠状态随查询变化重置，点击集合/文件夹行展开并打开设置，打开或切换标签自动展开祖先文件夹，空集合/空文件夹 "+ Add request" 菜单（HTTP/WebSocket）创建并打开 Untitled 请求，请求示例子行点击打开 Examples 面板，侧栏/行配色、请求方法列宽、条目缩进偏移与 220–600px 宽度边界对齐官方；地址栏与请求/响应区——官方 QueryUrl/WsQueryUrl 外框与带边框 32px URL 输入组、无下拉箭头且采用官方浅/深色方法配色的方法选择器、"+ 自定义" 行内方法编辑（Enter/失焦提交、Esc 取消）、cURL 粘贴原地导入、URL 去除首尾空白、纯文本小 Send 按钮、WebSocket 连接状态条，修复响应区宽度使 Send 按钮、响应空态与右侧控件不再被挤出窗口，面板内边距与基础底色对齐，Params/Headers/Vars/Path/Assert/表单表格改为官方 EditableTable 网格样式与文字链接 Bulk Edit，响应正文去掉独立边框卡片，响应头网格表与奇数行斑马纹，官方 12px 状态/耗时/大小样式，150px 空态与 WebSocket 响应区同一外框；此前，0.1.76，2027-01-01：请求设置（重定向上限/跨域转发认证/省略请求头/URL 编码）、手动 HTTP 重定向、无协议 URL 与 encodeUrl、OAuth 1.0 RSA 签名与私钥文件、OAuth2 令牌/刷新附加参数、刷新令牌与 id_token 来源、WebSocket 子协议合并/超时继承/官方认证菜单、Cookie 自动保存与发送偏好、显示附加请求头与 omitHeaders 界面、OAuth2 授权类型/附加参数界面、JSON 请求体与 WebSocket 动态变量转义、脚本 req/res/执行模式/setNextRequest 修复、代码生成查询同步、OpenCollection YAML OAuth2 附加参数与 OAuth1 私钥往返；UI 实测修复：断言右值写为带引号字符串时按官方求值器去引号比较、脚本 `req.setHeader` 忽略 undefined/null、全局搜索输入即刷新结果、环境保存省略末尾空白占位行且删除前确认、重命名请求同步更新已打开标签、标签菜单“关闭”静默保存未保存更改（× 与 Ctrl+W 仍询问）、Close Others/Left/Right/All 逐个询问所有未保存标签、从环境/运行器页点击原活动请求标签可切回、查询表空白占位行不再把 GET 请求标脏或丢掉 URL 查询、变量侧栏使用右侧停靠宽度、示例集合脚本改用 `bru.getEnvVar` 与带引号字符串断言；此前，0.1.75，2026-12-29：代理环境变量与系统代理——`HTTPS_PROXY`、`HTTP_PROXY`、`ALL_PROXY`、`NO_PROXY`（大小写均可）与 Windows 系统代理对 WebSocket 连接同样生效（经 CONNECT 隧道），与 HTTP 客户端已有的行为对齐；HTTP 客户端缓存键纳入代理环境指纹，运行中切换系统代理即时生效；TLS 校验可选——偏好设置新增全局"校验 TLS 证书"开关（默认关，内网自签证书继续直接接受），对未自带 `verifyTls` 的请求生效，HTTP 与 WebSocket 一致；此前构建一律跳过校验；此前，0.1.74，2026-12-21：键盘按焦点接管——自绘代码编辑器只在自身持有键盘焦点时消费按键，修改请求名、URL、重命名对话框等任何输入框时不再同步编辑请求体（此前编辑器读原始全局按键流，同一批按键会同时作用于代码）；关闭查找条后键盘自动归还编辑器；此前，0.1.73，2026-12-20：评审发现的界面修复——右键菜单（请求标签、侧栏行、+ 按钮、环境行）按 cpui 要求每帧声明，弹出后不再闪没；集合/文件夹设置对话框真正能打开（此前从未 open 对话框 key）；裸复选框不再与标题或上一个行内部件挤在同一行；此前，0.1.72，2026-12-20：发布流水线将 exe 打包为 `APICat-<tag>-windows-x64.zip`，包内一层同名顶层目录，artifact 与 Release 附件均带版本与架构标识；此前，0.1.71，2026-12-20：内部命名全面更名 APICat——crate 更名为 `apicat-core` / `apicat-gui`，应用结构体、内置主题 id（旧 `bruno-*` id 经别名继续解析）、OpenAPI 导出扩展字段 `x-apicat-*`、脚本运行时内部标识与测试夹具一并更名，官方格式引用保留原 bruno 名称；可执行文件嵌入由 workspace 版本生成的 VERSIONINFO 资源，文件属性即可识别版本；此前，0.1.70，2026-12-20：HTTP/2 模式接收窗口提升为每流 4MB、每连接 8MB（与官方 Bruno 同值），大响应下载不再被流量控制卡慢；此前，0.1.69，2026-12-20：布局稳定修复——状态栏不再显示发送提示，旁边控件不再位移；发送期间保留上一轮响应与标签页结构，仅在标题行显示"发送中…"，不再闪现空状态，折叠状态待新响应落地才失效；此前，0.1.68，2026-12-19：全面性能优化——HTTP Client 连同 TLS 上下文与连接池按连接配置缓存复用（不再每次发送重建），Timeline 探测每次发送只跑一次、超时改为按请求应用；侧栏按引用渲染集合并收集动作，不再每帧深拷贝整棵树；代码编辑器按文档缓存行、高亮、折行布局与缩进步长，撤销改为字节区间差量；响应体的格式化、高亮、折叠与行过滤按响应缓存一份，完成的运行通过 Arc 共享；SSE 解析器增量扫描不再重扫缓冲区；循环引用变量不再栈溢出，变量解析只处理仍含占位符的值；断言正则按模式只编译一次；认证重试各腿不再重复 DNS/TCP 探测；`next_seq` 免全量解析读取 seq、`.bru` 文件只解析一遍、启动排序每个名字只小写一次；全局搜索、主题加载与 Bulk 编辑每变更一次执行而非每帧执行；响应与 WebSocket 面板移除每帧克隆；此前：对齐 API 表格标题与输入框、修复侧栏较长请求方法名换行，并改用方形任务栏图标；此前：加宽标题栏与 Windows 图标中的猫 Logo；GitHub Actions 只构建并发布 Windows x64；修复嵌套仓库 Git 测试夹具；视觉复查后恢复默认亮/暗主题原配色、标题栏品牌样式与侧栏行尾 `⋮` 菜单按钮（撤销 0.1.59 的 WCAG 配色调整）；修复集合位于更大仓库子目录时的 Git 暂存；修复响应体折叠标记无法点击；示例集合已改为 httpbin 全套端点测试；此前：界面评审 P2 打磨：编辑器当前行高亮、缩进参考线与续行悬挂缩进，Send/Save 文案稳定，响应过滤框加宽，勾选与日志箭头统一用 CPUI 图标，状态栏点击目标放大到 32px，`.bru` 补上 `maxRedirects` 写回；此前：界面评审修复：补齐 i18n 覆盖、查找条按出现次数计数并支持 Enter/Esc、状态栏与占位行清理、隐藏 `.bruno`、菜单分组、标签页自适应；此前：文档拆分为英文默认 + 中文副本、GitHub Actions 按 `v*` 标签测试/编译/发布 Release、Git 弹窗清单与跳动修复；此前：标题栏/状态栏重排、界面缩放、代码字体、悬浮查找条、emoji 猫图标；再前一日：快捷键可自定义、自动保存、Body 校验、自绘代码编辑器、Git 增强（变更文件/diff/fetch，不含分支管理）；产品名为 APICat，`%APPDATA%` 数据目录自动迁移；初版 TLS 实现会接受无效证书（已由 0.1.75 的可选校验设置取代）；体积约 25 MB；设置与全局环境为可执行文件旁的 TOML）
> 图例：✅ 已对齐　🟡 可用但与官方有差距　❌ 未实现　⚪ 商业/暂不考虑
> 复杂度：S ≈ 1 天内　M ≈ 1–3 天　L ≈ 1 周以上（单人估算，含测试）

## 一、桌面框架与界面

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 无边框窗口 + 自定义标题栏 | ✅ | ✅ 无边框自定义标题栏：左侧 ☰ 应用菜单 + 集合下拉（含打开/新建、最近集合切换与当前集合操作），中间 🐱 emoji 与标题（emoji 字体直接当 logo，不用图片），右侧偏好 / 主题 / 历史 / 请求-响应布局切换 / 窗口按钮（布局切换位置对齐官方 AppTitleBar）；原集合工具栏已并入标题栏与状态栏；窗口活动时标题栏在顶部绘制 Windows 强调色边框，与左/右/下系统边框一致 | ✅ | — |
| 多请求标签页 | ✅ | ✅ 多开、脏标记关闭确认、右键 New Request / Clone Request / Revert Changes / Close / Close Others / Close to the Left / Close to the Right / Close Saved / Close All（官方文案与顺序；菜单 Close 静默保存未保存更改，× 与 Ctrl+W 仍询问，Close Others/Left/Right/All 逐个询问所有未保存标签）、Ctrl+Shift+[ / Ctrl+Shift+] 切换、`+` 新建临时请求、标签放不下时出现 ">>" 溢出菜单；预览标签斜体/双击固定与中键关闭未做 | 🟡 | S |
| 请求/响应布局（左右/上下、可折叠） | ✅ | ✅ 左右可切换（偏好设置 + 标题栏按钮），分栏宽度可调 | ✅ | S |
| 左侧集合栏（树、搜索、折叠） | ✅ | ✅ 树排序对齐官方构建器（文件夹按名称再按 seq 槽位排序，请求按 seq 排序、缺省按 1）；空集合与展开的空文件夹显示 "+ Add request" 菜单（HTTP/WebSocket，GraphQL/gRPC 按需求不做），直接创建 `Untitled`/`UntitledN`；带示例的请求有展开箭头和缩进的示例子行；点击折叠的集合/文件夹行会展开，点击活动标签与打开请求会自动展开祖先；搜索框位于标题下方，自动聚焦、占位符 "Search requests..."、清空按钮、匹配计数与名称高亮，只匹配请求名称/URL（文件夹仅通过后代请求命中），搜索期折叠独立且在查询变化时重置；集合行增加悬浮 `⋮` 菜单；仍存差距：拖拽悬停上/下/内部指示、多选批量操作、示例行菜单与独立示例编辑器 | 🟡 | — |
| 集合/请求拖拽排序与移动 | ✅ | ✅ 拖入文件夹/拖回根节点/同层排序/插到请求前后 | ✅ | — |
| 多选与批量操作 | ✅ | 无 | ❌ | M |
| 右键菜单（集合/文件夹/请求/标签） | ✅ | ✅ 集合/文件夹/请求/标签菜单采用官方文案（New Request、New Folder、Run、Clone、Copy、Paste、Rename、Reveal in File Explorer、Settings、Delete）+ 行尾 `⋮` 菜单（打开后保持），集合根行同样提供；点击折叠的集合/文件夹行会展开（集合同时打开设置，文件夹打开文件夹设置），箭头按钮负责折叠；集合菜单仍保留部分 APICat 导入导出项 | 🟡 | — |
| 状态栏（环境、缩放、通知） | ✅ | ✅ 采用官方侧栏底色与顶部细线，版本号前带分隔线；左侧为环境下拉、变量侧栏 / 运行器按钮与临时状态文字；右侧为 Git 按钮、请求数与版本号；通知为状态文字 + 右下角 Toast；已移除状态栏布局切换与缩放控件（布局切换移至标题栏，界面缩放位于偏好设置 → Display） | ✅ | — |
| 命令面板（Ctrl+K） | ✅ | 按需求不做（Ctrl+K 已绑全局搜索） | ❌ | — |
| 快捷键体系 | ✅ | ✅ 23 个可自定义动作，七个分区（标签/侧栏/请求/集合与环境/搜索/Git/其它）；非 Git 动作默认键跟官方 Windows 版，Git 分区参考 PyCharm 键位（更新项目 `mod-t`、推送 `mod-shift-k`、显示提交窗口 `Alt+0`/`⌘0`、显示 Git 窗口 `Alt+9`/`⌘9`、获取未绑定；`Ctrl+K` 仍为全局搜索）；偏好页可录入改键、冲突检测、行级与全部重置，存 settings.toml；Ctrl+F（编辑器查找）与 Ctrl+Tab± 为固定键 | ✅ | — |
| 主题（亮/暗/系统 + 强调色） | ✅ | ✅ 22 套内置 + 自定义主题文件 + VS Code 主题导入 + 切换淡入 | ✅ | — |
| 字体、字号、界面缩放 | ✅ | 🟡 字号滑条 12–16px；界面缩放 80%–150%（改了立即生效，存 settings.toml，在偏好设置 → Display 调整）；代码字体下拉只列系统已安装的等宽字体，CPUI 只在启动时加载字体，所以重启后生效；无界面字体族选择 | 🟡 | S |
| Toast 通知 | ✅ | ✅ 右下角通知（成功绿/错误红，自动消失），与状态栏并存 | ✅ | — |
| 欢迎页 / 最近集合 | ✅ | ✅ | ✅ | — |
| 偏好设置页面 | ✅ | 🟡 General 按官方分组/文案重排（General Settings / Requests：HTTP Version（Beta）+ Request Timeout (ms) / Certificates：SSL/TLS Certificate Verification 开关 / Cookies & Authorization：Store/Send Cookies 开关 / Auto Save：Enable Auto Save + Auto Save Delay (ms)）；APICat 自有项（语言/启动/历史）位于下方 Application 分组；Themes 采用官方 Appearance/Light Theme/Dark Theme 文案；Display 采用 Font Size / Interface Zoom / Code Editor Font 文案；标签页名称改为 Keybindings。仍为对话框 + 横向标签而非官方 Preferences 编辑标签与竖向侧栏；官方 Proxy、Client Certificates、AI、Cache、Support、Beta 标签及自定义 CA、保留默认 CA、OAuth2 使用系统浏览器、Max Preview Size、Default Location 设置未提供 | 🟡 | S |
| 多语言 i18n | ✅ | ✅ English / 简体中文 / 繁體中文 / 跟随系统，切换实时生效 | ✅ | — |
| 自动更新 | ✅ | 无 | ❌ | L |
| 遥测/隐私开关 | ✅ | 无遥测，也无开关界面 | 🟡 | S |
| 开发者工具（Console/Network/Terminal/Performance） | ✅ Devtools | 无（脚本 console 日志仅保留在运行数据中） | ❌ | M |
| 跨平台发布打包 | — | ✅ CI 矩阵在 `v*` 标签上发布 Windows x86_64/x86/ARM64、Linux x86_64/x86/ARM64 与 macOS x86_64/ARM64 压缩包；平台特定代码按 cfg 隔离（Windows 注册表/控制台标志/窗口边框、macOS `open`、Linux `xdg-open`），macOS/Linux 可解析两种分隔符存储的请求路径，相对路径比较遵循 POSIX 大小写规则，32 位整数路径均有边界保护，非 Windows 构建保持零警告，快捷键标签按平台显示（Windows/Linux 为 `Ctrl`，macOS 为 `⌘`），Docs 工具栏按当前字体度量译名宽度以保持溢出菜单正确；已知差距：WebSocket 代理与 HTTP 客户端缓存指纹只读取 Windows 系统代理（macOS 系统代理由 reqwest 用于 HTTP 请求，但修改后需重启才生效，且不作用于 WebSocket）；Linux 动态链接系统 OpenSSL | 🟡 | — |

## 二、协议与请求类型

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| HTTP/1.1 | ✅ | ✅ reqwest | ✅ | — |
| HTTP/2 | ✅ | ✅ 偏好设置默认 HTTP 版本（Auto / HTTP/1.1 / HTTP/2，默认 HTTP/1.1）与集合级 Inherit / Auto / HTTP/1.1 / HTTP/2，写回官方 `requestSettings.http.httpVersion`（兼容读取旧 `http.version`）；NTLM 强制 HTTP/1.1；支持 h2c 与 TLS | ✅ | — |
| GraphQL（查询 + 变量） | ✅ | ❌ 按需求移除；旧 `.bru` 文件兼容读取（body 打开为空），YAML graphql 条目跳过 | ❌ | — |
| GraphQL Schema 内省 / 文档浏览器 | ✅ | ❌ 随 GraphQL 一并移除 | ❌ | — |
| gRPC（unary + streaming + proto） | ✅ | 无（按需求明确不做） | ❌ | — |
| WebSocket | ✅ | ✅ `meta type: ws` / YAML `type: websocket`；连接/断开（图标按钮 Connect / Close Connection 带提示）、主发送自动连接并发送选中消息（`selected` 持久化）、变量插值（JSON 消息转义动态变量值）、消息记录、保存消息与 Prettify All/Add Message、Raw 分组下 JSON/XML/TEXT、Headers/Auth/Settings（握手超时 0=不超时、未设置时继承偏好设置的超时、保活 ping 间隔）、请求页官方顺序 Message/Headers/Auth/Settings/Docs、响应 消息+计数/请求头+计数/Timeline 标签（101 与握手头 Name/Value 表、"No headers received" 空态）、关闭码（1000/对端码）与错误级事件、多个请求头行里的子协议合并；Auth 标签提供官方 WebSocket 模式（Basic/Bearer/API Key/OAuth2/Inherit/None，OAuth2 显示官方"暂不支持"提示且不发送认证）；批量 Runner 与 Postman/OpenAPI 导出跳过（与官方一致）；剩余：手风琴消息列表/双击改名布局未对齐 | 🟡 | M |
| SSE / EventSource | ✅ | ✅ 自动识别 `text/event-stream`；实时事件显示在 Response 标签内（无单独 Events 标签，与官方标签集一致） | ✅ | — |
| 流式响应正文 | ✅ | ✅ 非事件流响应在下载过程中增量回传界面（每 8KB 或 100ms 一批）：Response 标签按行号等宽显示已到达内容，最多保留最新 2000 行、单行 16KB；完成后以高亮/折叠的最终响应替换预览；SSE 仍显示事件列表；取消会中断下载，读超时保留已收正文并标记截断；剩余：实时预览不高亮、不折叠 | 🟡 | — |
| SOAP / WSDL | ✅ 导入并请求 | 无 | ❌ | L |

## 三、请求编辑器

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 方法 + URL + 发送 | ✅ | ✅ 对齐官方 QueryUrl/WsQueryUrl 布局：`pt-3 pb-4 px-4` 地址栏外层、32px 带边框 URL 输入组（方法选择器 + 输入框 + Generate Code/Save 图标）、6px 圆角、与输入组同高的纯文本 `Send` 按钮（32px、最小宽度 66px）；方法选择器采用官方浅/深色方法配色、无下拉箭头、随方法色着色悬停，并支持 "+ Add Custom" 行内自定义方法（Enter/失焦提交大写，空值 Enter 回退 GET，Esc 恢复原方法）；URL 编辑时自动去除首尾空白；粘贴 `curl ...` 命令可原地导入 URL/方法/请求头/请求体/认证并给出成功或错误反馈；WebSocket 地址栏使用同一外框，含 WS 标签、Save/Connect 图标、连接中 2px 状态条与 Send | ✅ | — |
| 生成代码（Generate Code） | ✅ httpsnippet | ✅ 目标/客户端列表裁剪为 20 项：Shell-curl 置顶，其后依次为 C、C#-httpclient、Go、HTTP、Java-okhttp、JavaScript-axios/fetch/jquery/xhr、Kotlin、Node-axios/fetch/native、PHP-curl、PowerShell-restmethod、Python-python3/requests、Ruby-native、Rust；代码按已解析请求渲染（环境、变量、查询表、认证头，文本/表单/多文件/二进制正文；multipart 自行生成 boundary）；名称采用官方 title-client 规则，保留 Interpolate Variables 开关；剩余：官方列表中的冷门语言/库目标（Clojure、Crystal、C#-restsharp、Java-asynchttp/nethttp/unirest、Node-request/unirest、Objective-C、OCaml、PHP-guzzle/http1/http2、PowerShell-webrequest、R、Ruby-faraday、Shell-httpie/wget、Swift）不提供，且各语言按常用库 API 生成，非直接调用 httpsnippet | 🟡 | — |
| Query 参数表 | ✅ | ✅ 对齐官方 EditableTable 网格样式：圆角带边框、表头四周保留 1px 外框、35px 行高、表头底色、1px 网格线、无边框单元格输入并支持整格点击聚焦、25px 居中复选框列、57px 删除列、末尾占位空白行、右对齐 "Bulk Edit" 文字链接；窄面板下文本列按比例收缩；Headers/Vars/Assert/Path/表单表格共用该网格 | ✅ | — |
| Path 参数表 | ✅ | ✅（`:name` 替换） | ✅ | — |
| Headers 表 | ✅ | ✅ 另有官方"显示附加请求头（N）"开关：继承与运行时请求头区（集合/文件夹继承，请求头按名占用优先；Bruno/Axios 默认头 User-Agent/Accept/Encoding/Connection/Host，含 HTTP/2 说明），默认头行的复选框写入 `omitHeaders`（继承行与不可省略行禁用），"显示附加请求头"与 Bulk Edit 位于同一底栏；剩余差距：无跳转到来源链接、折叠状态不持久化 | 🟡 | — |
| Body 8 种模式（官方 9 种去掉 GraphQL） | ✅ | ✅ 全部 | ✅ | — |
| 表格批量编辑（BulkEditor） | ✅ | ✅ Params/Headers 纯文本批量编辑模式 | ✅ | — |
| 表单 / multipart / 文件体 | ✅ | ✅ multipart 表有 Key / Value / Content-Type / Description 列：文件行以 `@file(路径)` 文件 chip 展示并提供系统文件选择器与清除按钮，文本行在值旁提供回形针选择器，拖入文件会追加为行；File / Binary 采用官方 File / Content-Type / Selected 单选 / Description 列、+ Add File 与逐行文件选择器 | ✅ | M |
| Body 格式化/校验 | ✅ | ✅ JSON 多行 Prettify、XML 格式化（同名元素合到一行，其余按缩进换行）+ 实时语法校验（JSON 报行列，XML 报标签嵌套错误），错误在编辑区下方红字提示 | ✅ | — |
| Auth 标签 | ✅ | ✅ 12 种模式（含继承） | ✅ | — |
| Vars 独立标签 | ✅ | ✅ Vars 独立标签：Pre Request 与 Post Response 两个表格 | ✅ | — |
| Script 标签（前置/后置） | ✅ | ✅ Script 标签内 Pre Request / Post Response 子标签 | ✅ | — |
| Assert 独立标签 | ✅ | ✅ Assert 独立标签 | ✅ | — |
| Tests 标签 | ✅ | ✅ | ✅ | — |
| Docs 标签 | ✅ | 🟡 可视化文档编辑器：渲染视图可直接编辑（点击定位光标，支持选区、剪贴板、输入法、撤销/重做），工具栏支持标题 1–6、粗体/斜体/删除线/链接、无序/有序/任务列表、插入表格与表格行列菜单、行内代码、语法高亮代码块、引用、撤销/重做；每次修改写回存储的 Markdown，右上角在富文本与 Markdown 源码之间切换。与官方 TipTap 的差距：行内图片不作为图片渲染、原始 HTML 块只读、Ctrl+A 仅选中当前块（无跨块选区）、无表格列宽拖拽/对齐控制、无代码块语言选择器/复制按钮、无链接悬停弹层 | 🟡 | S |
| 响应示例（ResponseExample） | ✅ 2.x | ✅ 响应区书签把请求/响应对存为示例，按官方格式写入（`.bru` 的 `example {}` 块 / YAML 的 `examples:` 数组）；侧栏请求行带官方展开箭头与示例子行（默认折叠，搜索时自动显示），点击子行打开该请求的 Examples 标签，列出并支持 Try（临时请求发送）、删除。仍缺独立 ResponseExample 编辑器与示例行 Rename/Clone/Generate Code/Delete 菜单 | 🟡 | — |
| 临时请求（不落盘先发再存） | ✅ 2.x Transient | ✅ 标签栏 `+` 新建（临时目录 `Untitled N`），Ctrl+S 选文件夹落盘，关闭即删临时文件；示例 Try 复用该通道 | ✅ | — |
| App 标签（2.0 应用预览） | ✅ | 无 | ❌ | L |
| Settings 标签 | ✅ | ✅ 官方布局：600px 宽字段列表（16px 间距、底部 24px 留白）、11px 弱化说明、Tags 输入框位于 26px 带边框 chip 上方（标签图标/移除）、开关样式 URL 编码 / 自动跟随重定向 / 重定向时转发 Authorization、行内最大重定向（96×34px，留空=0）、超时（毫秒，继承时禁用输入框占位继承值，Override + 信息提示 / Inherit 链接；继承偏好设置超时，显式 0 不超时，Override 聚焦输入框）；WebSocket Settings 为全宽两列网格（左侧标签 + Help 提示，右侧全宽 Timeout / Keep Alive Interval 输入框，无 Tags/说明）；Enable App 随 App 预览一起省略 | 🟡 | — |
| 请求标签/标签过滤 | ✅ | ✅ Settings 页 chips 编辑（回车添加/X 移除/逗号批量），集合与文件夹 tags 级联（`.bru` `meta.tags` / YAML `info.tags`）；Runner 对话框 Include/Exclude 筛选（官方语义）；侧栏按标签筛选官方也未做 | ✅ | — |
| 请求级代理 / 客户端证书 | ✅ | 🟡 集合级 ✅（Settings 标签页），请求级无字段 | 🟡 | M |
| 代码编辑器（补全/折叠/查找） | ✅ CodeMirror | 🟡 自绘编辑区（照 Winc 的折行表做法）：语法高亮、行号、软折行、光标/选区/点击精确对齐，Ctrl+F 悬浮查找条（浮在编辑区右上角，不挤压代码）、Ctrl+Z/Ctrl+Y 撤销重做、Ctrl+A/C/X/V、双击选词/三击选行；无补全 | 🟡 | S |
| 请求克隆/重命名/删除 | ✅ | ✅ 请求与文件夹均可 | ✅ | — |
| 发送/取消/超时 | ✅ | 🟡 Runner 可取消；单请求取消按钮已按需求移除，超时支持 | 🟡 | S |
| Cookie 管理 | ✅ | ✅ 按集合持久化（`.bruno/cookies.json`）；状态栏 Cookies 按钮打开 Cookie 管理器（按域名搜索、添加/编辑/删除、按域名或全部清除并确认、Secure/HttpOnly 标记），集合设置 Settings 页仍可查看与清除 Cookie；偏好设置"自动保存 Cookie"/"自动发送 Cookie"均生效；脚本提供官方 `bru.cookies` API（get/one/all/count/has/find/filter/map/reduce/toObject，upsert/add/append/remove/delete/clear 以及 `jar()` 的 getCookie/getCookies/setCookie/setCookies/hasCookie/deleteCookie/deleteCookies/clear），读写集合同一个 Cookie 罐 | ✅ | — |

## 四、认证

| 模式 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| Inherit / None / Basic / Bearer / API Key | ✅ | ✅ | ✅ | — |
| Digest | ✅ | ✅ 401 质询重试 | ✅ | — |
| NTLM | ✅ | ✅ NTLMv2 三次握手 | ✅ | — |
| OAuth 1.0 | ✅ | ✅ HMAC-SHA1/SHA-256/SHA-512、RSA-SHA1/SHA-256/SHA-512（PKCS#8/PKCS#1 PEM 或相对集合的 `@file(path)`）、PLAINTEXT；官方 `.bru` snake_case 字段与 `placement` 写回，旧 camelCase/`add_params_to`/`queryparams` 与 YAML privateKey/privateKeyType 读取时归一；界面提供官方 Upload File 按钮（写相对 `@file(path)` 文件 chip）与可折叠 Advanced；剩余差距：PEM 为未掩码多行文本，仍接受手动输入的旧式 `@file(...)` | 🟡 | — |
| OAuth 2.0（授权码/客户端凭证/隐式/密码） | ✅ | 🟡 客户端凭证 / 密码授权可运行；授权码/隐式授权的字段、`.bru`/YAML 往返与官方 UI 面板已具备（图标分区标题、紧凑选择器、各授权字段顺序、附加参数网格表），但交互式授权与 PKCE 未执行，且缺令牌查看器 / Get Access Token / Refresh Token / Clear Cache 按钮与系统浏览器设置；支持令牌/刷新请求的附加参数（headers/query/body）与 `id_token` 来源；缓存键同官方为集合 + 令牌 URL + credentialsId | 🟡 | L |
| AWS Signature v4 / WSSE / Akamai EdgeGrid | ✅ | ✅ EdgeGrid 界面标签/提示、Base URL 请求 URL 回退与 Advanced Settings 图标标题对齐 | ✅ | — |
| 集合/文件夹级认证 + 继承 | ✅ | ✅ 设置界面可编辑并显示官方说明文案，集合菜单不含 Inherit；Inherit 显示来源行与只读字段（输入 50% 透明度），点击模式标签打开文件夹/集合设置；内核解析继承 | ✅ | — |
| OAuth2 令牌缓存/刷新 | ✅ | 🟡 进程内凭据缓存（access_token/id_token/refresh_token、expires_in）；autoRefreshToken 经 refreshTokenUrl（或 accessTokenUrl）并携带刷新附加参数刷新，失败按官方回退 autoFetch/过期令牌；令牌不跨重启持久化 | 🟡 | M |
| 客户端证书 | ✅ | ✅ 集合级 PFX / PKCS#8 PEM 按域名选择；服务端证书与主机名校验遵循偏好设置（默认关闭），请求可用 `verifyTls` 覆盖 | 🟡 | — |

## 五、响应查看

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 状态码 / 耗时 / 大小 | ✅ | ✅ 官方状态码配色（1xx/2xx 绿，3xx/4xx/5xx 红）、`Nms`/`N.NNs` 耗时、`512B`/`1.00KB`/`1.00MB`/`1.00GB` 大小、位于标签行右侧 | ✅ | — |
| 响应体展示（行号+高亮+格式切换） | ✅ | ✅ JSON/HTML/XML/JavaScript/Raw/Hex/Base64，源码视图；按官方选项列表移除 YAML | ✅ | — |
| 响应内搜索/过滤 | ✅ | ✅ 官方同款响应体右下角悬浮过滤控件（默认折叠为漏斗图标、悬浮展开不挤压正文、关闭清空）：JSON 响应使用 JSONPath（匹配值输出为 2 空格缩进的 JSON 数组，采用官方占位符/提示，非法路径回退完整正文）；XML 响应使用 XPath 1.0（匹配节点/属性/文本/标量，采用官方占位符/提示）；JSON 按官方条件启用，XML/XPath 使用官方文案额外启用 | ✅ | — |
| 复制 / 下载响应 | ✅ | ✅ 复制 + 保存对话框下载 | ✅ | — |
| JSON/XML 折叠 | ✅ | ✅ 响应体折叠，样式同官方：行号右侧 ▾/▸ 标记，折叠行保留源码并以 ↤N↦（JSON 对象/数组的成员数）或 ↔ 占位，点标记或占位展开；JSON 按括号、XML/HTML 按标签（跳过注释/CDATA/属性引号、空元素），编辑区不折叠 | ✅ | — |
| 预览格式（HTML/图片/PDF 渲染） | ✅ | 按需求取消，仅保留源码视图 | ❌ | — |
| 响应 Headers 表 | ✅ | ✅ 对齐官方网格表：圆角带边框的 Name/Value 表格、表头行、1px 网格线、4px/8px 单元格内边距、奇数行斑马纹与 12px 文字，空列表不显示占位文案 | ✅ | — |
| Timeline（DNS/TCP/TLS/TTFB 分解） | ✅ | ✅ Timeline 标签页：方法/URL/状态/总耗时/大小 + 已发送 headers/body + 阶段耗时（DNS 解析、TCP 连接为发送前探测连接实测，等待响应含 TLS 握手与首字节，内容下载为读体耗时；每次发送新建连接，探测即真实建连开销） | ✅ | — |
| Tests / Assert 结果与日志 | ✅ | 🟡 官方 TestResults 布局："No tests found" 空态、Tests/Assertions 分组与 "Title (N), Passed: X, Failed: Y" 汇总、勾/叉图标；结果标签显示总数/失败数上标。脚本日志仅保留在运行数据中（暂无 Dev Tools 控制台） | 🟡 | — |
| 已发送请求预览 | ✅ | ✅ | ✅ | — |
| 响应 Cookies 查看 | ✅ | 🟡 官方响应区无 Cookies 标签（Cookie 在全局 Cookies 弹窗查看）；APICat 已移除额外 Cookies 标签以对齐官方标签集；集合 Cookie 罐在集合设置 → Settings 查看/清除 | 🟡 | S |
| 响应历史与行级对比 | —（APICat 扩展） | ✅ 在请求面板每次发送都会为该请求留存响应，写在集合内 `.bruno/response-history.json` 边车文件（与 Cookie 罐同级）：每请求保留最近 20 条，整个集合最多 120 条、正文合计 8 MB，单条正文超过 128 KB 截断并标记；History 标签按时间倒序列出（本地时间、官方成功/危险配色的状态、耗时），并记住选中的两行；选中两条显示行级 unified diff（`@@` 分块头、带新旧行号的 `-`/`+` 行、新增/删除行数、主题色底纹），选中一条显示该次响应正文；历史按请求文件关联，重启后仍可查看；Runner 运行与临时请求不记录 | ✅ | S |
| 响应标签页结构 | ✅ | ✅ Response / Headers（+计数）/ Timeline / Tests（+计数）按官方顺序，无 Cookies 与 Events 标签；SSE 事件显示在 Response 标签内；复制/保存示例/下载/清空操作位于标签行并采用官方提示文案，Clear response 清空当前响应；其后的 History 标签为 APICat 扩展（官方不保留响应历史）；按需求仅保留源码视图；响应区采用官方底色、`px-4` 左右内边距、1rem 标签内容间距与 1rem 底部内边距，正文铺满且无独立边框卡片，发送请求期间保留上一响应与标签行且不显示 "发送中…" 文案（首个请求仅显示加载图标），状态/耗时/大小采用官方 12px 字重，静态空态采用 150px 纸飞机图标、距顶部 20% 位置与左右两列快捷键布局；WebSocket 响应区沿用同一外框 | ✅ | S |

## 六、变量、脚本与测试

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 环境变量 | ✅ | ✅ 编辑器（Variables 表格） | ✅ | — |
| 密钥变量（secret） | ✅ | ✅ Secrets 页可增删改（值掩码 + 眼睛切换），内核解析/写出 `vars:secret`（`~` 为禁用，兼容官方格式）；值本身保存在加密的应用级存储中，不写进环境文件（见下文「环境密钥/加密存储」）；全局环境同样支持 | ✅ | S |
| 集合/文件夹变量 | ✅ | ✅ 设置对话框 Vars 页（pre/post）；变量侧栏可直接编辑 | ✅ | — |
| 变量侧栏（跨 scope 查看/编辑） | ✅ 2.x VariablesSidebar | ✅ 工具栏按钮右侧停靠面板：默认打开「请求中使用的变量」；两个标签均显示数量；分组标题对齐官方（Runtime Variable / Request Variable / Folder Variable / Collection Environment / Collection Variable / Global Environment / Process Env (.env) / Not defined），隐藏空分组，值就地编辑写回；「请求中使用的变量」按实际解析分组 + 未定义引用一键定义（官方可拖宽与跳转定义处，此处宽度可拖、无跳转；未对齐行内定义编辑器） | 🟡 | — |
| 单元格"设为变量"（Set as Variable） | ✅ 2.x | ✅ Params/Headers 行内 `{{}}` 按钮：目标范围下拉（请求/文件夹/集合/环境/全局）、密钥可选、自动替换为 `{{name}}`；官方支持编辑器内选区右键与脚本内 API 替换，此处为整行值 | 🟡 | — |
| 运行时变量 `bru.setVar/getVar` | ✅ | ✅ 会话内跨请求保留（侧栏可查看/编辑/删除） | ✅ | — |
| 前置/后置脚本、Tests、断言 | ✅ | ✅ | ✅ | — |
| `req` / `res` / `bru` 脚本 API | ✅ | 🟡 官方请求对象与 headerList 接口；可调用的 `res(...)` 查询取值、`getDataBuffer`、`setBody`、大小/头/耗时读取；`bru` 各作用域变量（对象保留点/方括号路径读取）、插值、`minifyJson`/`minifyXml`、`sleep`、`runner.stopExecution/skipRequest/setNextRequest(null 结束运行)`、`req.getExecutionMode()`（standalone/runner）、`bru.cookies`（get/one/all/count/has/find/filter/map/reduce/toObject、upsert/add/append/remove/delete/clear 与 `jar()` 的 getCookie/getCookies/setCookie/setCookies/hasCookie/deleteCookie/deleteCookies/clear，支持 host-only/Secure/expires 匹配、`{ name }` 别名与回调形式）、`bru.sendRequest`（URL 或 `{ url, method, headers, data, params, timeout, validateStatus }`；返回 axios 风格响应 status/statusText/headers/data/dataBuffer/size/responseTime；非 2xx 会 reject，除非 `validateStatus` 接受；支持回调形式；沿用集合代理、客户端证书与应用 TLS 策略，不使用集合 Cookie 罐；脚本在 async 函数内执行，脚本顶层可用 `await`）；缺失：`bru.runRequest`、`getTestResults`/`getAssertionResults`、OAuth2 凭据变量、`req.onFail` 回调、`Buffer` 全局对象 | 🟡 | L |
| 动态变量 / 插值 | ✅ | ✅ 官方 `{{$...}}` 模拟变量集合（timestamp/isoTimestamp/guid/randomUUID/人物/地址/公司/金融/日期/网络/系统/文件/lorem 等）、带循环保护的递归插值、对象点/方括号嵌套路径、JSON 请求体与 WebSocket JSON 动态变量值转义；另保留非官方 `$localTimestamp` 与 `$randomString` 别名 | ✅ | — |
| `expect` 断言 API | ✅ Chai 子集 | 🟡 基础子集 | 🟡 | S |
| `console` 日志 | ✅ | ✅ | ✅ | — |
| `require` 本地模块 / npm 包 | ✅ | ❌ 显式抛错不支持 | ❌ | L |
| Prompt 变量 `{{?name}}` | ✅ | ✅ 发送前弹窗询问（取消则不发送、未填置空、不持久化）、优先级最高、脚本经插值可解析；集合运行器跳过并标注（与官方一致）。官方取消会 reject 且 CLI 直接跳过，语义一致 | ✅ | — |
| `.env` 文件加载 | ✅ | ✅ 集合根 `.env*` 打开时读入 `{{process.env.X}}` 与脚本 `process.env`；环境编辑器列出/创建文件；变量侧栏只读展示 | ✅ | S |
| 全局环境（global environment） | ✅ | ✅ 应用级多命名环境 + 激活项（可执行文件旁的 `global-environments.toml`），环境选择器切换、管理对话框增删改名与编辑变量/密钥；插值优先级最低（官方顺序），Runner 与单发均生效；脚本 `getGlobalEnvVar/setGlobalEnvVar/deleteGlobalEnvVar/getAllGlobalEnvVars/hasGlobalEnvVar/getGlobalEnvName` 读写并自动落盘（官方 `extends` 继承与颜色标记未做） | 🟡 | — |
| 脚本沙箱/超时/权限 | ✅ | 🟡 独立线程与栈限制，无超时、无沙箱模式选项 | 🟡 | M |
| JS 沙箱模式设置（safe/standard/developer） | ✅ 2.x SecuritySettings | 无 | ❌ | S |
| Cookie Jar | ✅ | ✅ 按集合持久化（`.bruno/cookies.json`）；偏好设置的保存/发送 Cookie 开关生效；脚本通过官方 `bru.cookies` API（含 `jar()`）读写同一个 Cookie 罐 | ✅ | — |

## 七、集合、文件夹与环境管理

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 打开/新建集合 | ✅ | ✅ `.bru` 与 OpenCollection YAML 均可，**新建默认 YAML**（可取消勾选改用 `.bru`） | ✅ | — |
| 集合树 | ✅ | ✅ 官方文件夹/请求排序、行尾 `⋮` 菜单、点击集合/文件夹展开、激活标签自动展开祖先、空态 "+ Add request"、示例子行 | 🟡 | — |
| 新建文件夹/请求 | ✅ | ✅ | ✅ | — |
| 重命名/删除/克隆 | ✅ | ✅ 请求与文件夹均可，删除有确认对话框 | ✅ | — |
| 拖拽排序/跨文件夹移动 | ✅ | ✅ | ✅ | — |
| 右键菜单 | ✅ | ✅ | ✅ | — |
| 集合设置（Overview/Auth/Headers/Vars/Script/Tests/Proxy/Cert/Protobuf/Docs） | ✅ | 🟡 官方标签顺序 Overview/Headers/Vars/Auth/Script/Tests/Settings；Docs 移入 Overview；Headers/Vars 使用 Name/Value/Description 表格与 Bulk Edit，Script 有 Pre Request/Post Response 子标签；Settings 页合并 HTTP 版本（官方 Inherit（显示应用值）/ Auto / HTTP/1.1 / HTTP/2，写回 `requestSettings.http.httpVersion`）、Proxy、Client certificates 与 Cookies；仍为对话框 + 单个保存/取消而非官方主导航标签与分区保存；无 Presets/Protobuf/GraphQL 分区 | 🟡 | S |
| 文件夹设置 | ✅ | 🟡 官方标签 Headers/Script/Test/Vars/Auth/Docs/Settings，默认打开 Headers；Settings 页为文件夹 Tags；与集合同用对话框与全局保存/取消（无分区保存） | 🟡 | — |
| 集合搜索/过滤 | ✅ | ✅ 侧栏即时过滤位于标题下方：匹配请求名称与 URL，文件夹仅通过命中后代请求显示，实时匹配计数与命中高亮，搜索期折叠独立且查询变化时重置；另有全局搜索模态框（跨请求搜名称/URL/头/体，点击打开） | ✅ | — |
| 环境选择/编辑 | ✅ | ✅ 保存省略末尾空白占位行，删除环境前弹出确认 | ✅ | — |
| 在终端中打开 | ✅ | 无（内置终端已按需求移除） | ❌ | — |
| 全局环境 | ✅ | ✅ 见「变量、脚本与测试」的全局环境条目（应用级多环境、环境选择器与管理对话框） | ✅ | — |
| 环境密钥/加密存储 | ✅ | ✅ 值存放在集合之外的 `%APPDATA%\APICat\secrets.json`（集合路径 → 环境 → `{name, value}`，沿用官方存储结构），用 Windows DPAPI 加密并带官方 `$00:` 前缀；环境文件只保留密钥名（`vars:secret` / `secret: true`），打开集合时回填值，旧版 APICat 写入的明文值在下次保存时迁入存储，重命名/删除环境会跟随更新；其他 Windows 账号加密的值会被跳过而不是让集合加载失败 | ✅ | M |
| 多集合/本地工作区（ManageWorkspace 重命名/删除） | ✅ 2.x | 🟡 单集合激活；集合菜单可打开/新建并切换最近集合；切换时未保存请求可保存、放弃或取消；无工作区分组管理 | 🟡 | M |
| OpenCollection YAML 格式 | ✅ | ✅ 读写保留未建模字段 | ✅ | — |
| 集合格式迁移（.bru ↔ YAML） | ✅ | 按需求不做 | ❌ | — |
| `bruno.json` 元数据编辑 | ✅ | ✅ 集合设置 Overview：名称可编辑；格式（bruno.json / opencollection.yml）、version、type 就地展示 | ✅ | S |
| 集合级 headers/auth/scripts | ✅ | ✅ 设置界面可编辑 | ✅ | — |
| 生成集合文档 | ✅ | ✅ 每个入口（集合/文件夹/请求）都有 Markdown 与 HTML 两种导出：Markdown 含 Base URL、参数表（Name/Type/Required/Example/Description）、认证小节（密钥打码）、请求体与 JSON 字段表、响应示例汇总与响应体、cURL 示例；HTML 为内嵌 swagger-ui-dist 5.36.0 与 OpenAPI 3 spec 的单文件 Swagger UI 页面（离线可用、deepLinking、Try it out；导出时按当前环境解析 base URL，同路径同方法的多个接口各占一条 path） | ✅ | — |

## 八、GUI 运行器

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 运行集合/文件夹 | ✅ | ✅ 右键菜单直接运行，结果逐请求状态/失败数/耗时汇总 | ✅ | — |
| 运行配置（环境/迭代/延迟/数据文件） | ✅ | ✅ 运行前对话框：环境下拉、迭代次数、请求间延迟、CSV/JSON 数据文件选择；按目标自动恢复上次配置（保存在应用数据目录），命名预设保存在集合内 `.bruno/runner-presets.toml`（APICat 扩展文件，随集合移动或提交到 Git 后仍可用，集合内数据文件按相对路径记录，首次使用会把旧版应用数据目录里的预设自动迁移进来），可在对话框内保存/加载/删除预设；运行结束后可导出 JUnit XML、JSON 或 HTML 报告（Runner → 导出报告） | ✅ | M |
| 响应字段提取 | —（APICat 扩展） | ✅ 响应工具栏打开「响应字段」面板，支持 JSON/XML 正文搜索与选择字段、复制路径、添加断言行（`res.body...` / `res.xpath(...)`，XML 值保留类型）或提取响应后变量（`$res.body...` / `$res.xpath(...)`）；XML `res.xpath(...)` 断言与提取由 XPath 1.0 引擎求值 | ✅ | — |
| 请求选择面板 | ✅ | ✅ 运行对话框列出目标下的全部请求（文件夹在前，与官方 flatten 顺序一致）：勾选框、方法徽标、名称与文件夹路径、"{已选} of {总数} selected" 计数、全选/全不选、Reset（恢复选择与顺序）、上移/下移排序（CPUI 无拖拽排序，官方为拖拽手柄，属已知差异；选中项持久化也未做，每次打开默认全选）；只运行勾选项，并按列表顺序执行 | ✅ | M |
| 结果树/筛选/单请求重跑 | ✅ | ✅ 官方风格 "Filter by:" All/Passed/Failed/Skipped 按钮及计数；点击结果的状态码在右半打开该请求的响应（Response / Headers / Timeline / Tests 四个标签，右上角状态码/耗时/大小，未选中时显示「点击状态码查看响应」空态），正文复用请求页的高亮、折叠与 JSONPath/XPath 过滤并按响应缓存，不每帧重算；每条结果仍可单请求重跑（同环境，替换该条结果并重算计数；含 {{?prompt}} 变量的请求引导到请求页发送）；数据驱动运行仍按迭代平铺，重跑不带数据行 | ✅ | M |
| 停止/取消运行 | ✅ | ✅ Cancel Execution 按钮；结束后 Run Again | ✅ | — |
| CSV/JSON 数据驱动迭代 | ✅ | ✅ CSV（引号/转义/BOM）或 JSON 数组，每行注入变量跑一轮；总轮数 = 迭代次数 × 数据行数（官方选数据文件后以行数为准，此处为正交组合） | ✅ | M |
| 顺序/并行执行 | 仅顺序执行（循环里逐个 await） | ✅ 默认顺序执行，语义与官方一致；并发数 > 1 为 APICat 扩展：按批并行发送，结果仍按列表顺序排列，每批请求从该轮开始时同一份运行时变量起步，延迟、setNextRequest、stopExecution 仅在顺序模式生效，取消会把尚未开始的请求标记为跳过 | ✅ | M |

## 九、CLI（`bru`）

已按需求移除：不再提供独立 CLI 二进制（工作区仅 `apicat-core` + `apicat-gui`）。`apicat-core` 内保留 JSON/JUnit 报告生成与 RunOptions（delay/bail/insecure/timeout），供 Runner 与测试复用。

## 十、导入、导出与分享

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 导入 Postman 集合 | ✅ | ✅ 文件导入为 YAML 集合（脚本/前置流程不转换）；请求示例、API Key 认证与禁用行一并导入（GraphQL 体跳过） | 🟡 | S |
| 导入 Postman 环境 | ✅ | ✅ 文件导入到当前集合的 `environments/`，`type: secret` 转为密钥变量 | ✅ | S |
| 导入 OpenAPI / Swagger | ✅ | ✅ 本地文件或 HTTP/HTTPS URL（后台下载，HTTPS 忽略证书校验），OpenAPI 3 与 Swagger 2（`host`/`basePath`/`schemes`、`in: body`/`formData`）；本地 `#/components` `$ref` 自动解析；URL 导入在当前集合旁新建集合 | ✅ | S |
| 导入 Insomnia | ✅ | ✅ v4 资源树与 v5 集合树，文件夹/请求/查询与路径参数/头/体/Basic/Bearer 认证；环境数据按点号扁平化并合并子环境；`+json`/`+xml` 与 multipart 文件字段同样导入（脚本不转换） | 🟡 | M |
| 导入 HAR | —（APICat 扩展） | ✅ HAR 1.2 文件：方法、URL、查询行、头、体（JSON、form-urlencoded、含文件字段的 multipart、XML、文本；base64 体在确为文本时解码）以及从 `Authorization` 头解析出的 Basic/Bearer 认证；丢弃 HTTP/2 伪头与 `Content-Length`，按 HAR 页分文件夹，跳过非 http(s) 条目，二进制体不导入并在请求文档中注明，录制的响应不导入 | ✅ | S |
| 导入 WSDL | ✅ | 无 | ❌ | L |
| 导入 Bruno 集合 ZIP / 工作区 | ✅ | 无 | ❌ | M |
| 导出集合（Postman/OpenAPI 格式） | ✅ | ✅ Postman v2.1（请求/文件夹/变量/Basic、Bearer、API Key/体/多部分文件/示例含示例请求体）与 OpenAPI 3 YAML（服务器、参数、各体类型、认证、示例响应；禁用行用 `x-apicat-disabled`、多主机用 operation `servers`、重复方法/路径用 `x-apicat-variants` 保留） | 🟡 | M |
| 分享集合（ShareCollection） | ✅ 2.x | 无 | ❌ | S |
| 生成 HTML 文档站 | ✅ | ✅ 单文件 Swagger UI：内嵌 swagger-ui-dist 5.36.0 的 JS/CSS 与整份 OpenAPI 3 spec，无外部资源、离线可用；deepLinking 锚点、Try it out（base URL 按当前环境解析）、参数类型列、请求体字段表、按状态码分组的响应示例下拉；同路径同方法的接口各自成条，不会互相吞掉 | ✅ | — |

## 十一、Git 集成

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 初始化/状态/暂存/提交 | ✅ | ✅ 系统 git，后台线程执行 | ✅ | — |
| 拉取 / 推送 | ✅ | ✅ 后台执行，ahead/behind 展示；另有 Fetch（只取远端状态、不改工作区，完成后刷新 ahead/behind） | ✅ | — |
| Git 快捷键 | 官方键位表无 Git 动作（`keyMappings.js` 未包含） | ✅ 偏好设置 → 快捷键新增 PyCharm 风格 Git 分区：更新项目（`mod-t` → 拉取）、推送（`mod-shift-k`）、显示提交窗口（`Alt+0`/`⌘0`，打开 Git 窗口并聚焦提交信息框）、显示 Git 窗口（`Alt+9`/`⌘9`）、获取（默认未绑定，可自定义）；操作在后台线程执行并通过状态栏/Toast 反馈 | ✅ | S |
| 分支切换 | ✅ | 按需求不做（面板只读显示当前分支与 ↑↓ 计数） | ❌ | — |
| 可视化差异（diff） | ✅ | ✅ 点击变更文件展开该文件的 diff（增删行着色） | ✅ | S |
| 逐文件暂存/撤销/丢弃 | ✅ | ✅ 每行独立 Stage / Unstage / Discard（丢弃需确认；未跟踪文件不提供 Discard） | ✅ | S |
| 冲突解决 | ✅ | 🟡 检测未解决冲突并列出冲突文件，不自动解决 | 🟡 | L |
| Git 凭据管理 | ✅ | 无（依赖系统 git 凭据） | ❌ | M |
| .gitignore 处理 | ✅ | ✅ 新建集合（含导入建集合）写入官方默认 `.gitignore`（`# Secrets` / `.env*` / `node_modules` / `.DS_Store` / `Thumbs.db`），已存在则不动 | ✅ | S |

## 十二、Mock、AI 与商业功能

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 本地 Mock Server（路由/CRUD/延迟） | ✅ | 无 | ❌ | L |
| AI 助手（对话侧栏）/ AI 生成测试文档 | ✅ 2.x | 无 | ❌ | L |
| OpenAPI 规范同步（ApiSpec 面板） | ✅ 2.x | 无 | ❌ | L |
| App 预览（请求转应用界面） | ✅ 2.x | 无 | ❌ | L |
| 工作区/团队/SSO/密钥管理/审计 | ⚪ 商业 | — | ⚪ | — |

## 建议实施批次

已交付：UI 骨架（布局/多标签页/主题/状态栏/右键菜单/偏好/i18n）、集合管理（拖拽/克隆/重命名/设置/全局搜索）、认证全家桶、基础 Runner、Postman 与 OpenAPI 导入、Markdown 导出、Git 基础（状态/提交/拉取/推送）、SSE。GraphQL 已按需求移除（0.1.31）。

| 批次 | 内容 | 价值 | 估算 |
|---|---|---|---|
| ~~R1~~ | ✅ 已全部交付：secret 变量编辑、`.env` 加载、编辑器内查找、Toast（0.1.22）；JSON 折叠（0.1.33）；Timeline 分解 | 日常手感 | — |
| ~~R2~~ | ✅ 大部分已交付（0.1.23）：全局环境（含脚本 API 与官方优先级）、变量侧栏、Set as Variable、Prompt 变量；剩 JS 沙箱设置（安全模式选项） | 与官方 2.x 变量体验对齐 | — |
| ~~R3~~ | ✅ 已全部交付（0.1.22 起）：运行配置对话框、CSV/JSON 数据驱动；结果筛选与单请求重跑 | 测试工作流闭环 | — |
| ~~R4~~ | ✅ 已交付（0.1.24）：响应示例（`.bru` example 块 + 浏览/Try/删除）、临时请求、tags chips、Runner 标签筛选；剩官方示例独立编辑标签与侧栏子行 | 对齐官方 2.x 新交互 | — |
| ~~R5~~ | ✅ 大部分已交付（0.1.26）：Postman 环境、OpenAPI URL、Insomnia v4/v5、Postman/OpenAPI 导出、单文件 Swagger UI 文档（0.1.45 起）；剩分享集合、Bruno ZIP/工作区导入 | 生态与迁移 | — |
| ~~R6~~ | 🟡 已大部分交付（0.1.33–0.1.34）：单文件 diff、逐文件暂存/撤销/丢弃、冲突检测提示、Fetch；分支管理按需求不做；剩冲突自动解决与凭据管理 | 版本管理体验 | — |
| R7 | 🟡 已交付集合切换器：最近集合菜单、打开/新建入口、未保存更改保护；仍无工作区分组与管理 | 多集合日常切换 | — |
| ~~R8~~ | ✅ 已交付：WebSocket 请求（连接/断开、消息日志、保存消息、文档导出；Runner 按官方行为跳过） | 协议覆盖 | — |
| 长期 | Mock Server、AI、OpenAPI 同步、App 预览、Devtools | 高级能力 | 长期 |
