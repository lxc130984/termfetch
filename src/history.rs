//! "这台电脑的资历":从系统深处现读的历史数据,全部只读、不落任何新文件。
//!
//! 数据源:
//! - /var/log/pacman.log 首行时间戳 = 系统安装日;全量扫描统计包操作次数
//! - journalctl --list-boots = 历次开机(需要持久化 journal)
//! - last(wtmp)= 登录会话史
//! - df / = 磁盘积累
//! - /var/cache/pacman/pkg = 缓存的包版本数与体积

use crate::util::pacman_log_path;
use std::fs;
use std::process::Command;

#[derive(Default)]
pub struct Vitals {
    pub install_date: Option<String>,
    pub install_days: Option<i64>,
    pub installed: Option<u64>,
    pub upgraded: Option<u64>,
    pub removed: Option<u64>,
    pub boots: Option<u64>,
    pub boots_since: Option<String>,
    pub logins: Option<u64>,
    pub logins_since: Option<String>,
    pub disk_used: Option<u64>,
    pub disk_total: Option<u64>,
    pub cache_count: Option<u64>,
    pub cache_bytes: Option<u64>,
}

pub fn collect() -> Vitals {
    let mut v = Vitals::default();
    pacman_log(&mut v);
    if let Some((n, d)) = boots() {
        v.boots = Some(n);
        v.boots_since = d;
    }
    if let Some((n, d)) = logins() {
        v.logins = Some(n);
        v.logins_since = d;
    }
    if let Some((used, total)) = disk() {
        v.disk_used = Some(used);
        v.disk_total = Some(total);
    }
    if let Some((n, b)) = pkg_cache() {
        v.cache_count = Some(n);
        v.cache_bytes = Some(b);
    }
    v
}

/// 一遍扫描 pacman.log:拿到首行日期(=安装日)和三类包操作计数。
/// 按原始字节读再逐行 lossy:某行混入非法 UTF-8 时只影响那一行,
/// 不能像 lines() 那样在 Err 处截断整个迭代、静默漏计后面的统计。
fn pacman_log(v: &mut Vitals) {
    let Ok(raw) = fs::read(pacman_log_path()) else {
        return;
    };
    let (mut inst, mut upg, mut rm) = (0u64, 0u64, 0u64);
    for raw_line in raw.split(|&b| b == b'\n') {
        let line = String::from_utf8_lossy(raw_line);
        let line = line.as_ref();
        if v.install_date.is_none() {
            // 首行形如 [2025-12-09T07:08:45+0000] ...
            if let Some(date) = line.get(1..11) {
                if is_iso_date(date) {
                    v.install_date = Some(date.to_string());
                }
            }
        }
        if line.contains("[ALPM] installed ") {
            inst = inst.saturating_add(1);
        } else if line.contains("[ALPM] upgraded ") {
            upg = upg.saturating_add(1);
        } else if line.contains("[ALPM] removed ") {
            rm = rm.saturating_add(1);
        }
    }
    v.installed = Some(inst);
    v.upgraded = Some(upg);
    v.removed = Some(rm);
    if let Some(d) = &v.install_date {
        v.install_days = days_since(d);
    }
}

/// 历次开机数与最早记录日期。journal 没持久化时返回 None(只剩本次开机的记录,
/// 数字没有意义)。
fn boots() -> Option<(u64, Option<String>)> {
    if !fs::metadata("/var/log/journal").is_ok_and(|m| m.is_dir()) {
        return None;
    }
    let out = Command::new("journalctl")
        .args(["--list-boots", "--no-pager"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let data: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with("IDX"))
        .collect();
    if data.is_empty() {
        return None;
    }
    Some((data.len() as u64, data.first().and_then(|l| find_iso_date(l))))
}

/// 登录会话记录数与最早一条的日期。时间格式用 iso(输出自带 YYYY-MM-DD,
/// 不受 locale 影响;full-iso 在部分 util-linux 上不被接受)。
fn logins() -> Option<(u64, Option<String>)> {
    let run = |args: &[&str]| -> Option<(u64, Option<String>)> {
        let out = Command::new("last").args(args).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        // 末尾的 "wtmp 开始/begins ..." 是表尾说明,不算会话。
        let data: Vec<&str> = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with("wtmp"))
            .collect();
        if data.is_empty() {
            return None;
        }
        Some((data.len() as u64, data.last().and_then(|l| find_iso_date(l))))
    };
    run(&["--time-format=iso", "--nohostname"]).or_else(|| run(&["--time-format=iso"]))
}

/// 根文件系统的已用/总字节。找第一行首列为纯数字的行(跳过本地化的表头)。
fn disk() -> Option<(u64, u64)> {
    let out = Command::new("df")
        .args(["-B1", "--output=used,size", "/"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match (it.next(), it.next()) {
            (Some(a), Some(b)) if a.parse::<u64>().is_ok() => {
                return Some((a.parse().ok()?, b.parse().ok()?));
            }
            _ => continue,
        }
    }
    None
}

/// pacman 缓存里的包文件个数与总大小(升级史的直接证据)。
/// .sig 签名文件不成对计为包。
fn pkg_cache() -> Option<(u64, u64)> {
    let rd = fs::read_dir("/var/cache/pacman/pkg").ok()?;
    let (mut count, mut bytes) = (0u64, 0u64);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.contains(".pkg.tar.") && !name.ends_with(".sig") {
            count = count.saturating_add(1);
            if let Ok(m) = e.metadata() {
                bytes = bytes.saturating_add(m.len());
            }
        }
    }
    Some((count, bytes))
}

// ---------- 日期小工具(不引 chrono,自己算民用日期) ----------

fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// 在任意文本里找第一个 YYYY-MM-DD。用 get() 取窗口:遇到多字节字符
/// (中英文混合的 journal/last 输出)下标可能不在字符边界上,get 会返回
/// None 而不是 panic。
fn find_iso_date(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() < 10 {
        return None;
    }
    for i in 0..=b.len() - 10 {
        if let Some(w) = s.get(i..i + 10) {
            if is_iso_date(w) {
                return Some(w.to_string());
            }
        }
    }
    None
}

/// 今天距某日期多少天。日期来自 `date +%F`,同为本地时区,差一天以内无妨。
fn days_since(date: &str) -> Option<i64> {
    let today = crate::util::today();
    let a = civil_days(&today)?;
    let b = civil_days(date)?;
    Some(a - b)
}

/// YYYY-MM-DD -> 自公元纪元起的天数(Hinnant 算法,纯整数、无溢出风险)。
fn civil_days(s: &str) -> Option<i64> {
    let mut it = s.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}
