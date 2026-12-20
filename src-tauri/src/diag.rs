use chrono::Utc;
use serde::Serialize;
use serde_json::{json, Value};
use std::backtrace::Backtrace;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

struct DiagPaths {
    primary: PathBuf,
    mirror: Option<PathBuf>,
    errors_primary: PathBuf,
    errors_mirror: Option<PathBuf>,
}

static LOG_PATHS: OnceLock<Mutex<DiagPaths>> = OnceLock::new();

#[derive(Serialize)]
struct DiagRecord<'a> {
    ts: String,
    level: &'a str,
    source: &'a str,
    event: &'a str,
    message: &'a str,
    pid: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'a Value>,
}

pub fn init(data_dir: &Path) {
    let logs_dir = data_dir.join("logs");
    let primary = logs_dir.join("ticklite-diag.jsonl");
    let errors_primary = logs_dir.join("ticklite-errors.jsonl");
    let _ = fs::create_dir_all(&logs_dir);

    let mirror = resolve_default_mirror(&primary, "ticklite-diag.jsonl");
    let errors_mirror = resolve_default_mirror(&errors_primary, "ticklite-errors.jsonl");
    if let Some(ref m) = mirror {
        if let Some(p) = m.parent() {
            let _ = fs::create_dir_all(p);
        }
    }

    if let Some(lock) = LOG_PATHS.get() {
        if let Ok(mut guard) = lock.lock() {
            *guard = DiagPaths {
                primary,
                mirror,
                errors_primary,
                errors_mirror,
            };
        }
    } else {
        let _ = LOG_PATHS.set(Mutex::new(DiagPaths {
            primary,
            mirror,
            errors_primary,
            errors_mirror,
        }));
    }
}

fn resolve_default_mirror(primary: &Path, file_name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)?;
    let candidate = base.join("TickLite").join("logs").join(file_name);
    if candidate == primary {
        None
    } else {
        Some(candidate)
    }
}

pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let bt = Backtrace::force_capture().to_string();
        let msg = format!("{info}");
        log_event(
            "error",
            "rust",
            "panic",
            &msg,
            Some(json!({
                "thread": thread,
                "location": location,
                "payload": payload,
                "backtrace": bt,
            })),
        );
        prev(info);
    }));
}

fn append_line(path: &Path, line: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() >= MAX_LOG_BYTES {
            let backup = path.with_extension("1.jsonl");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(path, &backup);
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
        let _ = f.write_all(b"\n");
    }
}

pub fn log_event(level: &str, source: &str, event: &str, message: &str, detail: Option<Value>) {
    let rec = DiagRecord {
        ts: Utc::now().to_rfc3339(),
        level,
        source,
        event,
        message,
        pid: std::process::id(),
        detail: detail.as_ref(),
    };
    let line = match serde_json::to_string(&rec) {
        Ok(s) => s,
        Err(_) => return,
    };
    let is_err_or_warn = matches!(level, "error" | "warn");

    if let Some(lock) = LOG_PATHS.get() {
        if let Ok(guard) = lock.lock() {
            append_line(&guard.primary, &line);
            if let Some(ref m) = guard.mirror {
                append_line(m, &line);
            }
            if is_err_or_warn {
                append_line(&guard.errors_primary, &line);
                if let Some(ref em) = guard.errors_mirror {
                    append_line(em, &line);
                }
            }
            return;
        }
    }

    // Fallback before init()
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        let logs = PathBuf::from(base).join("TickLite").join("logs");
        append_line(&logs.join("ticklite-diag.jsonl"), &line);
        if is_err_or_warn {
            append_line(&logs.join("ticklite-errors.jsonl"), &line);
        }
    }
}

pub fn log_err<E: std::fmt::Display>(context: &str, err: &E) {
    log_event("error", "rust", context, &err.to_string(), None);
}

pub fn log_cmd_result<T, E: std::fmt::Display>(cmd: &str, res: Result<T, E>) -> Result<T, String> {
    match res {
        Ok(val) => Ok(val),
        Err(err) => {
            let msg = err.to_string();
            log_event("error", "rust_cmd", cmd, &msg, None);
            Err(msg)
        }
    }
}

pub fn log_trace(source: &str, event: &str, message: &str, detail: Value) {
    log_event("info", source, event, message, Some(detail));
}

pub fn log_path() -> String {
    if let Some(lock) = LOG_PATHS.get() {
        if let Ok(guard) = lock.lock() {
            return guard.primary.display().to_string();
        }
    }
    String::new()
}

fn read_tail_file(path: &Path, max_lines: usize) -> Vec<String> {
    let Ok(content) = fs::read_to_string(path) else {
        return vec![];
    };
    let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
    let keep = max_lines.max(1);
    if lines.len() > keep {
        lines[lines.len() - keep..].to_vec()
    } else {
        lines
    }
}

pub fn read_tail(max_lines: usize) -> Vec<String> {
    let path = match LOG_PATHS.get().and_then(|l| l.lock().ok().map(|g| g.primary.clone())) {
        Some(p) => p,
        None => return vec![],
    };
    read_tail_file(&path, max_lines)
}

pub fn read_errors_tail(max_lines: usize) -> Vec<String> {
    let path = match LOG_PATHS.get().and_then(|l| l.lock().ok().map(|g| g.errors_primary.clone())) {
        Some(p) => p,
        None => return vec![],
    };
    read_tail_file(&path, max_lines)
}

pub fn clear_logs() {
    if let Some(lock) = LOG_PATHS.get() {
        if let Ok(guard) = lock.lock() {
            let _ = fs::remove_file(&guard.primary);
            let _ = fs::remove_file(&guard.errors_primary);
            if let Some(ref m) = guard.mirror {
                let _ = fs::remove_file(m);
            }
            if let Some(ref em) = guard.errors_mirror {
                let _ = fs::remove_file(em);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diag_writes_errors_to_separate_tail_file() {
        let dir = std::env::temp_dir().join(format!("ticklite_diag_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let logs = dir.join("logs");
        let diag_p = logs.join("ticklite-diag.jsonl");
        let err_p = logs.join("ticklite-errors.jsonl");
        append_line(&diag_p, r#"{"level":"info","event":"boot"}"#);
        append_line(&diag_p, r#"{"level":"error","event":"boom"}"#);
        append_line(&err_p, r#"{"level":"error","event":"boom"}"#);

        let all = read_tail_file(&diag_p, 10);
        let errs = read_tail_file(&err_p, 10);
        assert_eq!(all.len(), 2);
        assert_eq!(errs.len(), 1);
        assert!(errs[0].contains("boom"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_cmd_result_preserves_ok_and_stringifies_err() {
        assert_eq!(log_cmd_result::<_, &str>("test_ok", Ok(42)).unwrap(), 42);
        assert_eq!(log_cmd_result::<i32, _>("test_err", Err("fail_x")).unwrap_err(), "fail_x");
    }
}
