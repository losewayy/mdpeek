# mdpeek

一个轻量的 Windows / Linux Markdown 阅读器与编辑器，使用系统 WebView，不自带浏览器。

[English README](README.md)

![mdpeek 在 Linux 上的阅读界面](docs/screenshots/linux-main.png)

## 功能

- GFM 全语法：标题、表格、任务列表、删除线、链接、图片
- 链接不会顶掉预览：点击（或 `Ctrl + 单击` / 中键）一律交给系统打开，`http(s)` 走默认浏览器、本地文件走文件关联，窗口自己绝不跳走；页内 `#锚点` 仍原地滚动
- 本地图片直接显示：相对路径、子目录、`../`、绝对路径、`file:///` 都按文档所在目录解析
- 按需加载 Mermaid 图表和代码高亮；普通文档不加载这两套脚本
- 明/暗主题跟随系统，一键切换
- 文件监听实时刷新——磁盘上文件一变，预览自动更新（配合记事本用，就是零成本的"编辑 + 预览"组合）
- 大纲侧栏，滚动跟随高亮
- 源码视图：一键查看原始 Markdown
- 内置编辑器：直接在窗口里改 Markdown，`Ctrl + S` 保存，不用再绕去记事本
- 标题栏下方工具栏：编辑 / 源码 / 大纲 / 置顶 / 主题 / 缩放 / 打印，一点即达
- 窗口置顶、缩放、打印/导出 PDF、自定义右键菜单
- 不用 Electron：Windows 用系统 WebView2，Linux 用 GTK 3 + WebKitGTK 4.1

## 用法

```
# Windows
mdpeek.exe 路径\文件.md
# Linux
mdpeek ./笔记.md
```

也可以点工具栏的「打开」，或直接把 `.md` 文件拖进窗口。

## 快捷键与菜单

所有功能在工具栏和右键菜单里也都有。

| 按键 | 作用 |
|---|---|
| `Ctrl + Shift + O` | 打开 Markdown 文件 |
| `Ctrl + E` | 切换编辑器 |
| `Ctrl + S` | 保存（编辑中） |
| `Ctrl + O` | 开/关大纲侧栏 |
| `Ctrl + M` | 切换 Markdown 源码视图 |
| `Ctrl + B` | 显示文件或所在文件夹 |
| `Ctrl + R` | 重新加载文件 |
| `Ctrl + T` | 切换明/暗主题 |
| `Ctrl + P` | 打印 / 导出 PDF |
| `Ctrl + 0` / `Ctrl + =` / `Ctrl + -` | 重置 / 放大 / 缩小 |
| `Ctrl + 滚轮` | 缩放 |
| `Esc` | 退出编辑器、关闭菜单或收起大纲 |

右键菜单可以用外部文本编辑器打开文档。

## 设置默认程序（Windows）

```
mdpeek.exe --register     :: 把 mdpeek 设为 .md / .markdown 的默认打开方式（当前用户，免管理员）
mdpeek.exe --unregister   :: 撤销
```

注册写入的是 exe 自身的绝对路径，所以请先把它放到你打算长期保留的位置再执行。

## 构建

```
cargo build --release
```

Windows 产物 `target/release/mdpeek.exe`，运行需要系统 WebView2。

Linux 构建需要 GTK 3 和 WebKitGTK 4.1 开发头文件。以 Debian/Ubuntu 为例：

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev xdg-utils
cargo build --release
./target/release/mdpeek ./笔记.md
```

Linux 产物依赖系统的 GTK / WebKitGTK 运行库，不使用 Windows 的文件关联命令。

如果 Linux 桌面缺少简体中文字体，可以安装 `fonts-noto-cjk`。mdpeek 使用已安装的字体，不把字体打进程序。

## 技术栈

Rust · [wry](https://github.com/tauri-apps/wry) + [tao](https://github.com/tauri-apps/tao) · WebView2 / WebKitGTK · marked · mermaid · highlight.js

## 协议

MIT —— 见 [LICENSE](LICENSE)。
