// 声明为 Windows GUI 子系统（release 构建无控制台窗口，避免弹出黑色命令窗口）
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// DSH 办公助手 PC 壳 — Rust 主进程（Tauri v2）
//
// 职责（DSH 进程完全内嵌壳内）：
//   1. 启动壳时：探测 127.0.0.1:3080，若 DSH 未运行则自动用 `npx @deepseek-ai/dsh web` 拉起
//   2. 打开主窗口加载前端壳页面（src/index.html），前端轮询等待 DSH 就绪后载入
//   3. 关闭壳时：关闭由本壳启动的 DSH 进程（外部已存在的 DSH 不误杀）
//   4. 托盘：显示主窗口 / 退出
//
// 零入侵原则：本程序不修改任何 DSH 配置、不安装 DSH 包，只是"启动 + 加载 + 展示"。

mod log;

use std::net::TcpStream;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Emitter, Manager, RunEvent, State};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

// DSH 服务地址与端口
const DSH_PORT: u16 = 3080;
const DSH_URL: &str = "http://127.0.0.1:3080";
// DSH 监听地址（默认仅本机；需要跨设备/局域网/尾网访问时改 0.0.0.0）。
// 可被环境变量 DSH_LISTEN_HOST 覆盖，参见 resolve_launch_command()。
const DSH_LISTEN_HOST_DEFAULT: &str = "127.0.0.1";

// 自动安装 Node.js 的配置（便携版 zip，解压即用，无需管理员权限）
// 版本要求：>= v22.15（DSH 依赖 node:zlib.createZstdDecompress，该 API 于 v22.15 加入）
const NODE_VERSION: &str = "v22.23.2";
const NODE_ZIP_FILENAME: &str = "node-v22.23.2-win-x64.zip";
const NODE_DIR_NAME: &str = "node-v22.23.2-win-x64";
// 下载镜像：优先国内 npmmirror，失败回退 nodejs.org 官方（版本号统一由 NODE_VERSION 驱动）
const NODE_MIRRORS: [&str; 2] = [
    "https://npmmirror.com/mirrors/node/v22.23.2/node-v22.23.2-win-x64.zip",
    "https://nodejs.org/dist/v22.23.2/node-v22.23.2-win-x64.zip",
];struct DshState {
    child: Mutex<Option<Child>>,
    // 标记 DSH 是否由本壳启动（true 时退出才杀；外部已运行的 DSH 不归壳管）
    owned: AtomicBool,
    // 最近一次启动失败的原因（如缺少 npx），供前端显示
    launch_error: Mutex<Option<String>>,
    // 当前启动阶段（如 downloading-node / installing-node / launching / ready），供前端显示进度
    phase: Mutex<String>,
}

impl DshState {
    fn new() -> Self {
        Self {
            child: Mutex::new(None),
            owned: AtomicBool::new(false),
            launch_error: Mutex::new(None),
            phase: Mutex::new("idle".to_string()),
        }
    }

    fn set_phase(&self, phase: &str) {
        if let Ok(mut p) = self.phase.lock() {
            *p = phase.to_string();
        }
        log::log_phase(phase);
    }

    fn set_error(&self, err: &str) {
        if let Ok(mut le) = self.launch_error.lock() {
            *le = Some(err.to_string());
        }
    }
}

// DSH 服务地址与端口（可用环境变量覆盖：DSH_URL、DSH_LAUNCH_CMD）
fn dsh_url() -> String {
    std::env::var("DSH_URL").unwrap_or_else(|_| DSH_URL.to_string())
}

fn dsh_host_port() -> (String, u16) {
    let url = dsh_url();
    let stripped = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(&url);
    let host_port = stripped.split('/').next().unwrap_or("127.0.0.1:3080");
    match host_port.rsplit_once(':') {
        Some((h, p)) => match p.parse::<u16>() {
            Ok(port) => (h.to_string(), port),
            Err(_) => (host_port.to_string(), DSH_PORT),
        },
        None => (host_port.to_string(), DSH_PORT),
    }
}

// 启动命令（可用 DSH_LAUNCH_CMD 覆盖，如公司定制命令或服务器地址）
fn launch_cmd_args() -> (String, Vec<String>) {
    let raw = std::env::var("DSH_LAUNCH_CMD").unwrap_or_else(|_| {
        "npx @deepseek-ai/dsh web".to_string()
    });
    let mut parts = raw.split_whitespace();
    let cmd = parts.next().unwrap_or("npx").to_string();
    let args: Vec<String> = parts.map(|s| s.to_string()).collect();
    (cmd, args)
}

