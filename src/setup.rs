//! 安装/卸载/状态检查:管理 bash 钩子、systemd 用户单元、二进制与数据文件。

use crate::util;
use crate::util::*;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const HOOK_MARK_BEGIN: &str = "# >>> termfetch >>>";
pub const HOOK_MARK_END: &str = "# <<< termfetch <<<";

pub const HOOK_BLOCK: &str = r#"# >>> termfetch >>> 个人统计钩子(termfetch uninstall 会移除这段)
__termfetch_cmd() { printf x >> "$HOME/.local/state/termfetch/cmd.count" 2>/dev/null; }
PROMPT_COMMAND="__termfetch_cmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
# <<< termfetch <<<"#;

pub const UNIT_NAME: &str = "termfetch.service";

pub const UNIT: &str = r#"[Unit]
Description=termfetch 守护:剪贴板字数 + 开机时长
After=graphical-session.target

[Service]
ExecStart=%h/.local/bin/termfetch daemon
Restart=on-failure
RestartSec=10

[Install]
WantedBy=default.target
"#;

pub fn hook_installed() -> bool {
    fs::read_to_string(bashrc_path())
        .map(|s| s.contains(HOOK_MARK_BEGIN))
        .unwrap_or(false)
}

pub fn unit_active() -> bool {
    Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", UNIT_NAME])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// .bashrc 若是符号链接(dotfiles 管理),rename 会把它替换成普通文件、
/// 真实文件从此不再生效,所以遇到软链接一律拒绝操作。
fn check_not_symlink(path: &std::path::Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(md) if md.file_type().is_symlink() => Err(format!(
            "{} 是符号链接,为不破坏你的 dotfiles 结构已跳过;请参考 termfetch doc 手动处理",
            path.display()
        )),
        _ => Ok(()),
    }
}

pub fn install() -> i32 {
    let mut ok = true;
    let _ = fs::create_dir_all(data_dir());
    let _ = fs::create_dir_all(home().join(".local/bin"));
    let _ = fs::create_dir_all(home().join(".config/systemd/user"));

    // 1. 复制二进制到 ~/.local/bin(systemd 单元用绝对路径引用它)
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("termfetch"));
    let dest = bin_path();
    let same = exe
        .canonicalize()
        .ok()
        .zip(dest.canonicalize().ok())
        .is_some_and(|(a, b)| a == b);
    if same {
        println!("· 二进制已在位:{}", dest.display());
    } else {
        // 不直接 copy 到目标:守护进程正从它运行,O_TRUNC 会报 ETXTBSY。
        // 先复制到临时名再 rename(换 inode,不影响运行中的进程)。
        let tmp = dest.with_file_name(format!("termfetch.{}.tmp", std::process::id()));
        let copied = fs::copy(&exe, &tmp).and_then(|_| fs::rename(&tmp, &dest));
        match copied {
            Ok(_) => println!("✓ 二进制已安装:{}", dest.display()),
            Err(e) => {
                ok = false;
                eprintln!("✗ 复制二进制失败:{e}");
            }
        }
    }

    // 2. 初始化/刷新状态(首次运行会建立基线,不回溯历史)
    match crate::uptime::update() {
        Ok(st) => println!("✓ 开机时长开始记录(自 {})", st.since),
        Err(e) => {
            ok = false;
            eprintln!("✗ {e}");
        }
    }
    match crate::pkg::update() {
        Ok(st) => println!("✓ yay 包统计开始记录(自 {},基线 offset={})", st.since, st.offset),
        Err(e) => {
            ok = false;
            eprintln!("✗ {e}");
        }
    }
    if !clipboard_path().exists() {
        let _ = fs::create_dir_all(data_dir());
        let _ = atomic_write(&clipboard_path(), "0\n");
    }
    println!("✓ 数据目录:{}", data_dir().display());

    // 3. bash 钩子
    match install_hook() {
        Ok(m) => println!("{m}"),
        Err(e) => {
            ok = false;
            eprintln!("✗ {e}");
        }
    }

    // 4. systemd 用户服务
    match install_unit() {
        Ok(m) => println!("{m}"),
        Err(e) => {
            ok = false;
            eprintln!("✗ {e}");
        }
    }

    // 5. 文档副本放进数据目录,忘了随时看
    match fs::write(data_dir().join("README.md"), crate::README) {
        Ok(_) => println!("✓ 文档已放到 {}/README.md", data_dir().display()),
        Err(e) => {
            ok = false;
            eprintln!("✗ 写文档失败:{e}");
        }
    }

    // 6. 把 Wayland 会话环境导入 user manager(幂等,帮助守护连上 wayland)
    let _ = Command::new("systemctl")
        .args(["--user", "import-environment", "WAYLAND_DISPLAY", "XDG_SESSION_TYPE"])
        .status();

    println!();
    println!("完成。新开一个终端(或 source ~/.bashrc)后命令计数生效。");
    println!("随时运行 termfetch 看统计,termfetch status 看健康状态。");
    if ok {
        0
    } else {
        1
    }
}

fn install_hook() -> Result<String, String> {
    let path = bashrc_path();
    check_not_symlink(&path)?;
    let cur = fs::read_to_string(&path).unwrap_or_default();
    if cur.contains(HOOK_MARK_BEGIN) {
        return Ok(format!("· bash 钩子已存在:{}", path.display()));
    }
    let mut new = cur;
    if !new.is_empty() && !new.ends_with('\n') {
        new.push('\n');
    }
    new.push('\n');
    new.push_str(HOOK_BLOCK);
    new.push('\n');
    atomic_write(&path, &new).map_err(|e| format!("写 {} 失败:{e}", path.display()))?;
    Ok(format!("✓ bash 钩子已追加:{}", path.display()))
}

