# v0.1.85

- 响应工具栏新增「响应字段」面板，支持 JSON/XML 字段搜索、复制路径、添加断言行或提取响应后变量。
- Runner 按目标记住上次配置，支持保存/加载/删除命名预设，并可导出 JUnit XML、JSON 或 HTML 运行报告。
- multipart 与 File/Binary 请求体支持系统文件选择器、文件 chip 与拖拽文件。
- 新增 Cookie 管理器与官方 `bru.cookies` 脚本 API（含 `jar()`），读写集合 Cookie 罐；后置脚本可读取当前响应设置的 Cookie。
- 修复 Cookie 主机/端口匹配、Secure/expires/host-only 规则、XML 命名空间 XPath 路径、响应字段占位行以及 Runner 环境/预设错误处理。

# v0.1.84

- 请求、集合与文件夹 Docs 支持在渲染后的 Markdown 预览中直接可视化编辑，修改仍以 Markdown 保存。
- 快捷键新增参考 PyCharm 的 Git 操作：更新项目 `Ctrl+T`、推送 `Ctrl+Shift+K`、显示提交窗口 `Alt+0`（macOS `Cmd+0`）、显示 Git 窗口 `Alt+9`（macOS `Cmd+9`）；全局搜索保留 `Ctrl+K`，快捷键标签按平台显示。
- 加强 Windows、macOS 与 Linux 的路径处理和 32 位算术兼容性；参数表格勾选框居中并保留表头边框，移除发送中提示并绘制窗口顶部边框，Docs 工具栏按当前字体测量宽度。

# v0.1.83

- 新增 Windows（x86、x64、ARM64）、Linux（x86、x64、ARM64）和 macOS（Intel x64、Apple Silicon ARM64）的构建与发布包。

# v0.1.82

- 优化参数表格及相关行中的勾选框居中对齐。
