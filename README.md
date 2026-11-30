# termfetch — 个人使用统计工具

统计四件事,**只从安装那天开始记,不回溯历史**:

1. **yay 下载的包** — 个数与总体积(指 AUR 包,即通过 `pacman -U ~/.cache/yay/...` 安装的)
2. **bash 命令数** — 在交互式 bash 里敲过的命令条数
3. **开机总时长** — 所有开机会话累计的时长(含睡眠挂起、含挂机空闲)
4. **剪贴板字数** — 每次复制进剪贴板的文本字符数累计(只记数字,不记内容)

源码:`/home/MyData/rust-project/termfetch`(零第三方依赖,离线可编译)。

## 常用命令

| 命令 | 作用 |
|---|---|
| `termfetch` | 刷新并显示统计汇总 |
| `termfetch install` | 安装:bash 钩子 + systemd 守护 + 初始化数据 + 放置本文档 |
| `termfetch status` | 检查安装状态与数据文件健康情况 |
| `termfetch uninstall` | 移除钩子与 systemd 单元,数据保留 |
| `termfetch uninstall --purge` | 数据、二进制一起删干净,系统恢复原状 |
| `termfetch doc` | 随时打印本文档 |

## 它在你系统里的全部痕迹

| 路径 | 作用 | 谁写它 | 增长速度 |
|---|---|---|---|
| `~/.local/state/termfetch/cmd.count` | 命令计数,1 字节 = 1 条命令 | bash 钩子追加 | 约 1 B/命令 |
| `~/.local/state/termfetch/clipboard.txt` | 剪贴板累计字符数(一行数字) | 守护进程 | 恒定(几十字节) |
| `~/.local/state/termfetch/uptime.txt` | 开机时长账本(一行纯文本) | 守护/主程序 | 恒定 |
| `~/.local/state/termfetch/pkg.txt` | yay 包账本(一行纯文本) | 主程序 | 恒定 |
| `~/.local/state/termfetch/README.md` | 本文档副本 | install | 恒定 |
| `~/.local/state/termfetch/daemon.pid` | 守护进程 PID(防重复启动) | 守护进程 | 恒定 |
| `~/.local/bin/termfetch` | 二进制 | install | — |
| `~/.config/systemd/user/termfetch.service` | systemd 用户单元 | install | — |
| `~/.bashrc` | 追加 4 行钩子(带标记,可自动摘除) | install | — |

所有状态文件都是纯文本,`cat` 就能看懂;写入全部原子化(临时文件 + rename),不会出现半截文件。

## 统计口径

### 1. yay 包(个数 + 体积)

- 数据源:`/var/log/pacman.log` 增量解析(记录上次读到的字节偏移,只看新增)。
- yay 安装 AUR 包时的特征行:`[PACMAN] Running 'pacman -U ... /home/xx/.cache/yay/.../x.pkg.tar.zst'`。
- 个数按事件里 `.pkg.tar.*` 文件的个数计,debug 包也算一次下载。
- 体积 = 解析到事件时该包文件在磁盘上的大小;yay 清了缓存就按 0 计,不追溯。
- 只统计 AUR 包;yay 顺带装的官方仓库依赖不计。
- 卸载包不减数 —— 这是"下载过多少",不是"现在装着多少"。
- pacman.log 轮转(变成 pacman.log.1.gz)后从新文件头继续,轮转缝隙里的事件不计。

### 2. bash 命令数

- 钩子在每次出现提示符(≈每执行一条命令)时向 `cmd.count` 追加 1 字节,统计 = 文件大小。
- 不依赖 `~/.bash_history`,不受 HISTSIZE 截断和 HISTCONTROL 去重影响;不保存命令内容。
- install 前就已开着的旧终端没有钩子,重开终端才开始计数。
- `~/.bashrc` 若是符号链接(dotfiles/stow 管理),install 会跳过钩子并提示,
  需要参考 `termfetch doc` 手动添加;uninstall 同样不会碰它。
- 已知限制:如果你的 PROMPT_COMMAND 用的是数组形式,钩子的字符串赋值会覆盖它(按字符串处理的)。

### 3. 开机总时长

- 守护进程每 10 分钟读一次 `/proc/uptime`(含睡眠挂起时间)和 `/proc/sys/kernel/random/boot_id`,记录该次开机见过的最大 uptime;重启后自动结转进总数。
- 代价:异常断电最多丢最后 10 分钟的时长;两次采样之间"完整经过"的极短会话
  (开机后不到 10 分钟就关机)不会被计入。
- 口径是"开机时长",挂机空闲也算;睡眠(合盖)也计入。

