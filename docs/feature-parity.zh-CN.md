# APICat 功能对照清单

[English](feature-parity.md) | **简体中文**

> 对照基准：官方 Bruno 2.x（`D:\DOWNLOAD\Compressed\bruno-main`，2026-12 快照，`packages/bruno-app`）
> 当前实现：Rust 工作区 0.1.73（2026-12-20：评审发现的界面修复——右键菜单（请求标签、侧栏行、+ 按钮、环境行）按 cpui 要求每帧声明，弹出后不再闪没；集合/文件夹设置对话框真正能打开（此前从未 open 对话框 key）；裸复选框不再与标题或上一个行内部件挤在同一行；此前，0.1.72，2026-12-20：发布流水线将 exe 打包为 `APICat-<tag>-windows-x64.zip`，包内一层同名顶层目录，artifact 与 Release 附件均带版本与架构标识；此前，0.1.71，2026-12-20：内部命名全面更名 APICat——crate 更名为 `apicat-core` / `apicat-gui`，应用结构体、内置主题 id（旧 `bruno-*` id 经别名继续解析）、OpenAPI 导出扩展字段 `x-apicat-*`、脚本运行时内部标识与测试夹具一并更名，官方格式引用保留原 bruno 名称；可执行文件嵌入由 workspace 版本生成的 VERSIONINFO 资源，文件属性即可识别版本；此前，0.1.70，2026-12-20：HTTP/2 模式接收窗口提升为每流 4MB、每连接 8MB（与官方 Bruno 同值），大响应下载不再被流量控制卡慢；此前，0.1.69，2026-12-20：布局稳定修复——状态栏不再显示发送提示，旁边控件不再位移；发送期间保留上一轮响应与标签页结构，仅在标题行显示"发送中…"，不再闪现空状态，折叠状态待新响应落地才失效；此前，0.1.68，2026-12-19：全面性能优化——HTTP Client 连同 TLS 上下文与连接池按连接配置缓存复用（不再每次发送重建），Timeline 探测每次发送只跑一次、超时改为按请求应用；侧栏按引用渲染集合并收集动作，不再每帧深拷贝整棵树；代码编辑器按文档缓存行、高亮、折行布局与缩进步长，撤销改为字节区间差量；响应体的格式化、高亮、折叠与行过滤按响应缓存一份，完成的运行通过 Arc 共享；SSE 解析器增量扫描不再重扫缓冲区；循环引用变量不再栈溢出，变量解析只处理仍含占位符的值；断言正则按模式只编译一次；认证重试各腿不再重复 DNS/TCP 探测；`next_seq` 免全量解析读取 seq、`.bru` 文件只解析一遍、启动排序每个名字只小写一次；全局搜索、主题加载与 Bulk 编辑每变更一次执行而非每帧执行；响应与 WebSocket 面板移除每帧克隆；此前：对齐 API 表格标题与输入框、修复侧栏较长请求方法名换行，并改用方形任务栏图标；此前：加宽标题栏与 Windows 图标中的猫 Logo；GitHub Actions 只构建并发布 Windows x64；修复嵌套仓库 Git 测试夹具；视觉复查后恢复默认亮/暗主题原配色、标题栏品牌样式与侧栏行尾 `⋮` 菜单按钮（撤销 0.1.59 的 WCAG 配色调整）；修复集合位于更大仓库子目录时的 Git 暂存；修复响应体折叠标记无法点击；示例集合已改为 httpbin 全套端点测试；此前：界面评审 P2 打磨：编辑器当前行高亮、缩进参考线与续行悬挂缩进，Send/Save 文案稳定，响应过滤框加宽，勾选与日志箭头统一用 CPUI 图标，状态栏点击目标放大到 32px，`.bru` 补上 `maxRedirects` 写回；此前：界面评审修复：补齐 i18n 覆盖、查找条按出现次数计数并支持 Enter/Esc、状态栏与占位行清理、隐藏 `.bruno`、菜单分组、标签页自适应；此前：文档拆分为英文默认 + 中文副本、GitHub Actions 按 `v*` 标签测试/编译/发布 Release、Git 弹窗清单与跳动修复；此前：标题栏/状态栏重排、界面缩放、代码字体、悬浮查找条、emoji 猫图标；再前一日：快捷键可自定义、自动保存、Body 校验、自绘代码编辑器、Git 增强（变更文件/diff/fetch，不含分支管理）；产品名为 APICat，`%APPDATA%` 数据目录自动迁移；HTTPS 可用但忽略证书与主机名校验；体积约 25 MB；设置与全局环境为可执行文件旁的 TOML）
> 图例：✅ 已对齐　🟡 可用但与官方有差距　❌ 未实现　⚪ 商业/暂不考虑
> 复杂度：S ≈ 1 天内　M ≈ 1–3 天　L ≈ 1 周以上（单人估算，含测试）