// 探测 DSH 服务是否已运行（TCP 连接 127.0.0.1:3080，短超时）
fn dsh_is_up() -> bool {
    let (host, port) = dsh_host_port();
    let addr = format!("{}:{}", host, port);
    match addr.parse() {
        Ok(sock_addr) => {
            TcpStream::connect_timeout(&sock_addr, Duration::from_millis(1200)).is_ok()
        }
        Err(_) => false,
    }
}

// ── Node.js 自动安装 ─────────────────────────────────────────────
// 若系统已装 Node.js（PATH 里有 node）→ 直接用系统 npx；
// 否则自动下载 Node.js 便携版（zip 解压即用，免管理员权限）到
// %LOCALAPPDATA%\dsh-client-shell\runtime\，再用其 npx-cli 启动 DSH。

// 便携版 Node 的缓存根目录
fn node_runtime_dir() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned());
    std::path::PathBuf::from(base)
        .join("dsh-client-shell")
        .join("runtime")
}

// DSH 要求的最低 Node 版本（v22.15 起才带 zlib.createZstdDecompress）
fn node_version_ok(major: u64, minor: u64) -> bool {
    // 要求: (major > 22) 或 (major == 22 && minor >= 15)
    major > 22 || (major == 22 && minor >= 15)
}

// 系统是否已有"满足 DSH 要求"的 node（PATH 中有 node 且版本足够新）。
// 有足够新的 node → 直接用系统 npx（跳过自动安装）；
// 没有 / 版本过旧 → 返回 false，触发自动安装内置新版 node。
fn system_node_available() -> bool {
    let output = Command::new("node")
        .arg("--version")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .stdin(std::process::Stdio::null())
        .output();
    match output {
        Ok(out) if out.status.success() => {
            // node --version 输出形如 "v22.23.2"
            let ver = String::from_utf8_lossy(&out.stdout);
            let digits: Vec<u64> = ver
                .trim()
                .trim_start_matches('v')
                .split('.')
                .filter_map(|s| s.parse::<u64>().ok())
                .take(2)
                .collect();
            match digits.as_slice() {
                [major, minor] => node_version_ok(*major, *minor),
                _ => false,
            }
        }
        _ => false,
    }
}

// 内置（自动安装的）Node 可执行文件路径
fn bundled_node_exe() -> Option<std::path::PathBuf> {
    let exe = node_runtime_dir().join(NODE_DIR_NAME).join("node.exe");
    if exe.exists() { Some(exe) } else { None }
}

// 内置 Node 的 npx 入口（npm 的 npx-cli.js）
fn bundled_npx_cli() -> Option<std::path::PathBuf> {
    let cli = node_runtime_dir()
        .join(NODE_DIR_NAME)
        .join("node_modules")
        .join("npm")
        .join("bin")
        .join("npx-cli.js");
    if cli.exists() { Some(cli) } else { None }
}

// 下载并解压 Node.js 便携版（自动安装 Node）
fn install_bundled_node() -> Result<(), String> {
    let dir = node_runtime_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 Node 目录失败: {}", e))?;

    let zip_path = dir.join(NODE_ZIP_FILENAME);
    let zip_exists_ok = zip_path.exists() && zip_path.metadata().map(|m| m.len() > 10_000_000).unwrap_or(false);

    // 1) 下载 zip（若已缓存且大小合理则跳过）
    if !zip_exists_ok {
        let mut downloaded = false;
        for mirror in NODE_MIRRORS.iter() {
            let status = Command::new("curl")
                .args(["-L", "-sS", "--fail", "--connect-timeout", "15", "-o"])
                .arg(&zip_path)
                .arg(mirror)
                .status();
            if matches!(status, Ok(s) if s.success()) {
                downloaded = true;
                break;
            }
        }
        if !downloaded {
            let _ = std::fs::remove_file(&zip_path);
            log::log_error("自动下载 Node.js 失败（所有镜像均不可达）");
            return Err("自动下载 Node.js 失败：请检查网络，或手动安装 Node.js（https://nodejs.org）".to_string());
        }
    }

    // 2) 解压（Windows 自带 tar/bsdtar 支持 zip）
    if bundled_node_exe().is_none() {
        let status = Command::new("tar")
            .arg("-xf")
            .arg(&zip_path)
            .arg("-C")
            .arg(&dir)
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            log::log_error("解压 Node.js 失败（tar 命令返回非零）");
            return Err("解压 Node.js 失败".to_string());
        }
    }

    // 3) 校验 node.exe 可用
    if bundled_node_exe().is_none() {
        return Err("Node.js 安装校验失败".to_string());
    }
    Ok(())
}

