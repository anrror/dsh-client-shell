# DSH 办公助手 · PC 客户端壳

> **DSH Office Assistant** — a lightweight, non-invasive desktop shell for the [DeepSeek Harness](https://github.com/deepseek-ai) (DSH) web application, built with **Tauri 2 + Rust + WebView2**.

一个为 DSH（DeepSeek Harness）打造的 Windows 桌面客户端外壳。**零侵入**：不修改 DSH 任何配置、不安装 DSH 依赖包，只是「启动 + 加载 + 展示」。安装包仅 **~1.5 MB**。

![build](https://img.shields.io/badge/build-passing-brightgreen)
![platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)
![tauri](https://img.shields.io/badge/Tauri-2-orange)
![rust](https://img.shields.io/badge/Rust-1.96-dea584)
![license](https://img.shields.io/badge/license-MIT-green)

---

## 📌 目录

- [为什么需要这个壳](#为什么需要这个壳)
- [核心特性](#核心特性)
- [安装与使用](#安装与使用)
- [参数配置](#参数配置)
- [技术实现](#技术实现)
  - [整体架构](#整体架构)
  - [DSH 生命周期管理](#dsh-生命周期管理)
  - [前端启动流程](#前端启动流程)
  - [安全与权限](#安全与权限)
  - [打包与分发](#打包与分发)
- [目录结构](#目录结构)
- [从源码构建](#从源码构建)
- [已知问题与环境说明](#已知问题与环境说明)
- [路线图](#路线图)
- [License](#license)

---

## 🧩 为什么需要这个壳

DSH（DeepSeek Harness）本身是 Web 应用，日常使用需要先开浏览器、再手动 `npx @deepseek-ai/dsh web`。对于**公司办公场景**（行政/人事/财务助手，50+ 人团队），我们希望它像普通桌面软件一样：

- 双击图标就能用，自动在后台启动 DSH 服务
- 有独立的桌面窗口和托盘，而不是挤在浏览器标签页里
- 关闭应用时，后台服务也随之关闭，不留残留进程

本壳把「启动 DSH + 桌面窗口 + 生命周期管理」封装成一个 1.5MB 的安装包，**对 DSH 本体零侵入**——DSH 不知道自己被包着，照常跑在 `127.0.0.1:3080`，随时可以单独升级。

---

## ✨ 核心特性

| 特性 | 说明 |
|---|---|
| 🪟 **独立桌面窗口** | 1280×860 可缩放窗口，标题「DSH 办公助手」 |
| 🚀 **DSH 自动拉起** | 启动壳时探测 `DSH_URL`（默认 3080）端口，DSH 未运行则自动拉起；系统 node 够新用系统 `npx`，否则用内置 node |
| 🟢 **Node.js 自动安装** | 系统无 Node.js **或版本过旧（<22.15）**时，自动下载便携版 Node v22.23.2（解压即用、免管理员），并自动下载 DSH，**真正开箱即用** |
| 🔄 **生命周期内嵌** | 关闭壳时自动关闭**由本壳启动**的 DSH 进程（不误杀外部已运行的 DSH） |
| 🖱️ **系统托盘** | 最小化到托盘、托盘菜单（显示主窗口 / 退出） |
| ⚙️ **可配置** | 环境变量覆盖 DSH 地址与启动命令，适配内网/定制部署 |
| 🧹 **零侵入** | 不碰 DSH 配置（`~/.dsh`）；自动下载的 Node/DSH 均装在 `%LOCALAPPDATA%` 私有目录，不污染系统、不装全局依赖 |
| 📦 **极小程序** | Tauri 打包，安装包 ~1.5MB（对比 Electron 的 100MB+） |
| 🔐 **干净退出** | 无控制台黑窗（GUI 子系统）、无残留进程 |

---

## 📦 安装与使用

> ✅ **无需预装 Node.js**。壳在首次启动时会自动完成全部环境准备（详见下）。

### 安装

从 [Releases](../../releases) 下载安装包（或本地构建），双击安装：

| 安装包 | 说明 |
|---|---|
| `DSH办公助手_1.1.0_x64-setup.exe` | **推荐**。NSIS 安装向导，创建开始菜单/桌面快捷方式 |
| `DSH办公助手_1.1.0_x64_zh-CN.msi` | 适合公司用组策略（GPO）批量静默部署 |

> ⚠️ 安装包默认**未代码签名**，Windows SmartScreen 会提示"未知发布者"，点击「仍要运行」即可。正式分发请购买代码签名证书。

### 使用

1. 启动「DSH 办公助手」，壳自动完成准备并加载界面：
   - 系统已装 Node.js 且版本 ≥ 22.15 → 直接用系统 `npx` 拉起 DSH（秒开，跳过安装）
   - 系统未装 Node.js **或版本过旧（<22.15）** → **自动下载便携版 Node v22.23.2**（约 34MB，解压即用）→ 用它自动下载 DSH → 拉起
   - DSH 已在运行 → 直接加载界面（幂等，不重复拉起）
2. 关闭窗口（或托盘→退出）→ 壳自动关闭它启动的 DSH 服务

> 首次使用自动准备（Node + DSH 下载）需要几分钟，取决于网速；之后本地缓存，秒开。

---

## ⚙️ 参数配置

所有配置均有默认值，开箱即用；环境变量用于覆盖默认行为（公司定制部署时使用）。

| 环境变量 | 默认值 | 说明 |
|---|---|---|
| `DSH_URL` | `http://127.0.0.1:3080` | DSH Web 服务地址（端口探测基于此） |
| `DSH_LAUNCH_CMD` | *自动选择* | 未设置时壳自动选：系统 node 够新用 `npx @deepseek-ai/dsh web`，否则用内置 node 跑 npx-cli；显式设置则完全按此命令执行（空格分隔，首段为可执行文件），置空则**不自动拉起**仅连接 |

### 示例：接入内网服务器

```powershell
# 连远程/内网 DSH，不本地拉起
$env:DSH_URL = "http://10.0.0.5:8080"
$env:DSH_LAUNCH_CMD = ""          # 置空则不自动拉起，仅连接
dsh-client-shell.exe
```

### 窗口参数（编译期，`src-tauri/tauri.conf.json`）

| 参数 | 值 | 说明 |
|---|---|---|
| `app.windows[0].width/height` | `1280 × 860` | 初始窗口大小 |
| `app.windows[0].minWidth/minHeight` | `940 × 620` | 最小窗口大小 |
| `bundle.targets` | `["msi", "nsis"]` | 打包目标格式 |
| `bundle.windows.wix.language` | `["zh-CN"]` | MSI 中文代码页（936） |

---

## 🌐 远程访问（Tailscale）

> 让公司电脑启动的 DSH 壳，可在家里手机浏览器访问。**端到端加密**（WireGuard），无 VPS，无需公网 IP。

### 适用场景

- 公司电脑跑 DSH 助手当本地工具
- 在家、出差、路上想用手机/平板访问同一份 DSH
- 不想/不能部署公网服务器
- 接受 Tailscale 在公司电脑后台运行

> ⚠️ **合规提示**：在公司电脑架设任何外网穿透（即使加密）都可能违反公司 IT 政策。请先获得授权再部署。DSH 数据若含机密请勿使用此方案，转用公司官方 VPN。

### 1) PC 端：安装 Tailscale

下载安装：<https://tailscale.com/download/windows>

```powershell
# 安装后登录（首次）
tailscale up

# 验证 Tailscale IP（应该形如 100.x.x.x）
tailscale ip -4
```

### 2) 手机端：安装 Tailscale

- iOS App Store / Android Google Play 搜索 "Tailscale"
- 用**同一个账号**登录（Google / Microsoft / GitHub 账号均可）

### 3) 配置壳的环境变量

**方式 A：用户级（推荐）**

```powershell
# PowerShell（仅当前用户，重启后保留）
[System.Environment]::SetEnvironmentVariable('DSH_LISTEN_HOST', '0.0.0.0', 'User')
[System.Environment]::SetEnvironmentVariable('DSH_URL', 'http://127.0.0.1:3080', 'User')
```

**方式 B：临时（仅当前会话）**

```powershell
$env:DSH_LISTEN_HOST = '0.0.0.0'
$env:DSH_URL = 'http://127.0.0.1:3080'
```

### 4) 启动 + 首次验证

1. 启动「DSH 办公助手」壳
2. 确认壳正常加载本地界面
3. 在 PC 浏览器访问 `http://100.x.x.x:3080`（你的 Tailscale IP）
4. 在手机浏览器（确保 Tailscale 已连接）访问同样的地址
5. 应该看到 DSH 界面

> 💡 如果手机访问白屏：检查公司防火墙是否阻断 Tailscale（UDP 41641 出站），或检查 DSH 信任列表是否生效（PC 本地浏览器开发者工具查看 `/api` 请求是否 401/403）

### 5) 已知限制

- **Tailscale 重启后 IP 可能变化**：需要重启 DSH 壳以重新生成 `--trusted-host` 参数
- **首次配置 DSH 信任**：DSH 通过 `--trusted-host` 参数限制跨域 API 调用。壳已自动检测 Tailscale IP 并添加；无需手动配置
- **公司防火墙**：若阻 UDP 41641，Tailscale 无法连接 → 远程访问失败。需 IT 部门放行或换方案
- **CSP 已放宽**：iframe 和 API 允许 Tailscale CGNAT 网段（100.64.0.0/10），但仍仅限 `http://` 明文（公司内网场景无需 HTTPS）
- **Tailscale 未装时**：壳自动跳过 `--trusted-host`，行为与原来一致（仅本地访问）

---

## 🛠️ 技术实现

### 整体架构

```
┌──────────────────────────────────────────────────────┐
│               DSH 办公助手壳（dsh-client-shell）       │
│                                                      │
│  ┌─────────────────────────────┐                     │
│  │  Rust 主进程 (Tauri 2)       │  ┌───────────────┐ │
│  │  · 窗口/托盘生命周期          │  │  前端 (HTML)   │ │
│  │  · DSH 进程拉起与回收         │  │  · 启动画面     │ │
│  │  · Node.js 自动安装           │  │  · dsh_status  │ │
│  │  · dsh_status/launch_dsh     │◄─┤    轮询探测     │ │
│  │    (命令)                    │  │  · iframe 加载  │ │
│  │  · CREATE_NO_WINDOW 启动     │  └───────┬───────┘ │
│  └──────────────┬──────────────┘          │ iframe   │
│                 │ spawn (内置 node)       ▼          │
└─────────────────┼────────────────────┬────────────────┘
                  ▼                    ▼
   ┌──────────────────────┐  ┌────────────────────┐
   │ 内置 Node.js 运行时    │  │ WebView2 渲染        │
   │ (自动下载, 无需安装)    │  │ http://127.0.0.1:3080│
   │  └─ npx DSH → 3080    │  │                    │
   └──────────────────────┘  └────────────────────┘
```

- **壳（本仓库）**：窗口宿主 + DSH 生命周期管理 + Node 自动安装，构建需要 Rust + Node 工具链（见[从源码构建](#从源码构建)）。
- **Node.js（自动）**：系统未装或版本过旧（<22.15）时自动下载便携版 v22.23.2（解压即用、免管理员），独立 npm 缓存不污染系统。
- **DSH（外部）**：DeepSeek Harness Web 应用，运行在 `127.0.0.1:3080`，壳**不修改**它的任何文件与配置。
- **渲染**：Tauri 基于系统 **WebView2**（Win10/11 自带），不内嵌 Chromium。

### DSH 生命周期管理

核心在 `src-tauri/src/main.rs`，围绕一个 `DshState`：

```rust
struct DshState {
    child: Mutex<Option<Child>>,   // 壳拉起的 DSH 子进程句柄
    owned: AtomicBool,             // 该 DSH 是否由本壳启动
    launch_error: Mutex<Option<String>>, // 启动失败原因（前端提示）
    phase: Mutex<String>,          // 启动阶段（installing-node/launching/ready…）
}
```

**启动流程**（`ensure_dsh_started` → `resolve_launch_command`）：
1. `TcpStream::connect_timeout` 探测 `DSH_URL` 端口（1.2s 超时）
2. 已运行 → 返回 `owned=false`，直接连接，**不重复拉起**
3. 未运行 → 解析启动命令：
   - 系统已装 node 且版本 ≥ 22.15 → 用系统 `npx @deepseek-ai/dsh web`（经 `cmd /C`）
   - 否则 → 自动下载便携版 Node 到 `%LOCALAPPDATA%\dsh-client-shell\runtime\`，用内置 `node.exe` 跑 `npx-cli.js @deepseek-ai/dsh web`，并把内置 node 目录注入子进程 PATH、npm 缓存指到壳私有目录
   - 均加 `CREATE_NO_WINDOW`（隐藏控制台），置 `owned=true`

**关闭流程**（`shutdown_owned_dsh`，监听 `RunEvent::Exit`）：
- 仅当 `owned==true` 时，`taskkill /PID <pid> /T /F` 递归关闭 DSH 进程树
- 外部已运行的 DSH（`owned==false`）**不被误杀**——这是刻意的安全设计

**幂等与重试**：`launch_dsh` 命令供前端兜底调用；已存在存活子进程时跳过重复拉起。

### 前端启动流程

`src/index.html` 是一个极简壳页面，通过 Tauri 命令与 Rust 通信：

```
boot() 启动
  └─ invoke('dsh_status') → {up, owned, url, phase, launch_error}
       ├─ up == true  → iframe.src = url，onload 后隐藏启动层
       └─ up == false → invoke('launch_dsh') 兜底拉起（必要时自动装 Node）
                        每 2s 轮询，最多 60 次（120s）后提示超时
```

> 早期版本用前端 `fetch` 探测 DSH，会被 CSP/跨源拦截导致无限转圈；改为**让 Rust 用 TCP 探测**（可靠），前端只轮询 `dsh_status`，彻底解决。

### 安全与权限

- **CSP**：`tauri.conf.json` 与 `index.html` 双层声明，放行 `127.0.0.1:3080` 的 `connect/frame/img`，`script-src 'unsafe-inline'`（本壳自身内联脚本）。
- **无 Node 集成**：`nodeIntegration: false`、`contextIsolation` 默认安全；壳页面不注入 DSH 上下文。
- **外部链接**：非 DSH 地址的弹窗由系统浏览器接管，不在壳内嵌套。
- **能力声明**：`capabilities/default.json` 仅授予窗口基础权限（关闭/隐藏/显示/聚焦）。

### 打包与分发

- 目标：**MSI**（GPO 批量部署）+ **NSIS**（交互式安装向导）
- 中文支持：WiX `language: zh-CN`（代码页 936，否则中文产品名打包报 `LGHT0311`）
- 子系统：`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` 声明 **GUI 子系统**，杜绝启动时的黑色控制台窗口

---

## 📁 目录结构

```
dsh-client-shell/
├── package.json              # npm 脚本（tauri 命令）、CLI 依赖
├── src/
│   └── index.html            # 前端壳页面（启动画面 + 状态轮询 + iframe）
├── src-tauri/
│   ├── Cargo.toml            # Rust 依赖（tauri 2 + tray-icon）
│   ├── tauri.conf.json       # 窗口 / CSP / 打包 / 标识 配置
│   ├── build.rs
│   ├── capabilities/
│   │   └── default.json      # 权限声明
│   ├── icons/                # 应用图标（app-icon.png 为源图）
│   └── src/
│       ├── main.rs           # ★ Rust 主进程：生命周期管理 + 命令 + 托盘
│       └── lib.rs
├── tools/
│   └── cargo-proxy.js        # [可选] 本机 crates.io 网络问题的本地代理
├── make_icon.py              # 生成 app-icon.png 的脚本
└── .gitignore
```

---

## 🔨 从源码构建

### 环境要求

| 依赖 | 版本 | 用途 |
|---|---|---|
| [Node.js](https://nodejs.org) | ≥ 18 | npm、`@tauri-apps/cli` |
| [Rust](https://rustup.rs) | 1.77+ | Tauri 后端 |
| MSVC Build Tools | VS2022 C++ | Rust 链接（`cl.exe`） |
| WebView2 Runtime | Win10/11 自带 | 渲染 |

### 步骤

```bash
cd dsh-client-shell

# 1. 安装 Tauri CLI
npm install

# 2. 编译 + 打包（MSI + NSIS，输出到 src-tauri/target/release/bundle/）
npx tauri build

# 仅编译可执行文件（不打包）
npx tauri build --no-bundle
```

> **中国大陆网络提示**：Rust 依赖默认从 crates.io 拉取，若网络受限，可配置国内镜像（如 rsproxy.cn）或使用本仓库 `tools/cargo-proxy.js`（本地代理，通过 Node 的 TLS 转发）。

### 快速调试前端（无需重编译）

```bash
# 用 WebView2 调试端口启动，可连 DevTools 检查页面
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"
dsh-client-shell.exe
# 浏览器访问 http://127.0.0.1:9222 即可调试
```

---

## ⚠️ 已知问题与环境说明

- **SmartScreen 警告**：安装包未签名，正式对外分发建议购买代码签名证书。
- **代理工具是环境特定**：`tools/cargo-proxy.js` 是为了解决特定网络环境下 crates.io 的 TLS 问题而编写，正常网络环境无需使用。
- **DSH 版本耦合**：壳通过 `npx @deepseek-ai/dsh web`（或内置 node 的 npx-cli）拉起 DSH，DSH 升级不影响壳；若 DSH 启动命令变化，用 `DSH_LAUNCH_CMD` 覆盖即可。

---

## 🗺️ 路线图

- [x] 桌面窗口 + 托盘 + DSH 生命周期管理
- [x] 环境变量配置（服务器地址 / 启动命令覆盖）
- [x] MSI / NSIS 安装包（中文）
- [x] 消除控制台黑窗（GUI 子系统）
- [ ] 登录鉴权（对接 AD / 企微 / 钉钉 / 飞书 SSO）
- [ ] 自动更新（Tauri Updater）
- [ ] 代码签名证书集成
- [ ] 公司级知识库权限对接（按身份 ACL）

---

## 📄 License

[MIT](./LICENSE)

---

*DSH 办公助手 PC 壳 — 为 DeepSeek Harness 打造的非侵入式桌面客户端。*
