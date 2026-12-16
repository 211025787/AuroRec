# AuroRec 曜录

轻量、优雅、纯本地运行的 Windows 桌面录屏工具（Tauri 2 + React + TypeScript + Rust）。支持全屏 / 窗口 / 自定义区域录制、系统声音与麦克风混合、硬件加速 H.264/AAC 编码输出 MP4、悬浮控制栏、全局快捷键与录制记录管理（预览、重命名、删除、打开文件夹/播放）。

## 功能概览

- **三种录制范围**：全屏（显示器）、应用窗口（带图标、应用名与搜索的可分组选择器）、自定义区域（全屏框选，可用方向键微调、比例预设、宽高输入）。
  - 应用窗口选择器会读取应用图标与版本描述名称，按应用分组；同一应用的多个窗口会全部展开列出，支持关键字搜索；最小化窗口及“设置”等 UWP 应用也会被正确识别，选中最小化窗口时会自动恢复窗口并显示呼吸边框。
- **窗口呼吸边框**：在录制页选中目标应用窗口后，立即在该窗口外围实时绘制跟随位置/尺寸的呼吸高亮边框（`WDA_EXCLUDEFROMCAPTURE`，不进入录像），切换录制范围或开始录制时自动移除。
- **鼠标特效**：可选“显示鼠标指针”“鼠标轨迹”（渐隐拖尾 + 柔和光晕）“点击效果”（点击波纹），均按输出分辨率与屏幕缩放映射坐标。
- **音频**：系统回环 + 麦克风混音，实时电平表、软限幅、48kHz 立体声 AAC。
- **视频**：Windows Graphics Capture + Media Foundation 硬件编码（不可用时自动回退软件编码），支持 24/30/60/120 FPS、720P/1080P/1440P/4K 分辨率（保持源宽高比并自动取偶）、画质设置；若显卡编码器不支持某个分辨率+帧率组合（例如 4K@120），会自动按 120→60→30 降档重试并在界面提示。
- **控制体验**：录制时主窗口自动最小化，右下角出现紧凑的悬浮控制栏（录制计时、暂停/恢复、停止）；控制栏和区域选择层通过 `WDA_EXCLUDEFROMCAPTURE` 排除在录制画面之外。悬浮栏使用纯透明窗体与无外阴影/无模糊的胶囊样式，避免在周围出现方形淡框。
- **全局快捷键**：开始/停止录制 `Ctrl+Shift+R`、暂停/恢复 `Ctrl+Shift+P`、显示主窗口 `Ctrl+Shift+A`；可在设置页修改，冲突/被占用会明确提示，录入期间会临时释放自身热键。
- **记录库**：SQLite 保存记录，自动生成首帧缩略图；录制记录页支持快速预览、重命名、删除与打开文件夹/播放。
- **外观**：浅色 / 深色 / 跟随系统三套主题；深色模式独立配色；无边框自绘标题栏。
- **托盘与退出**：关闭主窗口默认收起托盘继续待命，录制中关闭主窗口会被拦截；退出时如正在录制会二次确认。

## 运行

推荐直接运行已构建的可执行文件：

```
release\AuroRec.exe
```

运行需要系统已安装 **Microsoft Edge WebView2 Runtime**（Windows 11 默认自带）。`release\` 目录下的 `WebView2Loader.dll` 需与 `AuroRec.exe` 放在同一目录。

默认录制输出到 `视频\AuroRec`，设置与数据库位于 `%APPDATA%\com.aurorec.app`。

## 从源码构建

前置要求：Node.js 18+、Rust（本机使用 `stable-x86_64-pc-windows-gnu` 工具链）、MinGW-w64 / clang 工具链（用于链接与资源编译）。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build.ps1
```

脚本会依次构建前端、编译 Rust release 版本，并把 `AuroRec.exe` 与必要的 `WebView2Loader.dll` 复制到 `release\`。

> 本机备注：MSYS2 的 GCC `cc1.exe` 异常导致 GNU windres 无法默认调用 `gcc -E`，因此 `scripts\windres_shim.c` 生成的 `.tools\windres.exe` 会以 clang 预处理并转发给真正的 GNU windres。自定义清单 `src-tauri\windows-app-manifest.xml` 声明了 Common-Controls v6（原生文件夹选择框需要 `TaskDialogIndirect`）以及 PerMonitorV2 DPI 感知。

## 测试

```bash
cargo test --manifest-path src-tauri/Cargo.toml --lib
# Media Foundation 编码冒烟测试（实际输出 MP4）：
cargo test --manifest-path src-tauri/Cargo.toml --lib encodes_short_mp4 -- --ignored
```

## 目录结构

- `src/` — React + TypeScript 前端（页面、组件、状态管理、样式）
- `src-tauri/src/capture/` — 屏幕采集后端与帧处理器（Windows Graphics Capture）
- `src-tauri/src/audio/` — WASAPI 系统回环/麦克风采集、混音与重采样
- `src-tauri/src/media/` — Media Foundation 编码、同步与音视频封装
- `src-tauri/src/core/` — 录制状态机、录制管理器、窗口/悬浮栏/区域选择管理
- `src-tauri/src/storage/` — SQLite 数据库、文件管理与缩略图
- `src-tauri/src/platform/` — Win32 平台辅助（窗口枚举、显示器信息、窗口排除捕获等）
- `scripts/` — 图标生成与构建脚本
