# Type Clipboard

Type Clipboard 是一个 Windows 桌面小工具，用来把剪贴板文本模拟成键盘输入，打到用户选定的外部目标窗口里。它适合 RDP、服务器窗口、远程控制台、受限系统等普通粘贴被禁用的场景。

[English README](README.md)

> [!IMPORTANT]
> 启动 Type Clipboard 前必须完整解压 ZIP 压缩包。直接在压缩包预览窗口中运行 `TypeClipboard.exe`，可能使用临时解压目录，造成 **Auto loaded** 提示反复出现、窗口闪烁，以及缓存或设置冲突。

## 功能

- 从 Windows 剪贴板读取文本到可编辑预览框。
- Windows 剪贴板变化时自动刷新预览框。
- 剪贴板不再包含文本时自动清空预览框。
- 使用 `SendInput` 逐字符输入。
- 普通字符使用 Unicode 输入。
- 文本换行会转换成真实 Enter 键。
- 可选在输入完成后追加 Enter。
- 可配置开始延迟和字符间延迟。
- 异步输入，界面保持响应。
- 支持按钮停止和全局热键急停。
- Emergency、Type、Stop 三个全局快捷键均可自定义和持久保存，默认分别为 F8、F9、F10。
- 点击快捷键按钮后按下新按键即可完成修改；F1–F24 和 Pause 支持单键，其他按键使用 Ctrl 或 Alt 组合。
- 支持窗口置顶，默认启用。
- 点击 **Type** 后自动恢复最近选定的外部目标窗口，并在开始延迟结束后锁定目标窗口和可识别的目标输入控件。
- 输入期间切换窗口或输入控件会自动停止。
- 启用历史后，保存通过 **Type** 操作发送的文本，并记录 Started、Completed、Stopped、Failed 状态。
- 完全相同的历史内容会复用原记录，同时更新时间和使用次数。
- 历史卡片支持搜索、加载、再次输入、复制、置顶和删除。
- 支持暂停历史、关闭新记录，并在普通清理时保留置顶记录。
- 未置顶历史数量可设置为 20–1000 条，默认 100 条。

## 安装

1. 在 GitHub Release 下载最新版 `TypeClipboard-Portable-vX.Y.Z.zip`。
2. 右键 ZIP 并选择 **全部解压缩**，也可以使用常用压缩工具完整解压。
3. 打开解压后的文件夹，从该文件夹运行 `TypeClipboard.exe`。

每次都从完整解压后的文件夹启动。压缩包预览工具可能从临时目录运行 EXE，导致程序无法稳定访问缓存和设置。

## 使用流程

1. 确认 `TypeClipboard.exe` 从完整解压后的文件夹运行。
2. 在本机正常复制文本。
3. 打开 **Type Clipboard**，预览框会自动更新。
4. 把光标放进目标 RDP、服务器或应用的输入框，再点击 **Type**；程序会自动恢复该目标窗口。也可以在目标窗口中直接按全局 Type 快捷键，默认是 F9。
5. 程序恢复目标窗口后等待设定的开始延迟，然后从当前获得焦点的输入位置开始输入。
6. 需要中断时按 Emergency 快捷键、Stop 快捷键，或点击 **Stop**；默认按键是 F8 和 F10。
7. 点击 **History** 或按 Ctrl+H，可重新使用以前输入过的文本。

## 控件说明

主窗口保留文本预览、输入、停止和延迟设置。点击 **Settings** 可调整窗口置顶、全局快捷键和历史保存选项。屏幕宽度不足时，历史和设置会在原窗口内打开。按 Esc 返回编辑区。

- **Refresh**：手动重新读取 Windows 剪贴板文本。
- **Type**：恢复最近选定的外部目标窗口，等待开始延迟后模拟输入。
- **Stop**：请求立即取消。
- **Press Enter after typing**：输入完成后追加 Enter。
- **Emergency stop**（Settings）：启用 Emergency 全局急停快捷键。
- **Emergency key**：点击按键按钮，再按下新的 Emergency 快捷键；默认 F8。
- **Start delay (ms)**：目标窗口恢复后，到首个字符输入前的等待时间。
- **Interkey delay (ms)**：每个字符或换行后的等待时间。
- **Type shortcut**：点击按键按钮，再按下新的全局 Type 快捷键；默认 F9。
- **Stop shortcut**：点击按键按钮，再按下新的全局 Stop 快捷键；默认 F10。
- **Always on top**：让 Type Clipboard 保持在其他窗口上方，同时保留正常最小化功能。
- **History**：展开或收起可搜索的历史侧栏。
- **Save history (plain text)**：控制后续 Type 操作是否写入历史。新用户默认关闭，已有明确设置继续保留。
- **Pause history**：在当前程序运行期间暂停记录，已有历史仍可使用。
- **History limit**：设置 20–1000 条未置顶历史上限。

从旧版本迁移的设置会保留已禁用的 Type 或 Stop 快捷键；点击对应按钮录入新按键后，该快捷键会启用。