// 探测本机 Tailscale IPv4 地址。
// 调用 `tailscale ip -4`，取 stdout 中首个非空行（trim 后）。
// 任何失败（未安装 / 未登录 / 命令报错 / 含奇怪字符）均返回 None —— 永不 panic。
// 用法：配合 DSH `dsh web` 的 --trusted-host，让尾网（Tailscale）也能命中 /api 的跨源信任链。
fn detect_tailscale_ip() -> Option<String> {
    let output = std::process::Command::new("tailscale")
        .arg("ip")
        .arg("-4")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .stdin(std::process::Stdio::null())
        .output();
    if let Ok(out) = output {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                // 简单 IPv4 形状校验：3 个点、无空白字符（Tailscale CGNAT 是 100.64-127.x.x.x）
                if !trimmed.is_empty()
                    && trimmed.matches('.').count() == 3
                    && !trimmed.contains(char::is_whitespace)
                {
                    log::log_info(&format!("Tailscale IPv4 detected: {}", trimmed));
                    return Some(trimmed.to_string());
                }
            }
            log::log_info("tailscale 未返回 IPv4（可能未登录或未启用）");
        } else {
            log::log_info("tailscale 返回非零退出，跳过 --trusted-host");
        }
    } else {
        log::log_info("tailscale 未安装或不可执行，跳过 --trusted-host");
    }
    None
}

// 解析本次要执行的启动命令，返回 (可执行文件, 参数)。
// 系统无 node 时自动下载安装，并把命令替换为内置 node + npx-cli。
fn resolve_launch_command(state: &DshState) -> Result<(String, Vec<String>), String> {
    // 用户显式指定了 DSH_LAUNCH_CMD → 尊重之（可能是任意命令或服务器地址），不再追加任何参数
    if std::env::var("DSH_LAUNCH_CMD").is_ok() {
        let (cmd, args) = launch_cmd_args();
        return Ok((cmd, args));
    }

    // 未设置 DSH_LAUNCH_CMD：默认 `npx @deepseek-ai/dsh web`。
    //   1) 追加 --host <DSH_LISTEN_HOST>（默认 127.0.0.1；要对外暴露改 0.0.0.0）。
    //   2) 若 Tailscale 已登录，再追加 --trusted-host <tailnet IPv4>：
    //      DSH 的 /api 有浏览器信任链护栏，未列入 --trusted-host 的跨源请求会被拒；
    //      加上 tailnet IPv4 后，从 Tailscale 访问 DSH 也能过信任检查。
    let listen_host =
        std::env::var("DSH_LISTEN_HOST").unwrap_or_else(|_| DSH_LISTEN_HOST_DEFAULT.to_string());
    log::log_info(&format!("DSH listen host: {}", listen_host));
    let tailscale_ip = detect_tailscale_ip();
    let mut extra_args: Vec<String> = vec!["--host".to_string(), listen_host];
    if let Some(ip) = tailscale_ip {
        extra_args.push("--trusted-host".to_string());
        extra_args.push(ip);
    }

    // 系统已有 node → 直接用系统 npx（无需自动安装）
    if system_node_available() {
        let mut args = vec!["@deepseek-ai/dsh".to_string(), "web".to_string()];
        args.extend(extra_args);
        return Ok(("npx".to_string(), args));
    }

    // 系统无 node → 自动下载安装便携版，并用内置 node 跑 npx-cli.js
    state.set_phase("installing-node");
    install_bundled_node().map_err(|e| {
        state.set_phase("error");
        e
    })?;
    state.set_phase("launching");

    match (bundled_node_exe(), bundled_npx_cli()) {
        (Some(node_exe), Some(npx_cli)) => {
            let mut args = vec![
                npx_cli.to_string_lossy().into_owned(),
                "@deepseek-ai/dsh".to_string(),
                "web".to_string(),
            ];
            args.extend(extra_args);
            Ok((node_exe.to_string_lossy().into_owned(), args))
        }
        _ => {
            state.set_phase("error");
            Err("Node.js 安装后仍无法定位 npx，请手动安装 Node.js".to_string())
        }
    }
}