## 一、桌面框架与界面

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 无边框窗口 + 自定义标题栏 | ✅ | ✅ 无边框自定义标题栏：左侧 ☰ 应用菜单 + 集合下拉（含打开/新建、最近集合切换与当前集合操作），中间 🐱 emoji 与标题（emoji 字体直接当 logo，不用图片），右侧偏好 / 主题 / 历史 / 窗口按钮；原集合工具栏已并入标题栏与状态栏 | ✅ | — |
| 多请求标签页 | ✅ | ✅ 多开、脏标记关闭确认、右键 Close/Close others/Close all、固定（pin，固定后关闭被跳过）、Ctrl+Shift+[ / Ctrl+Shift+] 切换、标签放不下时出现 ">>" 溢出菜单 | ✅ | S |
| 请求/响应布局（左右/上下、可折叠） | ✅ | ✅ 左右可切换（偏好设置 + 状态栏按钮），分栏宽度可调 | ✅ | S |
| 左侧集合栏（树、搜索、折叠） | ✅ | ✅ | ✅ | — |
| 集合/请求拖拽排序与移动 | ✅ | ✅ 拖入文件夹/拖回根节点/同层排序/插到请求前后 | ✅ | — |
| 多选与批量操作 | ✅ | 无 | ❌ | M |
| 右键菜单（集合/文件夹/请求/标签） | ✅ | ✅ 完整（打开/运行/克隆/复制/粘贴/重命名/复制 URL/在文件夹中显示/设置/删除）+ 行尾 `⋮` 菜单（打开后保持，不随鼠标移开消失） | ✅ | — |
| 状态栏（环境、缩放、通知） | ✅ | ✅ 左端环境下拉；右端依次为变量侧栏 / 运行器 / Git 按钮、请求计数、布局切换、界面缩放（− 百分比 +，点百分比回到 100%）、版本号；通知为状态文字 + 右下角 Toast | ✅ | — |
| 命令面板（Ctrl+K） | ✅ | 按需求不做（Ctrl+K 已绑全局搜索） | ❌ | — |
| 快捷键体系 | ✅ | ✅ 18 个可自定义动作（官方分区：标签/侧栏/请求/集合与环境/搜索/其它），默认键跟官方 Windows 版；偏好页可录入改键、冲突检测、行级与全部重置，存 settings.toml；Ctrl+F（编辑器查找）与 Ctrl+Tab± 为固定键 | ✅ | — |
| 主题（亮/暗/系统 + 强调色） | ✅ | ✅ 22 套内置 + 自定义主题文件 + VS Code 主题导入 + 切换淡入 | ✅ | — |
| 字体、字号、界面缩放 | ✅ | 🟡 字号滑条 12–16px；界面缩放 80%–150%（改了立即生效，存 settings.toml，也可在状态栏用 − 百分比 + 调）；代码字体下拉只列系统已安装的等宽字体，CPUI 只在启动时加载字体，所以重启后生效；无界面字体族选择 | 🟡 | S |
| Toast 通知 | ✅ | ✅ 右下角通知（成功绿/错误红，自动消失），与状态栏并存 | ✅ | — |
| 欢迎页 / 最近集合 | ✅ | ✅ | ✅ | — |
| 偏好设置页面 | ✅ | ✅ General（语言/启动行为/历史清空）、Themes、Display、Key bindings、About 五页 | ✅ | — |
| 多语言 i18n | ✅ | ✅ English / 简体中文 / 繁體中文 / 跟随系统，切换实时生效 | ✅ | — |
| 自动更新 | ✅ | 无 | ❌ | L |
| 遥测/隐私开关 | ✅ | 无遥测，也无开关界面 | 🟡 | S |
| 开发者工具（Console/Network/Terminal/Performance） | ✅ Devtools | 无（脚本 console 日志在响应 Tests 面板显示） | ❌ | M |

