//! 开机总时长:按"开机会话"记账。
//!
//! /proc/uptime 每次重启清零,/proc/sys/kernel/random/boot_id 每次开机唯一。
//! 每次更新时记录当前 boot 见过的最大 uptime;发现 boot_id 变了就把上一段
//! 结转进总数。paid_boot_id 保证同一会话只结转一次(即使两个进程交错写)。

use crate::util::*;
use std::fs;

#[derive(Default, Clone)]
pub struct UptimeState {
    pub since: String,
    pub paid_total_secs: f64,
    /// 已结转过的 boot_id,"-" 表示还没有结转过任何会话。
    pub paid_boot_id: String,
    pub cur_boot_id: String,
    pub cur_boot_max_secs: f64,
}

fn read_proc() -> Option<(String, f64)> {
    let bid = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let up = fs::read_to_string("/proc/uptime").ok()?;
    let u = up.split_whitespace().next()?.parse::<f64>().ok()?;
    Some((bid.trim().to_string(), u))
}

/// uptime.txt 一行五个 token:`since paid_total paid_boot cur_boot cur_max`。
fn load() -> UptimeState {
    let Ok(s) = fs::read_to_string(uptime_path()) else {
        return UptimeState::default();
    };
    let t: Vec<&str> = s.split_whitespace().collect();
    if t.len() < 5 {
        return UptimeState::default();
    }
    let (Ok(total), Ok(cur_max)) = (t[1].parse(), t[4].parse()) else {
        return UptimeState::default();
    };
    UptimeState {
        since: t[0].to_string(),
        paid_total_secs: total,
        paid_boot_id: t[2].to_string(),
        cur_boot_id: t[3].to_string(),
        cur_boot_max_secs: cur_max,
    }
}

fn save(st: &UptimeState) {
    let _ = fs::create_dir_all(data_dir());
    let _ = atomic_write(
        &uptime_path(),
        &format!(
            "{} {:.3} {} {} {:.3}\n",
            st.since,
            st.paid_total_secs,
            st.paid_boot_id,
            st.cur_boot_id,
            st.cur_boot_max_secs
        ),
    );
}

/// 总时长 = 已结转部分 + 当前尚未结转会话的最大 uptime。
pub fn total_secs(st: &UptimeState) -> f64 {
    let cur = if st.paid_boot_id == st.cur_boot_id {
        0.0
    } else {
        st.cur_boot_max_secs
    };
    st.paid_total_secs + cur
}

pub fn update() -> Result<UptimeState, String> {
    let (bid, up) = read_proc().ok_or("读不了 /proc/uptime 或 boot_id")?;
    let _lock = UpdateLock::acquire();
    let mut st = load();

    if st.since.is_empty() {
        st.since = today();
        st.paid_boot_id = "-".into();
        st.cur_boot_id = bid;
        st.cur_boot_max_secs = up;
        save(&st);
        return Ok(st);
    }

    if bid == st.cur_boot_id {
        st.cur_boot_max_secs = st.cur_boot_max_secs.max(up);
    } else {
        if st.paid_boot_id != st.cur_boot_id {
            st.paid_total_secs += st.cur_boot_max_secs;
            st.paid_boot_id = st.cur_boot_id.clone();
        }
        st.cur_boot_id = bid;
        st.cur_boot_max_secs = up;
    }
    save(&st);
    Ok(st)
}