历史列表右键菜单包含 **Load to textbox**、**Type again**、**Copy to clipboard**、**Pin / Unpin** 和 **Delete**。**Clear unpinned** 会在确认后清除未置顶记录；在 **Manage** 中选择 **Delete all including pinned** 并确认，会删除全部历史。关闭记录时，**History settings** 可直接打开设置，程序不会因此自动开启保存。

键盘操作：

- **Ctrl+H**：打开并聚焦 Type History。
- 在搜索框中按 **↓** 进入结果列表。按 **Enter** 加载选中项，未选择时加载第一条匹配结果。
- **Ctrl+Enter**：再次输入选中历史。
- **Delete**：确认后删除选中历史。
- **Escape**：关闭历史或设置面板。
- **Escape（修改快捷键时）**：取消本次快捷键修改。

三个自定义快捷键、Emergency 启用状态、窗口置顶、历史保存开关和历史数量上限保存在 `%LOCALAPPDATA%\TypeClipboard\settings.json`。

Type History 保存在 `%APPDATA%\TypeClipboard\type-history.json`。历史记录来源仅为程序的 **Type** 操作；剪贴板自动刷新不会创建历史记录。历史文件以明文 JSON 保存输入内容，处理密码、API Key、令牌或私密命令时，应使用 **Pause history**、关闭 **Save history (plain text)**，或及时删除敏感记录。

## Auto loaded 反复提示或窗口闪烁

直接从 ZIP 压缩包内部启动 EXE 时，可能出现 **Auto loaded** 反复提示、状态快速刷新或窗口持续闪烁。

1. 关闭全部 Type Clipboard 实例。
2. 把完整 ZIP 解压到固定文件夹，例如 `C:\Tools\TypeClipboard`。
3. 从解压后的文件夹启动 `TypeClipboard.exe`。
4. 后续版本也分别放入完整解压后的文件夹运行。

## 从源码构建

当前默认版本使用 Rust 和原生 Win32 控件，发布的 EXE 可独立运行。Windows 开发环境需要 Rust 1.88 或更新版本、x64 MSVC C++ 构建工具和 Windows SDK。

```powershell
cargo run --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
.\packaging\build-release.ps1
```

脚本从 Cargo.toml 读取版本，生成仅含 TypeClipboard.exe 的 Windows x64 便携 ZIP。可用 `-Version 0.5.1` 指定 ZIP 和 EXE 的版本。用户设置、历史文件和单实例锁与早期 C# 版本兼容。

关闭 Type Clipboard 后，运行 `.\tests\package-smoke.ps1 -Zip .\artifacts\TypeClipboard-Portable-v0.5.1.zip` 可用临时配置验证打包的 EXE。在交互式 Windows 桌面加上 `-TestTyping`，还可核对专用文本框实际收到的 Unicode 文本和美式键盘扫描码。此测试使用 English (US) 布局，请关闭 Caps Lock 并松开修饰键。

## 已知运行边界

- 压缩包内部或压缩包预览窗口不属于支持的运行位置；临时解压机制可能引发缓存、设置和剪贴板状态重复更新冲突。
- 目标程序以管理员权限运行时，Type Clipboard 通常也需要同等权限。
- 某些远程控制台和特殊应用对模拟输入的处理可能不同。
- 停止逻辑会在每个字符前和每次延迟后检查取消；已经发给 Windows 的单个按键事件无法撤回。
- 程序在开始输入前恢复并锁定目标窗口；切换到其他本地窗口或可识别的其他输入控件会停止本次输入。
- 全局快捷键被其他程序占用时可能注册失败，Type Clipboard 会在状态栏显示提示。
- 置顶历史不会被容量上限自动清理，也不会被普通 **Clear unpinned** 删除。
- 历史文件损坏时会重命名为 `type-history-corrupted-<UUID>.json`，程序会使用空历史继续运行。

每个用户同时运行一个实例。关闭窗口会等待历史保存完成；保存失败时保留窗口并显示错误。

## RDP / Citrix 输入排查

按 F9 后本地状态没有变化时，点击本地程序的 **Type** 按钮。远程客户端可能将功能键转发到服务器。通过本地状态栏确认输入已经启动。

输入已经启动、远程输入框仍为空时，勾选 **RDP / Citrix mode**。兼容模式发送 English (US) 键盘扫描码，启动延迟至少 1.5 秒，字符间隔至少 50 毫秒。请将远程键盘设为 English (US)，切换到直接英文输入，并关闭本地和远程的 Caps Lock；松开 Ctrl、Alt、Shift 和 Windows 键，保持目标输入框选中。

兼容模式支持可打印 ASCII、回车和 Tab。Tab 会产生真实按键，可能切换输入框并触发已有的焦点保护。遇到中文等字符会在发送前提示改用 Unicode 模式，Unicode 的实际转发取决于客户端和服务器配置。

“Input sent”表示本地输入事件已发送，请核对远程文本。排查期间建议取消 **Press Enter after typing**，避免自动提交。Windows 拒绝注入时，请核对目标程序权限及管理员配置的输入策略。远程键盘布局和 Caps Lock 状态需要人工确认。