fn install_unit() -> Result<String, String> {
    let path = unit_path();
    atomic_write(&path, UNIT).map_err(|e| format!("写 {} 失败:{e}", path.display()))?;
    for args in [
        ["--user", "daemon-reload"].as_slice(),
        ["--user", "enable", "--now", UNIT_NAME].as_slice(),
    ] {
        let out = Command::new("systemctl")
            .args(args)
            .output()
            .map_err(|e| format!("调 systemctl 失败:{e}"))?;
        if !out.status.success() {
            return Err(format!(
                "systemctl {} 失败:{}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
    }
    // 若服务已在运行,重启加载刚更新的二进制(没运行则不动)。
    let _ = Command::new("systemctl")
        .args(["--user", "try-restart", UNIT_NAME])
        .stderr(Stdio::null())
        .output();
    Ok(format!("✓ systemd 用户服务已启用并启动:{UNIT_NAME}"))
}

pub fn uninstall(purge: bool) -> i32 {
    for args in [
        ["--user", "disable", "--now", UNIT_NAME].as_slice(),
        ["--user", "reset-failed", UNIT_NAME].as_slice(),
    ] {
        let _ = Command::new("systemctl")
            .args(args)
            .stderr(Stdio::null())
            .output();
    }
    let unit = unit_path();
    if unit.exists() {
        match fs::remove_file(&unit) {
            Ok(_) => println!("✓ 已删除 {}", unit.display()),
            Err(e) => eprintln!("✗ 删 {} 失败:{e}", unit.display()),
        }
    } else {
        println!("· systemd 单元不存在,跳过");
    }
    let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();

    match remove_hook() {
        Ok(m) => println!("{m}"),
        Err(e) => eprintln!("✗ {e}"),
    }

    if purge {
        let _ = fs::remove_dir_all(data_dir());
        println!("✓ 已删除数据目录 {}", data_dir().display());
        let _ = fs::remove_file(bin_path());
        println!("✓ 已删除 {}", bin_path().display());
    } else {
        println!("· 数据保留在 {}(要彻底清除:termfetch uninstall --purge)", data_dir().display());
    }
    println!("· 已开着的终端要重开一次,计数才会彻底停。");
    0
}

fn remove_hook() -> Result<String, String> {
    let path = bashrc_path();
    check_not_symlink(&path)?;
    let cur = fs::read_to_string(&path).map_err(|e| format!("读 {} 失败:{e}", path.display()))?;
    if !cur.contains(HOOK_MARK_BEGIN) {
        return Ok(format!("· {} 中没有钩子,跳过", path.display()));
    }
    // 标记块不完整(比如只有 >>> 没有 <<<)时宁可不删,也不能误删后面的用户配置。
    let begins = cur
        .lines()
        .filter(|l| l.trim_start().starts_with(HOOK_MARK_BEGIN))
        .count();
    let ends = cur
        .lines()
        .filter(|l| l.trim_start().starts_with(HOOK_MARK_END))
        .count();
    if begins != ends {
        return Err(format!(
            "{} 中 termfetch 标记块不完整({begins} 个开始 / {ends} 个结束),为避免误删配置请手动处理",
            path.display()
        ));
    }
    let mut out = String::new();
    let mut skipping = false;
    for line in cur.lines() {
        if line.trim_start().starts_with(HOOK_MARK_BEGIN) {
            skipping = true;
            continue;
        }
        if skipping && line.trim_start().starts_with(HOOK_MARK_END) {
            skipping = false;
            continue;
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    atomic_write(&path, &out).map_err(|e| format!("写 {} 失败:{e}", path.display()))?;
    Ok(format!("✓ 已从 {} 移除钩子", path.display()))
}

pub fn status() -> i32 {
    println!("termfetch 安装状态");
    println!("──────────────────────────────────────────");
    println!("bash 钩子:     {}", yn(hook_installed()));
    println!(
        "守护服务:     {}",
        Command::new("systemctl")
            .args(["--user", "is-active", UNIT_NAME])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "未知".into())
    );
    println!();
    println!("数据文件:");
    for (name, path) in [
        ("cmd.count", cmd_count_path()),
        ("clipboard.txt", clipboard_path()),
        ("uptime.txt", uptime_path()),
        ("pkg.txt", pkg_path()),
        ("README.md", data_dir().join("README.md")),
    ] {
        match fs::metadata(&path) {
            Ok(m) => println!(
                "  {:<14} {:>10}  更新于 {}",
                name,
                util::human_bytes(m.len()),
                ago(&path)
            ),
            Err(_) => println!("  {:<14} 不存在(首次用到时会自动创建)", name),
        }
    }
    println!();
    let pkgs = crate::pkg::update()
        .map(|s| util::thousands(s.count))
        .unwrap_or_else(|_| "不可用".into());
    println!(
        "当前数值:命令 {} 条 · 剪贴板 {} 字 · yay 包 {} 个",
        util::thousands(util::cmd_count()),
        util::thousands(crate::clip::total()),
        pkgs
    );
    println!();
    println!("依赖检查:pacman.log {} · wl-paste {}",
        yn(fs::metadata(pacman_log_path()).is_ok()),
        yn(util::in_path("wl-paste"))
    );
    println!("详细文档:{} 或运行 termfetch doc", data_dir().join("README.md").display());
    0
}

fn yn(b: bool) -> &'static str {
    if b {
        "正常"
    } else {
        "缺失"
    }
}