## 二、协议与请求类型

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| HTTP/1.1 | ✅ | ✅ reqwest | ✅ | — |
| HTTP/2 | ✅ | ✅ 集合设置可选 auto / HTTP/1.1 / HTTP/2，兼容官方 `http.version`；支持 h2c 与 TLS | ✅ | — |
| GraphQL（查询 + 变量） | ✅ | ❌ 按需求移除；旧 `.bru` 文件兼容读取（body 打开为空），YAML graphql 条目跳过 | ❌ | — |
| GraphQL Schema 内省 / 文档浏览器 | ✅ | ❌ 随 GraphQL 一并移除 | ❌ | — |
| gRPC（unary + streaming + proto） | ✅ | 无（按需求明确不做） | ❌ | — |
| WebSocket | ✅ | ✅ `meta type: ws` / YAML `type: websocket`；连接/断开、主发送自动连接并发送选中消息（`selected` 持久化）、变量插值、消息记录、保存消息与 Prettify、Headers/Auth/Settings（握手超时 0=不超时、保活）、响应 消息/请求头 标签（101 与握手头）、关闭码（1000/对端码）与错误级事件、多值子协议合并；批量 Runner 与 Postman/OpenAPI 导出跳过（与官方一致） | 🟡 | M |
| SSE / EventSource | ✅ | ✅ 自动识别 `text/event-stream`，Events 标签页实时流 | ✅ | — |
| SOAP / WSDL | ✅ 导入并请求 | 无 | ❌ | L |

## 三、请求编辑器

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 方法 + URL + 发送 | ✅ | ✅ | ✅ | — |
| Query 参数表 | ✅ | ✅ | ✅ | — |
| Path 参数表 | ✅ | ✅（`:name` 替换） | ✅ | — |
| Headers 表 | ✅ | ✅ | ✅ | — |
| Body 8 种模式（官方 9 种去掉 GraphQL） | ✅ | ✅ 全部 | ✅ | — |
| 表格批量编辑（BulkEditor） | ✅ | ✅ Params/Headers 纯文本批量编辑模式 | ✅ | — |
| 表单 / multipart / 文件体 | ✅ | 🟡 multipart 表有 Key / Value / Content-Type / Description 列：文件在 value 里写 `@file(路径)`（多个用 `|` 分隔），类型填 Content-Type 列；File / Binary 表直接填路径与类型。没有文件选择器 chips | 🟡 | M |
| Body 格式化/校验 | ✅ | ✅ JSON 多行 Prettify、XML 格式化（同名元素合到一行，其余按缩进换行）+ 实时语法校验（JSON 报行列，XML 报标签嵌套错误），错误在编辑区下方红字提示 | ✅ | — |
| Auth 标签 | ✅ | ✅ 12 种模式（含继承） | ✅ | — |
| Vars 独立标签 | ✅ | ✅ Vars 独立标签：Pre Request 与 Post Response 两个表格 | ✅ | — |
| Script 标签（前置/后置） | ✅ | ✅ Script 标签内 Pre Request / Post Response 子标签 | ✅ | — |
| Assert 独立标签 | ✅ | ✅ Assert 独立标签 | ✅ | — |
| Tests 标签 | ✅ | ✅ | ✅ | — |
| Docs 标签 | ✅ | ✅ Markdown 渲染/编辑切换 | ✅ | — |
| 响应示例（ResponseExample） | ✅ 2.x | ✅ 响应区书签把请求/响应对存为示例，按官方格式写入（`.bru` 的 `example {}` 块 / YAML 的 `examples:` 数组）；Examples 标签列出、Try（临时请求发送）、删除。官方另有独立示例编辑标签与侧栏子行，此处为请求内标签列表 | 🟡 | — |
| 临时请求（不落盘先发再存） | ✅ 2.x Transient | ✅ 标签栏 `+` 新建（临时目录 `Untitled N`），Ctrl+S 选文件夹落盘，关闭即删临时文件；示例 Try 复用该通道 | ✅ | — |
| App 标签（2.0 应用预览） | ✅ | 无 | ❌ | L |
| Settings 标签 | ✅ | ✅ 超时/重定向/TLS/URL 编码 + tags chips | ✅ | — |
| 请求标签/标签过滤 | ✅ | ✅ Settings 页 chips 编辑（回车添加/X 移除/逗号批量），集合与文件夹 tags 级联（`.bru` `meta.tags` / YAML `info.tags`）；Runner 对话框 Include/Exclude 筛选（官方语义）；侧栏按标签筛选官方也未做 | ✅ | — |
| 请求级代理 / 客户端证书 | ✅ | 🟡 集合级 ✅（Network 标签页），请求级无字段 | 🟡 | M |
| 代码编辑器（补全/折叠/查找） | ✅ CodeMirror | 🟡 自绘编辑区（照 Winc 的折行表做法）：语法高亮、行号、软折行、光标/选区/点击精确对齐，Ctrl+F 悬浮查找条（浮在编辑区右上角，不挤压代码）、Ctrl+Z/Ctrl+Y 撤销重做、Ctrl+A/C/X/V、双击选词/三击选行；无补全 | 🟡 | S |
| 请求克隆/重命名/删除 | ✅ | ✅ 请求与文件夹均可 | ✅ | — |
| 发送/取消/超时 | ✅ | 🟡 Runner 可取消；单请求取消按钮已按需求移除，超时支持 | 🟡 | S |
| Cookie 管理 | ✅ | 🟡 按集合持久化，集合设置 Network 页查看/清除 | 🟡 | S |

