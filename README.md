# Grep Console for OpenIDEA

[English](README.en.md)

按正则给 OpenIDEA 的运行/调试控制台输出上色，对标 IntelliJ IDEA 的 Grep
Console：可以给整行或匹配文本设置前景色、背景色，以及加粗、斜体、下划线、
删除线和变暗。规则在工具窗口中编辑，带实时预览、预设、导入导出、选中即高亮
命令和日志文本过滤。

![规则编辑器](screenshots/rules.png)

## 功能

- **控制台高亮**：通过 OpenIDEA API 1.12 的 `host::set_console_rules`，由 IDE
  为运行/调试控制台的 stdout/stderr 逐行上色。首条命中的启用整行规则决定整行
  样式；仅匹配规则叠加在命中文本上，重叠处先声明者优先。
- **规则编辑器**：新建、复制、删除、上移/下移、启用/禁用、迷你测试框、5 种文本
  样式，以及四个颜色字段——**前景色**、**背景色**、**状态栏**、**控制台**。
  新建规则默认整行匹配。
- **灵活的颜色值**：每个字段支持 HEX（`#ff0000` 或 `#f00`）、`rgb(r,g,b)` 或调色板
  名称；HEX/RGB 值在下发前会映射到最接近的 ANSI 调色板色，因为控制台 API
  只接受调色板名称。
- **预设**：日志级别、Spring Boot、SQL（MyBatis —— 预编译 / 参数 / 结果表头）、
  HTTP 状态码。所有预设规则默认整行。
- **预览页**：用当前规则渲染真实示例日志，并支持「使用选区」。
- **过滤页**：粘贴文本（或取编辑器选区），按正则保留/排除行，保留原始行号并
  高亮命中内容。

![日志过滤](screenshots/filter.png)

- **导入/导出**：页内 JSON 模态框，便于备份或跨机器迁移。
- **状态栏**：`Grep: N` 显示生效规则数，点击打开面板。
- **命令**：打开面板、开关高亮、高亮当前选区、恢复默认规则。
- **中英双语，默认中文**：面板右上角「中/EN」按钮可即时切换，也可在
  「设置 › 插件 › Grep Console」中设置。无效规则鼠标悬停会显示具体原因。
- **赞赏**：面板右上角 ♥ 赞赏按钮打开作者的微信赞赏码。

![赞赏](screenshots/donate.png)

## 构建

```sh
./build.sh
```

或手动执行：

```sh
cargo build --release --target wasm32-wasip2
mkdir -p dist
cp target/wasm32-wasip2/release/openidea_plugin_grep_console.wasm dist/plugin.wasm
```

运行 `cargo test` 执行单元测试。页面是单个 HTML 片段（`src/page.html`）；
没有 `window.openidea` 时会以演示模式运行并使用示例数据，可直接在浏览器中打开预览。

## 安装

在 OpenIDEA 中打开 **设置 › 插件 › 插件市场**，搜索 "Grep Console"；或使用本仓库
Release 中的 `stonelayfork.grep-console.0.1.0.oiplugin`，通过
**设置 › 插件 › 从插件包文件安装…** 安装。

## 许可

Apache-2.0，详见 [LICENSE](LICENSE)。
