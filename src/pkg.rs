//! yay 包统计:增量解析 /var/log/pacman.log 里的 AUR 安装事件。
//!
//! yay 安装 AUR 包时的特征行:
//! `[PACMAN] Running 'pacman -U --config ... -- /home/xx/.cache/yay/.../x.pkg.tar.zst'`
//! 个数按事件中 `.pkg.tar.*` 文件个数计,体积取文件当时在磁盘上的大小。

use crate::util::*;
use std::fs;
use std::io::{Read, Seek, SeekFrom};

#[derive(Default, Clone)]
pub struct PkgState {
    pub since: String,
    pub offset: u64,
    pub count: u64,
    pub bytes: u64,
}

/// pkg.txt 一行四个 token:`since offset count bytes`。
fn load() -> PkgState {
    let Ok(s) = fs::read_to_string(pkg_path()) else {
        return PkgState::default();
    };
    let t: Vec<&str> = s.split_whitespace().collect();
    if t.len() < 4 {
        return PkgState::default();
    }
    let (Ok(offset), Ok(count), Ok(bytes)) = (t[1].parse(), t[2].parse(), t[3].parse()) else {
        return PkgState::default();
    };
    PkgState {
        since: t[0].to_string(),
        offset,
        count,
        bytes,
    }
}

fn save(st: &PkgState) {
    let _ = fs::create_dir_all(data_dir());
    let _ = atomic_write(
        &pkg_path(),
        &format!("{} {} {} {}\n", st.since, st.offset, st.count, st.bytes),
    );
}

pub fn update() -> Result<PkgState, String> {
    let log = pacman_log_path();
    let len = fs::metadata(&log)
        .map_err(|e| format!("读不了 {}: {e}", log.display()))?
        .len();

    let _lock = UpdateLock::acquire();
    let mut st = load();

    // 首次运行:只建立基线,不回溯历史。
    if st.since.is_empty() {
        st.since = today();
        st.offset = len;
        save(&st);
        return Ok(st);
    }

    // 日志被轮转(新文件比记的 offset 还短):从新文件头重新开始。
    if len < st.offset {
        st.offset = 0;
    }
    if len == st.offset {
        return Ok(st);
    }

    let mut f = fs::File::open(&log).map_err(|e| format!("打不开 {}: {e}", log.display()))?;
    f.seek(SeekFrom::Start(st.offset))
        .map_err(|e| format!("seek 失败: {e}"))?;
    let mut raw = Vec::new();
    f.read_to_end(&mut raw).map_err(|e| format!("读失败: {e}"))?;

    // 行边界必须在原始字节上找:lossy 替换会改变字节长度,
    // 其下标不能当文件 offset 用(否则 offset 虚增会被误判成轮转)。
    let consumed = raw
        .iter()
        .rposition(|&b| b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let text = String::from_utf8_lossy(&raw[..consumed]);

    // 只消费到最后一个完整行为止(pacman 可能正写到半行)。
    for line in text.lines() {
        if !line.contains(".cache/yay") || !line.contains("pacman -U") {
            continue;
        }
        for tok in line.split_whitespace() {
            let tok = tok.trim_matches('\'');
            if tok.contains(".pkg.tar.") {
                st.count = st.count.saturating_add(1);
                // 文件已被清理就按 0 计,不追求追溯。
                st.bytes = st.bytes.saturating_add(fs::metadata(tok).map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    st.offset += consumed as u64;
    save(&st);
    Ok(st)
}