// 拉起 DSH Web（幂等：已运行则不动）。返回是否由本进程发起启动。
fn ensure_dsh_started(state: &DshState) -> bool {
    if dsh_is_up() {
        state.set_phase("ready");
        return false; // 已运行，非本壳启动
    }

    // 解析启动命令（必要时自动安装 Node.js）
    let (cmd, args) = match resolve_launch_command(state) {
        Ok(v) => v,
        Err(e) => {
            state.set_error(&e);
            return true; // 标记"本壳尝试过启动"，避免前端反复重试
        }
    };

    let mut guard = state.child.lock().unwrap();
    // 已有存活的启动进程则跳过
    if let Some(child) = guard.as_mut() {
        if child.try_wait().ok().flatten().is_none() {
            return true; // 启动中（本壳）
        }
    }

    state.set_phase("launching");

    // Windows 下 npx 是 npx.cmd，经 cmd 启动；内置 node 是 exe，可直接启动。
    // 壳本身已是 GUI 子系统（无控制台），加 CREATE_NO_WINDOW 确保无可见控制台窗口。
    //
    // 注意：npx-cli.js 内部会用 PATH 再查找 node，所以用内置 node 时
    // 必须把内置 node 所在目录注入子进程 PATH（否则系统无 node 时会失败）。
    let spawn_result = if cmd.ends_with("node.exe") {
        // 内置 node：直接运行 node.exe npx-cli.js @deepseek-ai/dsh web
        // 并把内置 node 目录加入子进程 PATH，保证 npx 内部能找到 node。
        // 同时把 npm 缓存指向壳专属目录，避免复用系统 node 的缓存（污染/隔离）。
        let node_dir = std::path::Path::new(&cmd)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        #[cfg(windows)]
        {
            let mut c = Command::new(&cmd);
            c.args(&args);
            c.creation_flags(0x08000000); // CREATE_NO_WINDOW
            if !node_dir.is_empty() {
                let sep = if std::env::var("PATH").map(|p| p.contains(';')).unwrap_or(false) { ";" } else { ":" };
                let new_path = format!("{}{}{}", node_dir, sep, std::env::var("PATH").unwrap_or_default());
                c.env("PATH", new_path);
            }
            // 独立 npm 缓存目录（壳专属），避免与系统 node 缓存交叉污染
            let npm_cache = node_runtime_dir().join("npm-cache");
            c.env("npm_config_cache", npm_cache.to_string_lossy().into_owned());
            c.spawn()
        }
        #[cfg(not(windows))]
        Command::new(&cmd).args(&args).spawn()
    } else {
        #[cfg(windows)]
        {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(&cmd).args(&args);
            c.creation_flags(0x08000000); // CREATE_NO_WINDOW
            c.spawn()
        }
        #[cfg(not(windows))]
        Command::new(&cmd).args(&args).spawn()
    };

    match spawn_result {
        Ok(child) => {
            *guard = Some(child);
            state.owned.store(true, Ordering::SeqCst);
            true
        }
        Err(e) => {
            state.set_phase("error");
            let msg = format!("启动 DSH 失败: {}", e);
            log::log_error(&msg);
            state.set_error(&msg);
            false
        }
    }
}

// 关闭由本壳启动的 DSH 进程树
fn shutdown_owned_dsh(state: &DshState) {
    if !state.owned.load(Ordering::SeqCst) {
        return; // 不是本壳启动的，不关
    }
    let mut guard = state.child.lock().unwrap();
    if let Some(child) = guard.take() {
        let pid = child.id();
        // 杀进程树（npx -> node -> dsh）
        #[cfg(windows)]
        let kill_result = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .spawn();
        #[cfg(not(windows))]
        let kill_result = Command::new("kill")
            .arg(pid.to_string())
            .spawn();
        if let Err(e) = kill_result {
            log::log_error(&format!("关闭 DSH 进程树失败 (pid={}): {}", pid, e));
        }
    }
    state.owned.store(false, Ordering::SeqCst);
}

// 供前端调用的启动命令（壳启动时已自动调用，前端可作为兜底重试）
#[tauri::command]
fn launch_dsh(state: State<DshState>) -> Result<String, String> {
    if ensure_dsh_started(&state) {
        let (cmd, args) = launch_cmd_args();
        Ok(format!("launching {} {}", cmd, args.join(" ")))
    } else {
        Ok(format!("already running at {}", dsh_url()))
    }
}

