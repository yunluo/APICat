# 界面一致性对照（官方 v4.4.0 vs APICat）

对照方式：并排启动官方可执行版（`D:\GreenSoftware\bruno\Bruno.exe`，Electron）与 `dist\APICat.exe`（打开 `examples/demo-collection`），PrintWindow 截图比对；组件清单取自官方源码 `packages/bruno-app/src/components`。截图存于 `%TEMP%\opencode\ui-compare\`。

## 总体架构差异（最大差距）

| | 官方 | APICat |
|---|---|---|
| 顶层模型 | **工作区优先**：My Workspace → Overview / Environments 工作区标签，集合挂在工作区下 | **集合优先**：直接打开集合文件夹，无工作区概念 |
| 侧栏分区 | Collections 树 + **API Specs** + **Mock Servers**，底部 设置/帮助/通知/Ultimate 图标 | 集合 新建/打开/导入 + 搜索 + 请求树 + 底部环境选择器 |
| 状态栏 | 全局 Search、Cookies、Dev Tools、版本 | 消息、环境、请求数、布局切换、版本 |
| 空状态 | 居中图标 + 主行动按钮（Create Environment / Import Environment 等） | 纯文字提示 |

## 逐页面差距清单

| # | 页面/区域 | 官方 | APICat | 差距 | 优先级 |
|---|---|---|---|---|---|
| 1 | 请求标签条 | 标签适配宽度，无截断 | ✅ 已修复：标签条装入横向滚动容器（`scrollable_tabs`），窄窗口可滚动查看，请求/响应/集合设置标签均适用 | 已解决 | 高 |
| 2 | 全局搜索 | GlobalSearchModal：跨集合搜内容（URL/头/体） | ✅ 已实现：`Ctrl+Shift+F` / 侧栏搜索按钮打开弹窗，跨请求搜名称/URL/查询参数/头/体/变量/文档，点击结果打开请求 | 已解决（集合名/路径匹配未做） | 高 |
| 3 | 集合 Overview | 集合信息（Location/Version/请求数/环境数）+ Docs 并排 | ✅ 已实现核心：设置对话框 Overview 页签显示名称、位置（可复制路径）、请求/文件夹/环境统计；文档在独立 Docs 页签 | 基本对齐（无 Version 行、Docs 不并排） | 中 |
| 4 | 环境管理 | 工作区 Environments 标签：创建/导入/.env 文件区 | ✅ 已实现核心：环境对话框支持新建/重命名/删除 + 变量编辑 | 基本对齐（无 .env 文件区、导入） | 中 |
| 5 | 响应示例 | ResponseExample（2.0， examples 段） | 无（.bru 解析时丢弃 examples） | 响应示例查看/编辑 | 中 |
| 6 | 响应体呈现 | CodeMirror 高亮 + 折行控制 + 预览 | ✅ 已实现核心：JSON/XML/HTML 语法高亮（可开关）+ 图片响应内嵌预览（PNG/JPEG/WebP）；无 HTML 渲染（无 webview） | 基本对齐 | 中 |
| 7 | 表格批量编辑 | BulkEditor（粘贴多行/Excel） | 逐行 KV 编辑器 | 批量粘贴编辑 | 中 |
| 8 | Cookies 入口 | 状态栏 Cookies 弹窗（全局） | 集合设置→网络里查看/清除 | 状态栏快捷入口（功能已有） | 低 |
| 9 | 变量提示 | SetAsVariable 菜单、VariableScopeIcon | 无 | 右键设为变量 | 低 |
| 10 | 分享/迁移 | ShareCollection、MigrateCollectionToYml | 无 | 导出/分享 | 低 |
| 11 | 安全设置 | SecuritySettings（集合级） | 无 | 安全设置页 | 低 |
| 12 | Git 面板 | Git 组件（内嵌 Git 视图） | 无（git 命令集成在菜单） | Git 状态/提交面板 | 中 |
| 13 | 工作区 | WorkspaceHome/Sidebar/ManageWorkspace | 无 | 工作区模型（涉及存储结构） | P9/大 |
| 14 | API Specs | ApiSpecPanel/Tab（OpenAPI 管理） | 无 | P9/大 |
| 15 | Mock Servers | MockServer 组件 | 无 | P9/大 |
| 16 | AI 请求 | AiChatSidebar/AIAssist | 无 | P9/大（需 API key） |
| 17 | App 预览标签 | AppWebviewPane（webview 渲染) | 「应用」标签占位 | P9/大 |
| 18 | 编辑器 | CodeMirror：高亮/补全/折叠/查找 | 多行文本框 | 已知核心差距，分批补 |

## APICat 已有而官方没有/不同的点

- 响应区 **Events**（SSE 流）与 **Schema**（GraphQL 内省）标签：官方在独立面板，我们收进响应区，功能对应。
- 主题系统（JSON 主题文件、VS Code 配色导入）、三语界面：官方为英文 + 少量 i18n。
- 取消发送/取消 Runner 批次：官方 Runner 有停止，单请求取消入口不同。

## 建议排期（下一批起）

1. **请求标签条溢出修复**（高，纯 UI）
2. **全局搜索弹窗**（高，跨请求搜内容）
3. 集合 Overview 页 + 环境管理页（中）
4. 响应高亮/预览、BulkEditor（中）
5. 工作区/API Specs/Mock Servers/AI（P9，需先定存储模型）
