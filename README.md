# AuroRec 曜录

<p>
  <img src="docs/images/icon.png" width="56" align="left" alt="AuroRec 图标" />
  <strong>轻量、纯本地运行的 Windows 录屏与截图工具</strong><br/>
  Tauri 2 · React · Rust · Windows Graphics Capture · Media Foundation
</p>
<br clear="left" />

只管录、只管截，剩下的交给 Rust。没有账号，没有云端，屏幕和声音只留在你的电脑里。

## 界面

| 录制 | 水印 |
| --- | --- |
| ![录制](docs/images/recorder.webp) | ![水印](docs/images/watermark.webp) |
| 截图 | 批量管理 |
| ![截图](docs/images/screenshot.webp) | ![批量管理](docs/images/batch.webp) |
| 自动更新 | 设置 |
| ![自动更新](docs/images/update.webp) | ![设置](docs/images/settings.webp) |

## 功能

- **录制**：全屏 / 应用窗口 / 自定义区域；WGC + Media Foundation 硬件 H.264 / AAC，24–120 FPS、720P–4K；系统声音 + 麦克风混音、鼠标特效、摄像头悬浮窗、文字 / 手绘 / 图片水印。
- **截图**：普通截图、智能选区、滚动长截图；标注编辑器支持矩形、椭圆、箭头、画笔、文字、马赛克、复制与另存。
- **管理**：缩略图、重命名、定位、单个删除；截图与录制记录均支持批量管理、全选和批量删除。
- **体验**：全局快捷键、系统托盘、浅色 / 深色 / 跟随系统；主窗口固定尺寸，禁止最大化和拖拽缩放。
- **本地优先**：SQLite 存记录，文件默认保存到 `视频\AuroRec` 与 `图片\AuroRec`；除检查更新外完全离线可用。

## 内存优化

同样录屏，AuroRec 尽量把内存花在刀刃上：

- **不背浏览器**：Tauri 2 + Rust 复用系统 WebView2，主程序约 12 MB，前端约 345 KB JS / 88 KB CSS；Rust 开启 LTO + strip。
- **WebView2 轻食参数**：`--in-process-gpu`、`--renderer-process-limit=1`、`--process-per-site`、JS 堆上限 64 MB；关闭后台网络、组件更新、扩展、同步和崩溃上报。
- **窗口用完即焚**：关闭到托盘、开始录制、打开选区时直接销毁主窗口 WebView，按需重建；悬浮条、选区、遮罩、编辑器、水印层、摄像头小窗全部懒创建、用完销毁。
- **只留最新一帧**：`FrameStore` 单帧槽通过交换缓冲更新，`FrameSlot` 像素缓冲循环复用；画面静止时复用最新帧，稳态零整帧分配。
- **边录边写**：编码结果流式写入临时 MP4，不在内存里攒视频；缩略图按需生成并懒加载；音频有界环形缓冲，线程及时回收。

## 自动更新

- 启动自动检查 GitHub Releases，「设置 → 关于」也可手动检查。
- 展示更新说明与下载进度，一键下载并启动安装；网络不可用或中断会明确提示，支持重试下载。
- 发布新版本：创建 Release，tag 高于当前版本，上传 `*setup.exe`（或 `.exe` / `.msi`）即可。

## 快速开始

1. 运行 `release\AuroRec.exe`（同目录需要 `WebView2Loader.dll` 和系统 WebView2 Runtime）。
2. 配置与数据库：`%APPDATA%\com.aurorec.app`；更新缓存：`%LOCALAPPDATA%\com.aurorec.app\updates`。
3. 默认快捷键：`Ctrl+Shift+R` 录制 / `Ctrl+Shift+P` 暂停 / `Ctrl+Shift+Alt+W` 主窗口 / `Ctrl+Shift+A`、`Ctrl+Shift+S` 截图 / `Ctrl+Shift+L` 长截图，可在设置中修改。

## 构建

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build.ps1

# 单独检查
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

## 目录

- `src/` — React + TypeScript 前端
- `src-tauri/src/capture/` · `audio/` · `media/` — 采集、音频与硬件编码
- `src-tauri/src/core/` · `commands/` · `storage/` · `platform/` — 状态机、窗口生命周期、命令、SQLite 与 Win32 辅助
- `docs/images/` — 界面截图
