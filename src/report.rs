//! 汇总报告:刷新数据并打印四项统计 + 系统履历。

use crate::{clip, history, pkg, setup, uptime, util};
use std::fs;

pub fn show() -> i32 {
    let ups = uptime::update();
    let pks = pkg::update();
    let cmds = util::cmd_count();
    let clip_total = clip::total();

    let user = std::env::var("USER").unwrap_or_else(|_| "?".into());
    let host = fs::read_to_string("/etc/hostname")
        .unwrap_or_default()
        .trim()
        .to_string();
    let host = if host.is_empty() { "?".to_string() } else { host };
    let since = ups.as_ref().map(|s| s.since.clone()).unwrap_or_default();

    let pkg_line = match &pks {
        Ok(st) => format!("{} 个 · {}", util::thousands(st.count), util::human_bytes(st.bytes)),
        Err(e) => format!("不可用({e})"),
    };
    let up_line = match &ups {
        Ok(st) => util::human_secs(uptime::total_secs(st)),
        Err(e) => format!("不可用({e})"),
    };

    println!();
    println!("   ▄▄▄▄▄▄▄▄▄▄▄▄▄");
    println!("   █ termfetch █    {user}@{host}");
    println!("   ▀▀▀▀▀▀▀▀▀▀▀▀▀    ─────────────────────────────");
    println!("                     yay 包:  {pkg_line}");
    println!("                     命令数:  {} 条", util::thousands(cmds));
    println!("                     开机:    {up_line}");
    println!("                     剪贴板:  {} 字", util::thousands(clip_total));
    if !since.is_empty() {
        println!("                     统计始于 {since}");
    }

    let v = history::collect();
    let mut vitals = Vec::new();
    if let Some(d) = &v.install_date {
        // 天数算不出(或日期在未来)就只报日期,不显示荒谬数字。
        match v.install_days {
            Some(days) if days >= 0 => {
                vitals.push(format!("系统年龄:安装于 {d}(已 {days} 天)"));
            }
            _ => vitals.push(format!("系统年龄:安装于 {d}")),
        }
    }
    if let (Some(i), Some(u), Some(r)) = (v.installed, v.upgraded, v.removed) {
        vitals.push(format!(
            "包操作:  安装 {} · 升级 {} · 卸载 {}",
            util::thousands(i),
            util::thousands(u),
            util::thousands(r)
        ));
    }
    if let Some(n) = v.boots {
        let s = v
            .boots_since
            .map(|d| format!("(记录自 {d})"))
            .unwrap_or_default();
        vitals.push(format!("开机次数:{} 次{s}", util::thousands(n)));
    }
    if let Some(n) = v.logins {
        let s = v
            .logins_since
            .map(|d| format!("(自 {d})"))
            .unwrap_or_default();
        vitals.push(format!("登录记录:{} 条{s}", util::thousands(n)));
    }
    if let (Some(u), Some(t)) = (v.disk_used, v.disk_total) {
        vitals.push(format!(
            "磁盘积累:{} / {}",
            util::human_bytes(u),
            util::human_bytes(t)
        ));
    }
    if let (Some(n), Some(b)) = (v.cache_count, v.cache_bytes) {
        vitals.push(format!(
            "包缓存:  {} 份 · {}",
            util::thousands(n),
            util::human_bytes(b)
        ));
    }
    if !vitals.is_empty() {
        println!("   ────────────── 这台电脑的资历 ────────────────");
        for line in vitals {
            println!("                     {line}");
        }
    }

    let mut hints = Vec::new();
    if !setup::hook_installed() {
        hints.push("bash 钩子未安装,命令数不会增长 → termfetch install");
    }
    if !setup::unit_active() {
        hints.push("守护服务未运行,剪贴板/开机时长不会更新 → termfetch install");
    }
    if !hints.is_empty() {
        println!();
        for h in hints {
            println!("   提示:{h}");
        }
    }
    println!();
    0
}
