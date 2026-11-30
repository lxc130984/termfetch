mod clip;
mod history;
mod pkg;
mod report;
mod setup;
mod uptime;
mod util;

pub const README: &str = include_str!("../README.md");

fn main() {
    // 用 args_os 避免 非 UTF-8 参数 直接 panic。
    let args: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("show");
    let code = match cmd {
        "show" => report::show(),
        "install" => setup::install(),
        "uninstall" => setup::uninstall(args.iter().any(|a| a == "--purge")),
        "status" => setup::status(),
        "daemon" => clip::daemon(),
        "clipboard-hit" => {
            clip::clipboard_hit();
            0
        }
        "doc" => {
            println!("{README}");
            0
        }
        "help" | "--help" | "-h" => {
            print_usage();
            0
        }
        other => {
            eprintln!("termfetch: 未知命令「{other}」\n");
            print_usage();
            2
        }
    };
    std::process::exit(code);
}

fn print_usage() {
    println!(
        "termfetch — 个人使用统计:yay 包 / bash 命令数 / 开机时长 / 剪贴板字数\n\
         \n\
         用法:termfetch <命令>\n\
         \n\
           (无命令)     显示统计汇总(顺带刷新数据)\n\
           install      安装:bash 钩子 + systemd 守护 + 初始化数据 + 放置文档\n\
           status       检查安装状态与数据文件健康情况\n\
           uninstall    移除钩子与 systemd 单元(数据保留;加 --purge 全部删净)\n\
           daemon       剪贴板/开机时长守护(由 systemd 运行,一般不手动跑)\n\
           clipboard-hit [内部] 由 wl-paste 调起,统计一次剪贴板内容\n\
           doc          打印完整文档\n\
         \n\
         数据与文档目录:{}",
        util::data_dir().display()
    );
}
