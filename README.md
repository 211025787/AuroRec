# AuroRec 曜录

<p>
  <img src="docs/images/icon.png" width="56" align="left" alt="AuroRec 图标" />
  <strong>轻量、纯本地运行的 Windows 录屏与截图工具</strong><br/>
  Tauri 2 · React · Rust · Windows Graphics Capture · Media Foundation
</p>
<br clear="left" />

![AuroRec 主界面](docs/images/recorder.webp)

## 功能特性

**录屏**
- 支持全屏、应用窗口（图标分组、搜索、选中窗口呼吸边框）与自定义区域录制
- Windows Graphics Capture + Media Foundation 硬件 H.264 / AAC 编码输出 MP4，支持 24/30/60/120 FPS、720P–4K 与画质档位；编码器不支持时自动降档提示
- 系统声音回环与麦克风混音、实时电平；可选鼠标指针、鼠标轨迹与点击波纹
- 录制时主窗口自动最小化，右下角原生悬浮控制栏支持计时、暂停/继续、停止，且不会进入录像画面
- 录制记录页支持缩略图预览、重命名、删除、打开文件/文件夹

**截图**
- 普通截图：整屏（多显示器/DPI/可选指针）、应用窗口、自定义区域；支持延时截图与比例选区
- 智能截图选择器：悬停高亮窗口、拖动框选区域，一步进入编辑
- 编辑页右侧「自动滚动 / 手动滚动」：普通截取的窗口或自定义区域可收起工具栏直接进入滚动长截图，点击「确定」进入长图编辑
- 标注编辑器：矩形、椭圆、箭头、画笔、文字、马赛克；颜色/线宽、字体字号、撤销重做、缩放平移、复制到剪贴板、覆盖保存或另存
- 滚动长截图：窗口或区域自动/手动滚动拼接，实时预览，模板匹配去重
- 截图记录：缩略图、时间、分辨率、大小与类型管理

**体验**
- 全局快捷键可自定义并检测冲突；关闭主窗口默认驻留系统托盘；退出前拦截正在进行的录制
- 浅色 / 深色 / 跟随系统主题
- 纯本地运行，无需登录与联网；SQLite 保存记录，默认输出到 `视频\AuroRec` 与 `图片\AuroRec`

## 界面预览

| 截图中心 | 设置与快捷键 |
| --- | --- |
| ![截图中心](docs/images/screenshot.webp) | ![设置](docs/images/settings.webp) |

## 快速开始

1. 运行 `release\AuroRec.exe`（`WebView2Loader.dll` 需与程序位于同一目录）。
2. 系统需要安装 **Microsoft Edge WebView2 Runtime**（Windows 11 默认自带，Windows 10 可从微软官网获取）。
3. 配置与数据库位于 `%APPDATA%\com.aurorec.app`。

### 默认快捷键

| 功能 | 快捷键 |
| --- | --- |
| 开始 / 停止录制 | `Ctrl + Shift + R` |
| 暂停 / 恢复录制 | `Ctrl + Shift + P` |
| 显示主窗口 | `Ctrl + Shift + Alt + W` |
| 智能截图 | `Ctrl + Shift + A` / `Ctrl + Shift + S` |
| 滚动长截图 | `Ctrl + Shift + L` |

以上快捷键均可在「设置」中修改。

## 从源码构建

前置要求：Node.js 18+、Rust、MinGW-w64 / clang 工具链（Windows）。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build.ps1
```

脚本会依次构建前端、编译 Rust release 并复制 `AuroRec.exe` 与 `WebView2Loader.dll` 到 `release\`。

```bash
# 单元测试
cargo test --manifest-path src-tauri/Cargo.toml --lib

# 编码冒烟测试（实际输出 MP4）
cargo test --manifest-path src-tauri/Cargo.toml --lib encodes_short_mp4 -- --ignored
```

## 目录结构

- `src/` — React + TypeScript 前端（页面、组件、状态与样式）
- `src-tauri/src/capture/` — 屏幕采集与帧处理（Windows Graphics Capture）
- `src-tauri/src/audio/` — WASAPI 系统回环/麦克风采集、混音与重采样
- `src-tauri/src/media/` — Media Foundation 编码与音视频同步
- `src-tauri/src/core/` — 录制状态机、窗口/悬浮栏/区域选择管理
- `src-tauri/src/storage/` — SQLite 数据库、文件管理与缩略图
- `src-tauri/src/platform/` — Win32 平台辅助（窗口枚举、DPI、捕获排除等）
- `scripts/` — 构建与图标脚本