### 4. 剪贴板字数

- `wl-paste --watch` 事件驱动监听(Wayland 协议层,非轮询,空闲 0 CPU),剪贴板每次变化,把新内容的 Unicode 字符数加进总数(中文一个字算一个)。
- **内容本身绝不落盘**,只有数字。守护进程(重)启动时对剪贴板里已有内容的
  那次"初始同步"不计入,只统计启动之后真实的复制。
- 只统计文本;复制图片等非文本跳过;同一内容重复复制会重复计数。
- 需要 Wayland 会话(X11 下第 4 项不工作,其余三项不受影响)。

## 这台电脑的资历(深挖数据)

`termfetch` 汇总下半部分是**从系统深处现读的历史数据**,全部只读、每次运行时
即时计算、不产生任何新状态文件。这些数据本来就在你机器上,只是埋得深不好翻:

| 显示项 | 数据源 | 说明 |
|---|---|---|
| 系统年龄 | `/var/log/pacman.log` 第一行 | 首行就是当年 pacstrap 装系统的那条记录 |
| 包操作(安装/升级/卸载次数) | `/var/log/pacman.log` 全量扫描 | 系统装好至今的累计包操作,约几十毫秒 |
| 开机次数 | `journalctl --list-boots` | 需要 journal 持久化(`/var/log/journal` 存在);最早记录日期就是 journal 覆盖的起点 |
| 登录记录 | `last`(读 `/var/log/wtmp`) | 从装系统那天起的登录/会话史 |
| 磁盘积累 | `df /` | 根文件系统已用/总容量,数据堆积的直观证据 |
| 包缓存 | `/var/cache/pacman/pkg/` | 缓存的包版本个数与总体积(不计 .sig 签名文件;升级史的实物证据) |

注意事项:

- Arch 默认不轮转 pacman.log 和 wtmp,所以这些数字覆盖整台机器的一生;
  若你手动配置过轮转(pacman.log.1.gz 之类),对应数字只覆盖当前文件。
- journal 最早可回溯的日期取决于 `SystemMaxUse` 等清理策略,可能晚于安装日。
- 上表任何一项读不到(权限、不存在)就整行省略,不影响其他项。

## systemd 服务

`~/.config/systemd/user/termfetch.service` 内容(由 install 写入):

```ini
[Unit]
Description=termfetch 守护:剪贴板字数 + 开机时长
After=graphical-session.target

[Service]
ExecStart=%h/.local/bin/termfetch daemon
Restart=on-failure
RestartSec=10

[Install]
WantedBy=default.target
```

常用操作:

```bash
systemctl --user status termfetch      # 看状态
systemctl --user restart termfetch     # 重启守护
journalctl --user -u termfetch -f      # 看守护日志
```

守护进程同时负责剪贴板监听和开机时长采样,是唯一的常驻进程(内存约 3MB,空闲 0 CPU)。守护会自动在 `$XDG_RUNTIME_DIR` 里寻找 wayland socket,重新登录后换了 socket 名也能自愈。

## bash 钩子

install 会在 `~/.bashrc` 末尾追加(`uninstall` 会按标记摘除):

```bash
# >>> termfetch >>> 个人统计钩子(termfetch uninstall 会移除这段)
__termfetch_cmd() { printf x >> "$HOME/.local/state/termfetch/cmd.count" 2>/dev/null; }
PROMPT_COMMAND="__termfetch_cmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
# <<< termfetch <<<
```

## 故障排查

- **剪贴板不涨了**:`systemctl --user restart termfetch`;还不行看 `journalctl --user -u termfetch -n 50`。
- **命令数不动**:确认是新开的终端;`tail -n 5 ~/.bashrc` 看钩子在不在;`termfetch status` 检查。
- **yay 数没变**:yay 安装后跑一次 `termfetch` 才会解析日志(不是实时)。
- **想直接看数据**:`cat ~/.local/state/termfetch/*.txt`,全是纯文本。
- **数据文件被删了**:没关系,下次运行自动重建并从当下重新开始记(历史计数丢失)。

## 从源码构建 / 重装

```bash
cd /home/MyData/rust-project/termfetch
cargo build --release
./target/release/termfetch install
```

无第三方依赖,构建不需要网络。改了代码重新 `cargo build --release` 后,
再跑一次 `termfetch install` 即可:它会原子地刷新 ~/.local/bin 里的二进制
(不影响运行中的守护),并自动重启守护进程加载新版本;install 是幂等的,
已装过的部分只会跳过。重写文件时会保留原文件权限。