## 四、认证

| 模式 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| Inherit / None / Basic / Bearer / API Key | ✅ | ✅ | ✅ | — |
| Digest | ✅ | ✅ 401 质询重试 | ✅ | — |
| NTLM | ✅ | ✅ NTLMv2 三次握手 | ✅ | — |
| OAuth 1.0 | ✅ | ✅ HMAC-SHA1/SHA-256/PLAINTEXT；字段键用官方 `.bru` 拼写（snake_case），旧 camelCase 文件读取时自动归一 | ✅ | — |
| OAuth 2.0（授权码/客户端凭证/隐式/密码） | ✅ | 🟡 客户端凭证 / 密码授权；令牌缓存键含 client_secret，凭证变更即重取 | 🟡 | L |
| AWS Signature v4 / WSSE / Akamai EdgeGrid | ✅ | ✅ | ✅ | — |
| 集合/文件夹级认证 + 继承 | ✅ | ✅ 设置界面可编辑，内核解析继承 | ✅ | — |
| OAuth2 令牌缓存/刷新 | ✅ | 🟡 进程内缓存（expires_in），无刷新令牌 | 🟡 | M |
| 客户端证书 | ✅ | ✅ 集合级 PFX / PKCS#8 PEM 按域名选择；服务端证书与主机名校验始终忽略（内网自签名可直接使用） | 🟡 | — |

## 五、响应查看

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 状态码 / 耗时 / 大小 | ✅ | ✅ | ✅ | — |
| 响应体展示（行号+高亮+格式切换） | ✅ | ✅ JSON/HTML/XML/JavaScript/YAML/Raw/Hex/Base64，源码视图；YAML 按 `text/yaml` 等 Content-Type 自动识别 | ✅ | — |
| 响应内搜索/过滤 | ✅ | ✅ 按行过滤 + 匹配计数 | ✅ | — |
| 复制 / 下载响应 | ✅ | ✅ 复制 + 保存对话框下载 | ✅ | — |
| JSON/XML 折叠 | ✅ | ✅ 响应体折叠，样式同官方：行号右侧 ▾/▸ 标记，折叠行保留源码并以 ↤N↦（JSON 对象/数组的成员数）或 ↔ 占位，点标记或占位展开；JSON 按括号、XML/HTML 按标签（跳过注释/CDATA/属性引号、空元素）、YAML 按缩进，编辑区不折叠 | ✅ | — |
| 预览格式（HTML/图片/PDF 渲染） | ✅ | 按需求取消，仅保留源码视图 | ❌ | — |
| 响应 Headers 表 | ✅ | ✅ | ✅ | — |
| Timeline（DNS/TCP/TLS/TTFB 分解） | ✅ | ✅ Timeline 标签页：方法/URL/状态/总耗时/大小 + 已发送 headers/body + 阶段耗时（DNS 解析、TCP 连接为发送前探测连接实测，等待响应含 TLS 握手与首字节，内容下载为读体耗时；每次发送新建连接，探测即真实建连开销） | ✅ | — |
| Tests / Assert 结果与日志 | ✅ | ✅ | ✅ | — |
| 已发送请求预览 | ✅ | ✅ | ✅ | — |
| 响应 Cookies 查看 | ✅ | ✅ 响应区 Cookies 标签：逐条列出 set-cookie 的名称、值与属性（Path/Expires 等）；集合设置里另有 Cookie 罐管理 | ✅ | S |
| 响应标签页结构 | ✅ | ✅ Response/Headers/Cookies/Timeline/Tests，SSE 流增加 Events——与官方一致；按需求仅保留源码视图 | ✅ | S |

