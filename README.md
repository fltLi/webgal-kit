# WebGAL LSP

社区实现的 WebGAL 语言服务、编辑器和实用工具集。

## :sparkles: 特性

### :gear: 语言服务

- **语言解析**：提供 WebGAL 场景脚本、配置与资源的数据模型和解析能力
- **语义高亮**：区分语句类型、参数、变量插值、注释与配置项
- **[自动补全](./docs/complete.md)**：为语句、参数、资源路径、标识符、变量与配置项等提供智能提示
- **[代码诊断](./docs/diagnose.md)**：检查语法、格式及资源、场景、标签和变量引用，并通过模拟执行与分支遍历发现逻辑问题
- **[悬浮文档](#documentation-license)**：悬停查看语句、参数与配置项的详细说明
- **符号导航**：支持对象 ID、变量与标签的定义跳转、引用查询和资源链接定位
- **统一改名**：同步重命名对话者、对象 ID、变量与标签
- **内联提示**：在编辑器中提示变量类型推断与省略参数的语法

### :wrench: 实用工具

- **[桌面编辑](#webgal-ink-编辑器)**：集成场景编辑、实时预览、资源管理、Git 与项目工具
- **[命令工具](#webgal-kit-命令行工具)**：提供语言服务器、诊断、格式化、快照与视频导出命令
- **视频导出**[^1]：将 WebGAL 项目渲染为 MP4 视频
- **[配音工具](./docs/voice-guide.md)**：使用 GPT-SoVITS v4 管理角色、参考音频与逐句配音任务
- **快照打包**：按引用收集项目资源，生成便于归档与传播的源工程 ZIP
- **文本处理**：识别小说对话与断句，分配对话者并转换为原始脚本

[^1]: 视频导出需要用户自装 `ffmpeg`；Live2D 需要自备对应平台的 `Live2DCubismCore` 动态库（Cubism 3/4/5）。

## :rocket: 使用

### :gear: 语言服务模块

各模块可按需独立引入，职责如下：

| crate                     | 职责                                       |
| ------------------------- | ------------------------------------------ |
| `webgal-language-core`    | 语句、配置与资源的数据模型                 |
| `webgal-language-service` | 补全、诊断、高亮、格式化、重命名等语言能力 |
| `webgal-language-server`  | tower-lsp 封装、工作区管理与文件监控       |

在 Rust 项目中添加 Git 依赖：

```toml
[dependencies]
webgal-language-core.git = "https://github.com/fltLi/webgal-lsp"
webgal-language-service.git = "https://github.com/fltLi/webgal-lsp"
webgal-language-server.git = "https://github.com/fltLi/webgal-lsp"
```

> [!IMPORTANT]
>
> 第三方客户端必须实现文件访问扩展请求，否则无法加载项目。协议细节见 [LSP 扩展说明](./docs/protocol.md)。

### :pencil2: WebGAL Ink 编辑器

基于 Tauri 2 + SvelteKit + Svelte 5 + Monaco 的桌面场景编辑器，内嵌语言服务，支持场景编辑、项目与资源管理、实时预览、Git、配音、快照和小说预处理。

<img src="./docs/screenshot.png" alt="WebGAL Ink 编辑器功能展示" width="1200"/>

在仓库根目录启动开发模式：

```bash
bun run --cwd bin/webgal-ink dev:desktop
```

该命令会安装前端依赖并启动 Tauri，也可以在 VS Code 中运行 **Launch Ink Editor** 调试配置。

### :package: WebGAL Kit 命令行工具

统一的命令行入口，适合交互终端、脚本与 CI。构建二进制：

```bash
cargo build -p webgal-kit --release
```

| 子命令     | 用途与常用选项                                        |
| ---------- | ----------------------------------------------------- |
| `lsp`      | 默认使用 stdio；`--port <PORT>` 改用 WebSocket        |
| `check`    | 诊断项目或场景；支持 `--json`、`--deny-warnings`      |
| `format`   | 格式化项目、场景或 `config.txt`；`--check` 只检查差异 |
| `snapshot` | 打包源工程快照；支持 `-o`、`-c`、`-f`                 |
| `video`    | 导出 MP4 / WAV；`--dry-run` 只编译并检查导出计划      |

完整参数见 `webgal-kit <子命令> --help`。

## :page_facing_up: 许可证

- **Code**: MPL-2.0, 2026, fltLi
- **WebGAL Document**: MPL-2.0, derived from <a id="documentation-license">[OpenWebGAL/WebGAL_Doc](https://github.com/OpenWebGAL/WebGAL_Doc)</a>
