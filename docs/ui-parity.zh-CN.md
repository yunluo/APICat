# 界面一致性对照（官方 v4.4.0 vs APICat）

[English](ui-parity.md) | **简体中文**

对照方式：并排启动官方可执行版（`D:\GreenSoftware\bruno\Bruno.exe`，Electron）与 `dist\APICat.exe`（打开 `examples/demo-collection`），PrintWindow 截图比对；组件清单取自官方源码 `packages/bruno-app/src/components`。截图存于 `%TEMP%\opencode\ui-compare\`。

## 总体架构差异（最大差距）

| | 官方 | APICat |
|---|---|---|
| 顶层模型 | **工作区优先**：My Workspace → Overview / Environments 工作区标签，集合挂在工作区下 | **集合优先**：一次激活一个集合；标题栏集合菜单可打开/新建并切换最近集合，尚无工作区分组 |
| 侧栏分区 | Collections 树 + **API Specs** + **Mock Servers**，底部 设置/帮助/通知/Ultimate 图标 | 集合 新建/打开/导入 + 搜索 + 请求树 + 底部环境选择器 |
| 状态栏 | 全局 Search、Cookies、Dev Tools、版本 | 消息、环境、请求数、布局切换、版本 |
| 空状态 | 居中图标 + 主行动按钮（Create Environment / Import Environment 等） | 纯文字提示 |

## 逐页面差距清单

| # | 页面/区域 | 官方 | APICat | 差距 | 优先级 |
|---|---|---|---|---|---|
| 1 | 请求标签条 | 标签适配宽度，无截断 | ✅ 已修复：标签条装入横向滚动容器（`scrollable_tabs`），窄窗口可滚动查看，请求/响应/集合设置标签均适用 | 已解决 | 高 |
| 2 | 全局搜索 | GlobalSearchModal：跨集合搜内容（URL/头/体） | ✅ 已实现：`Ctrl+K` / 侧栏搜索按钮打开弹窗，跨请求搜名称/URL/查询参数/头/体/变量/文档，点击结果打开请求 | 已解决（集合名/路径匹配未做） | 高 |
| 3 | 集合 Overview | 集合信息（Location/Version/请求数/环境数）+ Docs 并排 | ✅ 已实现核心：设置对话框 Overview 页签显示名称、位置（可复制路径）、请求/文件夹/环境统计；文档在独立 Docs 页签 | 基本对齐（无 Version 行、Docs 不并排） | 中 |
| 4 | 环境管理 | 工作区 Environments 标签：创建/导入/.env 文件区 | ✅ 已实现核心：环境对话框支持新建/重命名/删除 + 变量/密钥编辑；`.env` 文件区列出并可创建集合根 `.env*` 文件 | 基本对齐（无环境导入） | 中 |
| 5 | 响应示例 | ResponseExample（2.0，examples 段） | ✅ 已实现：响应区书签保存请求/响应对（`.bru` 的 `example {}` 块 / YAML 的 `examples:` 数组）；Examples 标签列出，可 Try 与删除 | 基本对齐（无独立示例编辑标签与侧栏子行） | 中 |
| 6 | 响应体呈现 | CodeMirror 高亮 + 折行控制 + 预览 | ✅ 已实现核心：JSON/XML/HTML/JavaScript 高亮 + 格式切换（8 种，含 YAML/Raw/Hex/Base64）+ JSON/XML/YAML 折叠；按需求仅保留源码视图（渲染预览已移除） | 基本对齐（无 HTML 渲染/预览） | 中 |
| 7 | 表格批量编辑 | BulkEditor（粘贴多行/Excel） | ✅ 已实现：Params/Headers 纯文本 Bulk Edit（每行一个 `name:value`，`//` 禁用该行） | 已解决 | 中 |
| 8 | Cookies 入口 | 状态栏 Cookies 弹窗（全局） | 集合设置→网络里查看/清除；无状态栏快捷入口 | 状态栏快捷入口（功能已有） | 低 |
| 9 | 变量提示 | SetAsVariable 菜单、VariableScopeIcon | ✅ 已实现：Params/Headers 行内 `{{}}` 按钮设为变量（范围下拉 / 可选密钥 / 自动替换为 `{{name}}`）；变量侧栏「请求中使用的变量」可一键设为变量 | 已解决（整格值，无编辑器选区右键菜单） | 低 |
| 10 | 分享/迁移 | ShareCollection、MigrateCollectionToYml | 无 | 导出/分享 | 低 |
| 11 | 安全设置 | SecuritySettings（集合级） | 无 | 安全设置页 | 低 |
| 12 | Git 面板 | Git 组件（内嵌 Git 视图） | ✅ 已实现：变更文件、逐文件暂存/撤销/丢弃（丢弃需确认）、增删行着色 diff、fetch/pull/push、冲突提示、忙碌提示；按需求不做分支管理 | 已解决（冲突仅提示，手工解决） | 中 |
| 13 | 工作区 | WorkspaceHome/Sidebar/ManageWorkspace | 🟡 最近集合切换已实现；无工作区分组/重命名/删除 | 工作区模型与存储管理 | 低/中 |
| 14 | API Specs | ApiSpecPanel/Tab（OpenAPI 管理） | 无 | P9/大 |
| 15 | Mock Servers | MockServer 组件 | 无 | P9/大 |
| 16 | AI 请求 | AiChatSidebar/AIAssist | 无 | P9/大（需 API key） |
| 17 | App 预览标签 | AppWebviewPane（webview 渲染） | 「应用」标签占位 | P9/大 |
| 18 | 编辑器 | CodeMirror：高亮/补全/折叠/查找 | ✅ 已实现核心：自绘代码编辑器（语法高亮、行号、软折行、光标/选区/点击精确对齐、`Ctrl+F` 悬浮查找条、撤销重做、双击选词/三击选行） | 基本对齐（无补全、编辑区无折叠） | 中 |

## APICat 已有而官方没有/不同的点

- 响应区 **Events**（SSE 流）标签：官方在独立面板，我们收进响应区，功能对应。
- 主题系统（JSON 主题文件、VS Code 配色导入）、三语界面：官方为英文 + 少量 i18n。
- Runner 批次取消：运行器有 Cancel 按钮；单请求取消按钮已按需求移除。

## 建议排期（下一批起）

1. 编辑器补全（CodeMirror 级别）
2. 冲突自动解决与 Git 凭据管理
3. 长期：工作区分组管理、Mock Server、AI、OpenAPI 同步、App 预览、Devtools