## 六、变量、脚本与测试

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 环境变量 | ✅ | ✅ 编辑器（Variables 表格） | ✅ | — |
| 密钥变量（secret） | ✅ | ✅ Secrets 页可增删改（值掩码 + 眼睛切换），内核解析/写出 `vars:secret`（`~` 为禁用，兼容官方格式）；全局环境同样支持 | ✅ | S |
| 集合/文件夹变量 | ✅ | ✅ 设置对话框 Vars 页（pre/post）；变量侧栏可直接编辑 | ✅ | — |
| 变量侧栏（跨 scope 查看/编辑） | ✅ 2.x VariablesSidebar | ✅ 工具栏按钮右侧停靠面板：运行时/请求/各文件夹/环境/集合/全局/进程环境按优先级分组，值就地编辑写回；「请求中使用的变量」视图按实际解析分组 + 未定义引用一键定义（官方可拖宽与跳转定义处，此处宽度可拖、无跳转） | 🟡 | — |
| 单元格"设为变量"（Set as Variable） | ✅ 2.x | ✅ Params/Headers 行内 `{{}}` 按钮：目标范围下拉（请求/文件夹/集合/环境/全局）、密钥可选、自动替换为 `{{name}}`；官方支持编辑器内选区右键与脚本内 API 替换，此处为整行值 | 🟡 | — |
| 运行时变量 `bru.setVar/getVar` | ✅ | ✅ 会话内跨请求保留（侧栏可查看/编辑/删除） | ✅ | — |
| 前置/后置脚本、Tests、断言 | ✅ | ✅ | ✅ | — |
| `expect` 断言 API | ✅ Chai 子集 | 🟡 基础子集 | 🟡 | S |
| `console` 日志 | ✅ | ✅ | ✅ | — |
| `require` 本地模块 / npm 包 | ✅ | ❌ 显式抛错不支持 | ❌ | L |
| Prompt 变量 `{{?name}}` | ✅ | ✅ 发送前弹窗询问（取消则不发送、未填置空、不持久化）、优先级最高、脚本经插值可解析；集合运行器跳过并标注（与官方一致）。官方取消会 reject 且 CLI 直接跳过，语义一致 | ✅ | — |
| `.env` 文件加载 | ✅ | ✅ 集合根 `.env*` 打开时读入 `{{process.env.X}}` 与脚本 `process.env`；环境编辑器列出/创建文件；变量侧栏只读展示 | ✅ | S |
| 全局环境（global environment） | ✅ | ✅ 应用级多命名环境 + 激活项（可执行文件旁的 `global-environments.toml`），环境选择器切换、管理对话框增删改名与编辑变量/密钥；插值优先级最低（官方顺序），Runner 与单发均生效；脚本 `getGlobalEnvVar/setGlobalEnvVar/deleteGlobalEnvVar/getAllGlobalEnvVars/hasGlobalEnvVar/getGlobalEnvName` 读写并自动落盘（官方 `extends` 继承与颜色标记未做） | 🟡 | — |
| 脚本沙箱/超时/权限 | ✅ | 🟡 独立线程与栈限制，无超时、无沙箱模式选项 | 🟡 | M |
| JS 沙箱模式设置（safe/standard/developer） | ✅ 2.x SecuritySettings | 无 | ❌ | S |
| Cookie Jar | ✅ | ✅ 按集合持久化（`.bruno/cookies.json`） | ✅ | — |

