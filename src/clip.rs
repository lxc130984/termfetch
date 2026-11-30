//! 剪贴板:wl-paste --watch 事件驱动监听,只记字符数,内容绝不落盘。

use crate::util::*;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

pub fn total() -> u64 {
    fs::read_to_string(clipboard_path())
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// 由 `wl-paste --watch termfetch clipboard-hit` 调起:stdin 是新的剪贴板内容。
pub fn clipboard_hit() {
    let mut raw = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut raw);
    // 守护刚启动的初始同步事件(剪贴板里早就有的内容)不计入。
    let skip = skip_first_clip_path();
    if skip.exists() {
        let _ = fs::remove_file(&skip);
        return;
    }
    // 按 Unicode 字符数计(不是字节数),中文一个字算一个。
    let n = String::from_utf8_lossy(&raw).chars().count() as u64;
    if n == 0 {
        return;
    }
    let _lock = UpdateLock::acquire();
    let _ = atomic_write(&clipboard_path(), &format!("{}\n", total().saturating_add(n)));
}

/// 常驻守护:剪贴板监听 + 每 10 分钟记一次开机时长。由 systemd 用户服务运行。
pub fn daemon() -> i32 {
    if already_running() {
        eprintln!("termfetch: 守护进程已在运行,本次退出");
        return 0;
    }
    eprintln!("termfetch daemon 已启动(剪贴板字数 + 开机时长)");
    let _ = crate::uptime::update();

    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(600));
        let _ = crate::uptime::update();
    });

    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("termfetch"));
    let mut backoff = 5u64;
    loop {
        let started = Instant::now();
        // 放行前先清理上轮可能残留的标记,再放新标记:跳过本次启动的初始同步。
        let _ = fs::remove_file(skip_first_clip_path());
        let _ = fs::write(skip_first_clip_path(), "1");
        let mut cmd = Command::new("wl-paste");
        cmd.arg("--watch").arg(&exe).arg("clipboard-hit");
        if let Some(wd) = resolve_wayland_display() {
            // WAYLAND_DISPLAY 缺失或失效(比如重新登录后换了 socket)时自动修正。
            cmd.env("WAYLAND_DISPLAY", wd);
        }
        let result = cmd.status();
        // watcher 已退出,标记不再有效,防止误跳过之后真实的复制。
        let _ = fs::remove_file(skip_first_clip_path());
        match result {
            Ok(s) => eprintln!("termfetch: wl-paste 退出({s}),{backoff} 秒后重试"),
            Err(e) => eprintln!("termfetch: 启动 wl-paste 失败:{e},{backoff} 秒后重试"),
        }
        let ran_long = started.elapsed() > Duration::from_secs(60);
        if ran_long {
            backoff = 5;
        }
        std::thread::sleep(Duration::from_secs(backoff));
        if !ran_long {
            backoff = (backoff * 2).min(60);
        }
    }
}

fn already_running() -> bool {
    let path = daemon_pid_path();
    let _ = fs::create_dir_all(data_dir());
    if let Ok(pid) = fs::read_to_string(&path) {
        // 校验 pid 背后确实还是一个 termfetch,防止 pid 被无关进程复用后误判。
        if process_is_termfetch(pid.trim()) {
            return true;
        }
    }
    let _ = fs::write(&path, format!("{}\n", std::process::id()));
    false
}

/// 当前 WAYLAND_DISPLAY 指向的 socket 存在就用它;否则在 XDG_RUNTIME_DIR 里
/// 找最新的 wayland-* socket(应对重新登录后 socket 改名)。
fn resolve_wayland_display() -> Option<String> {
    let rd = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(v) => PathBuf::from(v),
        None => PathBuf::from(format!("/run/user/{}", uid()?)),
    };
    if let Some(wd) = std::env::var_os("WAYLAND_DISPLAY") {
        if rd.join(&wd).exists() {
            return None; // 环境变量本身有效,不用覆盖
        }
    }
    let mut best: Option<(SystemTime, String)> = None;
    let entries = fs::read_dir(&rd).ok()?;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("wayland-") && !name.ends_with(".lock") {
            let mtime = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
                best = Some((mtime, name));
            }
        }
    }
    best.map(|(_, name)| name)
}

fn uid() -> Option<u32> {
    let s = fs::read_to_string("/proc/self/status").ok()?;
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}