// 供前端轮询的状态命令：返回 DSH 运行状态 + 启动阶段/错误（供前端显示下载安装进度）
#[tauri::command]
fn dsh_status(state: State<DshState>) -> serde_json::Value {
    let up = dsh_is_up();
    let owned = state.owned.load(Ordering::SeqCst);
    let phase = state.phase.lock().map(|p| p.clone()).unwrap_or_else(|_| "idle".to_string());
    let launch_error = state.launch_error.lock().ok().and_then(|g| g.clone());
    serde_json::json!({
        "up": up,
        "owned": owned,
        "url": dsh_url(),
        "phase": phase,
        "launch_error": launch_error,
    })
}

// 监控由本壳启动的 DSH 子进程：每 ~1.5s 探活，意外退出时向前端 emit "dsh_died"。
// 退出条件：子进程被外部清空（None，如托盘 Quit 已 kill），或子进程已退出。
fn watch_dsh_child(handle: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(1500));

        let dsh_state = handle.state::<DshState>();
        let mut guard = match dsh_state.child.lock() {
            Ok(g) => g,
            Err(_) => continue, // 锁被毒化：本轮跳过
        };

        match guard.as_mut() {
            None => break, // 子进程句柄已被外部清空（托盘退出 / 被前端 launch_dsh 顶替），正常退出循环
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        let payload = serde_json::json!({
                            "reason": format!("exit={:?}", status.code()),
                        });
                        let _ = handle.emit("dsh_died", payload.clone());
                        log::log_error(&format!("DSH 子进程异常退出: {}", payload));
                    } else {
                        log::log_info(&format!(
                            "DSH 子进程已退出（code={:?}）",
                            status.code()
                        ));
                    }
                    *guard = None;
                    dsh_state.owned.store(false, Ordering::SeqCst);
                    break;
                }
                Ok(None) => { /* 仍在跑，继续 */ }
                Err(e) => {
                    log::log_error(&format!("watch_dsh_child try_wait 失败: {}", e));
                }
            },
        }
    });
}

fn main() {
    let state = DshState::new();

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![launch_dsh, dsh_status])
        .on_window_event(|window, event| {
            // 拦截主窗口关闭按钮：最小化到托盘（而非退出进程）
            // 仅作用于 "main" 窗口，避免误伤其它潜在窗口
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    let _ = window.hide();
                    api.prevent_close();
                }
            }
        })
        .setup(|app| {
            // 启动壳时自动拉起 DSH（放后台线程，避免 Node.js 下载阻塞窗口显示）
            // AppHandle 可 Clone + Send + 'static，在线程内重新取 State（不逃逸 app 生命周期）
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let dsh_state = handle.state::<DshState>();
                let _ = ensure_dsh_started(&dsh_state);
                // 仅当我们确实拉起了 DSH 时才启动监控线程
                if dsh_state.owned.load(Ordering::SeqCst) {
                    watch_dsh_child(handle.clone());
                }
            });
            // 托盘是增强功能：创建失败不阻塞主程序（远程/受限会话可能拒绝访问系统托盘）
            #[cfg(target_os = "windows")]
            {
                use tauri::menu::{Menu, MenuItem};
                use tauri::tray::TrayIconBuilder;
                let tray_result = (|| -> tauri::Result<()> {
                    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
                    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
                    let menu = Menu::with_items(app, &[&show, &quit])?;
                    let _tray = TrayIconBuilder::with_id("tray")
                        .menu(&menu)
                        .show_menu_on_left_click(true)
                        .on_menu_event(|app, event| match event.id().as_ref() {
                            "quit" => app.exit(0),
                            "show" => {
                                if let Some(w) = app.get_webview_window("main") {
                                    let _ = w.show();
                                    let _ = w.set_focus();
                                }
                            }
                            _ => {}
                        })
                        .build(app)?;
                    Ok(())
                })();
                if let Err(e) = tray_result {
                    eprintln!("tray skipped: {}", e);
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            // 关闭壳时，关闭由本壳启动的 DSH
            if let RunEvent::Exit = event {
                let dsh_state = app_handle.state::<DshState>();
                shutdown_owned_dsh(&dsh_state);
            }
        });
}