## 七、集合、文件夹与环境管理

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 打开/新建集合 | ✅ | ✅ `.bru` 与 OpenCollection YAML 均可，**新建默认 YAML**（可取消勾选改用 `.bru`） | ✅ | — |
| 集合树 | ✅ | ✅ | ✅ | — |
| 新建文件夹/请求 | ✅ | ✅ | ✅ | — |
| 重命名/删除/克隆 | ✅ | ✅ 请求与文件夹均可，删除有确认对话框 | ✅ | — |
| 拖拽排序/跨文件夹移动 | ✅ | ✅ | ✅ | — |
| 右键菜单 | ✅ | ✅ | ✅ | — |
| 集合设置（Overview/Auth/Headers/Vars/Script/Tests/Proxy/Cert/Protobuf/Docs） | ✅ | 🟡 Overview/Headers/Auth/Vars/Script/Tests/Docs/Network（代理/证书/Cookie/HTTP 版本合一）；无 Protobuf 段 | 🟡 | S |
| 文件夹设置 | ✅ | ✅ 与集合共用（Overview/Headers/Auth/Vars/Script/Tests/Docs），Network 仅集合 | ✅ | — |
| 集合搜索/过滤 | ✅ | ✅ 侧栏即时过滤 + 全局搜索模态框（跨请求搜名称/URL/头/体，点击打开） | ✅ | — |
| 环境选择/编辑 | ✅ | ✅ | ✅ | — |
| 在终端中打开 | ✅ | 无（内置终端已按需求移除） | ❌ | — |
| 全局环境 | ✅ | ✅ 见「变量、脚本与测试」的全局环境条目（应用级多环境、环境选择器与管理对话框） | ✅ | — |
| 环境密钥/加密存储 | ✅ | 无 | ❌ | M |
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
| 运行配置（环境/迭代/延迟/数据文件） | ✅ | ✅ 运行前对话框：环境下拉、迭代次数、请求间延迟、CSV/JSON 数据文件选择 | ✅ | M |
| 结果树/筛选/单请求重跑 | ✅ | ✅ 结果按名称或 passed / failed / skipped 筛选；每条结果可单请求重跑（同环境，替换该条结果并重算计数；含 {{?prompt}} 变量的请求引导到请求页发送）；数据驱动运行仍按迭代平铺，重跑不带数据行 | 🟡 | M |
| 停止/取消运行 | ✅ | ✅ Cancel 按钮 | ✅ | — |
| CSV/JSON 数据驱动迭代 | ✅ | ✅ CSV（引号/转义/BOM）或 JSON 数组，每行注入变量跑一轮；总轮数 = 迭代次数 × 数据行数（官方选数据文件后以行数为准，此处为正交组合） | ✅ | M |
| 顺序/并行执行 | ✅ | ✅ 顺序执行 | 🟡 | M |

## 九、CLI（`bru`）

已按需求移除：不再提供独立 CLI 二进制（工作区仅 `apicat-core` + `apicat-gui`）。`apicat-core` 内保留 JSON/JUnit 报告生成与 RunOptions（delay/bail/insecure/timeout），供 Runner 与测试复用。

## 十、导入、导出与分享

| 功能 | 官方 | 当前 | 状态 | 复杂度 |
|---|---|---|---|---|
| 导入 Postman 集合 | ✅ | ✅ 文件导入为 YAML 集合（脚本/前置流程不转换）；请求示例、API Key 认证与禁用行一并导入（GraphQL 体跳过） | 🟡 | S |
| 导入 Postman 环境 | ✅ | ✅ 文件导入到当前集合的 `environments/`，`type: secret` 转为密钥变量 | ✅ | S |
| 导入 OpenAPI / Swagger | ✅ | ✅ 本地文件或 HTTP/HTTPS URL（后台下载，HTTPS 忽略证书校验），OpenAPI 3 与 Swagger 2（`host`/`basePath`/`schemes`、`in: body`/`formData`）；本地 `#/components` `$ref` 自动解析；URL 导入在当前集合旁新建集合 | ✅ | S |
| 导入 Insomnia | ✅ | ✅ v4 资源树与 v5 集合树，文件夹/请求/查询与路径参数/头/体/Basic/Bearer 认证；环境数据按点号扁平化并合并子环境；`+json`/`+xml` 与 multipart 文件字段同样导入（脚本不转换） | 🟡 | M |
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
