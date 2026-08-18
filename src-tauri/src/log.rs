// log.rs — 文件日志（GUI 子系统无 stdout / stderr → 必须落盘才能看到）
//
// 设计要点：
//   1. 不引入新依赖（不用 chrono / time crate），所有日期时间均用 std::time::SystemTime
//   2. 永不 panic：所有 IO 用 if let Ok / match 包裹（GUI 子系统 panic 用户看不到）
//   3. 懒初始化：首次调用时建目录 + 打开当天的文件，后续复用
//   4. 日期变更自动滚动：跨日时重新打开 app-YYYYMMDD.log
//   5. Windows 下额外调用 OutputDebugStringW（裸 FFI，无新依赖），便于
//      DebugView / VS Output 即时观察（无需打开日志文件）
//
// 文件路径：%LOCALAPPDATA%\dsh-client-shell\logs\app-YYYYMMDD.log
// 行格式  ：[YYYY-MM-DD HH:MM:SS.mmm] [LEVEL] message\n
//          其中 LEVEL ∈ {INFO, ERROR, PHASE}

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

// 懒初始化的日志状态：单 Mutex 保护 file + 当天日期
// 日期滚动时直接关旧 file、开新 file，避免另起全局。
struct LogState {
    file: Option<File>,
    date: Option<String>,
}
static LOG_STATE: Mutex<LogState> = Mutex::new(LogState {
    file: None,
    date: None,
});

// Windows Debug 输出（裸 FFI，零依赖）。
// 注意：OutputDebugStringW 需要 UTF-16 + NUL 终止。
#[cfg(windows)]
extern "system" {
    fn OutputDebugStringW(lp_output_string: *const u16);
}

// 日志目录：与 node_runtime_dir() 同根（%LOCALAPPDATA%\dsh-client-shell\logs）
fn log_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned());
    PathBuf::from(base).join("dsh-client-shell").join("logs")
}

// unix 秒（UTC）→ (年, 月, 日)。Howard Hinnant 算法（无外部 crate 依赖）。
// 返回 i32 年（足以覆盖 ±2^31 区间）、u32 月日。
fn civil_from_unix(secs: u64) -> (i32, u32, u32) {
    let days = (secs / 86_400) as i64; // 自 1970-01-01 起的整天数
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146_096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y_pre = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m_raw = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let y_final = if m_raw <= 2 { y_pre + 1 } else { y_pre };
    (y_final as i32, m_raw as u32, d)
}

// 当天日期字符串 YYYYMMDD（UTC）— 文件名后缀
fn today_str() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil_from_unix(secs);
    format!("{:04}{:02}{:02}", y, m, d)
}

// 构造日志行的前缀：[YYYY-MM-DD HH:MM:SS.mmm] [LEVEL]
fn line_prefix(level: &str) -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    let ms = dur.subsec_millis();
    let (y, m, d) = civil_from_unix(secs);
    let s_of_day = secs % 86_400;
    let hh = s_of_day / 3600;
    let mm = (s_of_day % 3600) / 60;
    let ss = s_of_day % 60;
    format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}] [{}] ",
        y, m, d, hh, mm, ss, ms, level
    )
}

// 核心写入：先 OutputDebugStringW（Windows）→ 再追加到当日文件
fn write_log(level: &str, msg: &str) {
    let line = format!("{}{}\n", line_prefix(level), msg);

    // 1) OutputDebugStringW（Windows 裸 FFI，零依赖；DebugView / VS Output 可观察）
    #[cfg(windows)]
    {
        let mut wide: Vec<u16> = line.encode_utf16().collect();
        wide.push(0); // NUL 终止
        unsafe {
            OutputDebugStringW(wide.as_ptr());
        }
    }

    // 2) 文件落盘：永不 panic；日期滚动自动 reopen
    if let Ok(mut state) = LOG_STATE.lock() {
        let date = today_str();
        let needs_reopen = state.date.as_deref() != Some(date.as_str());
        if needs_reopen {
            // 先关闭旧 file（drop 由 Option::take 触发）
            state.file = None;
            // 建目录（失败 → 本次放弃写入，不 panic）
            if std::fs::create_dir_all(log_dir()).is_err() {
                return;
            }
            let path = log_dir().join(format!("app-{}.log", date));
            match OpenOptions::new().create(true).append(true).open(&path) {
                Ok(f) => {
                    state.file = Some(f);
                    state.date = Some(date);
                }
                Err(_) => return, // 打不开当日文件：放弃本次写入
            }
        }
        if let Some(f) = state.file.as_mut() {
            // 写失败也仅丢弃：日志不应阻塞主流程
            let _ = f.write_all(line.as_bytes());
            let _ = f.flush();
        }
    }
}

pub fn log_info(msg: &str) {
    write_log("INFO", msg);
}

pub fn log_error(msg: &str) {
    write_log("ERROR", msg);
}

pub fn log_phase(phase: &str) {
    write_log("PHASE", phase);
}