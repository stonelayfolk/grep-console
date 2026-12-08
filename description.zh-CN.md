Grep Console 把 IntelliJ 风格的控制台高亮带到 OpenIDEA。用正则规则为「运行」和「调试」控制台的输出上色：可以给整行或仅命中文本设置前景色/背景色，以及加粗、斜体、下划线、删除线和变暗。

**主要功能**

- **规则编辑器**：新建、复制、删除、上移/下移和启用/禁用规则；实时测试正则；四个颜色通道（前景色、背景色、状态栏、控制台）和五种文字样式。新建规则默认整行匹配。
- **预设**：日志级别、Spring Boot、SQL（MyBatis：预编译 / 参数 / 结果表头）和 HTTP 状态码。预设规则同样默认整行。
- **实时预览**：用当前规则渲染真实示例日志；「使用选区」可直接取编辑器选中的文本。
- **日志过滤**：粘贴文本或取编辑器选区，按正则保留/排除行，保留原始行号并高亮命中内容。
- **导入/导出**：页内 JSON 模态框，便于备份或跨机器迁移。
- **中英双语界面**：默认中文；可用面板右上角「中/EN」按钮或在「设置 › 插件 › Grep Console」中切换。无效规则鼠标悬停会显示具体原因。
- **赞赏**：面板右上角「♥ 赞赏」按钮打开作者的微信赞赏码。

**界面截图**（点击在浏览器中打开；图片托管在源码仓库，因为 IDE 插件详情页不渲染内嵌图片）

- [规则编辑器 —— 10 条规则、颜色与样式](https://github.com/stonelayfolk/grep-console/blob/main/screenshots/rules.png)
- [实时预览 —— 15 行示例日志高亮效果](https://github.com/stonelayfolk/grep-console/blob/main/screenshots/preview.png)
- [日志过滤 —— 正则保留/排除与行号](https://github.com/stonelayfolk/grep-console/blob/main/screenshots/filter.png)
- [赞赏 —— 微信赞赏码](https://github.com/stonelayfolk/grep-console/blob/main/screenshots/donate.png)

主页：https://github.com/stonelayfolk/grep-console
