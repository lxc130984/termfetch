//! 路径、原子写、互斥锁、格式化等公共工具。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn data_dir() -> PathBuf {
    home().join(".local/state/termfetch")
}

pub fn cmd_count_path() -> PathBuf {
    data_dir().join("cmd.count")
}

pub fn clipboard_path() -> PathBuf {
    data_dir().join("clipboard.txt")
}

pub fn uptime_path() -> PathBuf {
    data_dir().join("uptime.txt")
}

pub fn pkg_path() -> PathBuf {
    data_dir().join("pkg.txt")
}

pub fn update_lock_path() -> PathBuf {
    data_dir().join(".update.lock")
}

pub fn daemon_pid_path() -> PathBuf {
    data_dir().join("daemon.pid")
}

/// wl-paste --watch 启动时会把剪贴板当前内容报一次(初始同步,不是真实复制)。
/// 守护启动前放这个标记,clipboard-hit 消费掉它来跳过那一次。
pub fn skip_first_clip_path() -> PathBuf {
    data_dir().join("skip-first-clip")
}

pub fn bin_path() -> PathBuf {
    home().join(".local/bin/termfetch")
}

pub fn bashrc_path() -> PathBuf {
    home().join(".bashrc")
}

pub fn unit_path() -> PathBuf {
    home().join(".config/systemd/user/termfetch.service")
}

/// pacman 日志路径;可用环境变量 TERMFETCH_PACMAN_LOG 覆盖(测试用)。
pub fn pacman_log_path() -> PathBuf {
    std::env::var_os("TERMFETCH_PACMAN_LOG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/var/log/pacman.log"))
}

/// 原子写:先写带 pid 后缀的临时文件再 rename,读方永远看不到半截文件。
/// 保留被替换文件原有的权限(比如 0600 的 bashrc)。
pub fn atomic_write(path: &Path, contents: &str) -> std::io::Result<()> {
    let tmp = tmp_path(path);
    fs::write(&tmp, contents)?;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.file_type().is_symlink() {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
    }
    fs::rename(&tmp, path)
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "termfetch".into());
    name.push_str(&format!(".{}.tmp", std::process::id()));
    path.with_file_name(name)
}

/// pid 对应的进程是否还是一个活着的 termfetch(防 pid 被无关进程复用)。
pub fn process_is_termfetch(pid: &str) -> bool {
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let dir = Path::new("/proc").join(pid);
    if !dir.exists() {
        return false;
    }
    match fs::read(dir.join("cmdline")) {
        Ok(c) => String::from_utf8_lossy(&c).contains("termfetch"),
        Err(_) => true, // 活着但读不了 cmdline:保守按"在运行"处理
    }
}

/// 轻量互斥:防止两个 termfetch 进程同时做"读-改-写"造成重复计数。
/// 锁文件内容是持有者 pid;持锁进程死了或 pid 被复用成无关进程才清锁。
/// 拿不到锁时等待最多 10 秒,超时后照常执行(宁可冒极小风险也不卡死)。
pub struct UpdateLock(Option<(PathBuf, u32)>);

impl UpdateLock {
    pub fn acquire() -> UpdateLock {
        let path = update_lock_path();
        let pid = std::process::id();
        let _ = fs::create_dir_all(data_dir());
        use std::io::Write;
        for _ in 0..200 {
            let created = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .and_then(|mut f| f.write_all(pid.to_string().as_bytes()));
            match created {
                Ok(_) => return UpdateLock(Some((path, pid))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    match fs::read_to_string(&path) {
                        Ok(content) => {
                            let holder = content.trim();
                            if holder.is_empty() {
                                // 持有者可能正在写入,稍等
                            } else if process_is_termfetch(holder) {
                                std::thread::sleep(Duration::from_millis(50));
                                continue;
                            } else {
                                // 持锁进程已死(pid 复用/非数字残留),清掉重试
                                let _ = fs::remove_file(&path);
                                continue;
                            }
                        }
                        Err(_) => (), // 瞬时读失败,稍等重试
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => {
                    eprintln!("termfetch: 建锁失败({e}),不加锁继续执行");
                    return UpdateLock(None);
                }
            }
        }
        eprintln!("termfetch: 等锁超时,不加锁继续执行");
        UpdateLock(None)
    }
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        if let Some((p, pid)) = &self.0 {
            // 只删属于自己的锁:锁可能已被判定陈旧而清走、被别人重建。
            if let Ok(c) = fs::read_to_string(p) {
                if c.trim() == pid.to_string() {
                    let _ = fs::remove_file(p);
                }
            }
        }
    }
}

/// 命令数 = cmd.count 的字节数(bash 钩子每条命令追加 1 字节)。
pub fn cmd_count() -> u64 {
    fs::metadata(cmd_count_path()).map(|m| m.len()).unwrap_or(0)
}

pub fn today() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_secs().to_string())
                .unwrap_or_else(|_| "unknown".into())
        })
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*b as char);
    }
    out
}

pub fn human_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

pub fn human_secs(s: f64) -> String {
    let s = s as u64;
    let (d, h, m) = (s / 86400, (s % 86400) / 3600, (s % 3600) / 60);
    if d > 0 {
        format!("{d} 天 {h} 小时")
    } else if h > 0 {
        format!("{h} 小时 {m} 分")
    } else {
        format!("{m} 分")
    }
}

/// mtime 距现在多久,用于 status 展示。
pub fn ago(path: &Path) -> String {
    let Ok(t) = fs::metadata(path).and_then(|m| m.modified()) else {
        return "—".into();
    };
    let Ok(el) = t.elapsed() else {
        return "刚刚".into();
    };
    let s = el.as_secs();
    if s < 60 {
        "刚刚".into()
    } else if s < 3600 {
        format!("{} 分钟前", s / 60)
    } else if s < 86400 {
        format!("{} 小时前", s / 3600)
    } else {
        format!("{} 天前", s / 86400)
    }
}

pub fn in_path(cmd: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(cmd).exists())
}
