# Aether Terminal 实施方案

创建日期：2026-07-30  
状态：已确认，可进入实施计划  
目标平台：macOS 优先，保留 Linux 和 Windows 移植边界

## 1. 产品定义

Aether 是面向开发者的轻量本地终端。首版提供本地 Shell、标签页、分屏、当前 pane 搜索、工作区恢复，以及支持密钥、SSH Agent、ProxyJump 和断线重连的 SSH 会话。

Aether 不实现远端进程持久化。SSH 断线后重新建立连接并创建新的远端 Shell，不恢复断线前的远端进程。

## 2. 设计目标

1. 使用成熟终端语义实现，降低乱码、VT 行为错误和 TUI 兼容问题。
2. 保持运行时简单，不引入 Electron、浏览器运行时或常驻远端守护程序。
3. 本地 Shell 和 SSH 会话使用同一套 pane、终端模型、输入、渲染与分屏逻辑。
4. 首版在 macOS 可作为日常开发终端使用。
5. 不设置固定内存或吞吐指标，使用同机同负载对比发现回归。
6. 将平台相关代码限制在窗口、渲染、快捷键和打包边界内。

## 3. 非目标

首版不包含以下能力：

- 远端守护程序、远端进程续接或 tmux 替代能力。
- 文件浏览器、富文本 block、AI 面板或插件系统。
- Kitty Graphics、Sixel、iTerm2 inline image 等图片协议。
- 多设备配置同步。
- 内嵌 SSH 协议栈、SFTP 或端口转发管理界面。
- 全局跨 pane 搜索。
- Windows 和 Linux 安装包发布。

## 4. 最终技术选型

### 4.1 Rust 与依赖基线

- Rust edition：2024。
- 最低 Rust 版本：1.85.0。
- `alacritty_terminal`：固定到 Alacritty 提交 `852e971cddfabe222d2d5bcda466e130f53af207` 对应的 crate 源码。
- `winit`：0.30 系列。
- `glutin`：0.32 系列。
- `crossfont`：0.8 系列。
- `serde`、`serde_json`、`toml`：配置与状态序列化。
- `directories`：定位平台标准配置目录。
- `glob`：展开 OpenSSH `Include` 文件名。
- `home = 0.5.11`：约束 Alacritty 的传递依赖，避免 `home 0.5.12` 将 MSRV 提升到 Rust 1.88。
- `polling` 与 `log`：固定提交 event loop 的直接依赖。
- `regex`：将字面搜索文本安全转义为 Alacritty `RegexSearch` 输入。
- `url`：严格解析 OSC 7 `file://` cwd。
- `crossbeam-channel`：核心事件到 UI 的跨线程传递。
- `tempfile`：仅用于持久化和假 SSH 集成测试。
- `thiserror`：结构化错误。
- `tracing` 与 `tracing-subscriber`：本地诊断日志。

依赖在根 `Cargo.toml` 的 `[workspace.dependencies]` 中统一声明并由 `Cargo.lock` 固定。实施时不得同时引入 `portable-pty`、Tokio 或另一套终端解析器。

### 4.2 终端核心

使用 `alacritty_terminal` 提供：

- VT/ANSI 解析器。
- 主屏、备用屏和滚屏 Grid。
- Unicode 宽度、组合字符和颜色状态。
- 选择、鼠标模式、搜索与终端模式。
- Unix PTY 和 Windows ConPTY。
- PTY poll event loop、resize 和子进程退出状态。

首版不重复封装第二套 PTY。由于固定提交的 Alacritty 不上报 OSC 7，Aether 从同一提交最小移植其 PTY event loop，并在原始输出进入 `Term` 前增加只读 OSC 7 观察钩子；PTY、poll、resize、drain 和 VT 解析仍使用 Alacritty 类型与逻辑。若后续必须替换 PTY，只允许修改 `aether-core::terminal`/`terminal_io`，上层 `SessionSpec`、`SessionState` 和 UI 事件协议保持不变。

### 4.3 渲染与输入

首版选择性移植 Alacritty 的 OpenGL renderer、字体缓存和键盘序列构造逻辑，不从零实现 GPU 字形图集，也不依赖 `egui_term`、`iced_term` 或 `dioxus-terminal`。

原因如下：

- 现有 Rust 终端 widget 仍标注 API 或功能不完整。
- 通用 GUI 文本布局不保证终端 cell 的精确定位。
- Alacritty renderer 已覆盖 CJK、宽字符、组合字符、彩色字形、光标和下划线。
- Alacritty 输入逻辑已覆盖 APP_CURSOR、APP_KEYPAD、Kitty keyboard protocol 和 IME commit。

渲染器使用一个窗口级 OpenGL context 和一个共享 glyph cache。每个 pane 通过独立 viewport 与 scissor 区域绘制，不创建独立窗口或 GPU context。

移植代码必须保留 Apache-2.0 许可，并在 `third_party/alacritty/` 保存许可证和来源提交信息。

### 4.4 参考项目的借鉴边界

| 项目 | 可借鉴 | 不采用 |
|---|---|---|
| Alacritty | 固定提交中的 terminal core、PTY event loop、renderer、glyph cache、键盘序列与上游测试 | 窗口、CLI、多窗口和完整配置系统 |
| Wave Terminal | 紧凑工作区、连接入口、明确的断线/重连状态和可操作错误界面 | Electron + React + Go 的多运行时架构、富 block、AI、文件预览、`wsh` 远端守护和“跨应用重启恢复远端进程”语义 |
| Otty | 原生 macOS 的低干扰界面、tab/split 密度、以 terminal 为第一层体验 | 官网未公开可审计源码，因此不复制代码或推断内部实现；agent、文件 pane、图片协议不进入首版 |
| 系统 OpenSSH | `~/.ssh/config`、Agent、Keychain、密钥、ProxyJump 和原生认证提示 | 自行重写 SSH 协议、密钥存储或远端文件系统 |

检索基线为 2026-07-30：Alacritty `https://github.com/alacritty/alacritty/tree/852e971cddfabe222d2d5bcda466e130f53af207`，Wave `https://github.com/wavetermdev/waveterm`，Otty `https://otty.sh/` 与 `https://otty.sh/llms.txt`。

Wave 的连接经验还形成一条状态原则：UI 不得把旧 socket 或旧后台状态显示为“已连接”。Aether 只以当前 OpenSSH 子进程及其 PTY 事件为事实来源；keepalive 令失效连接退出后，必须等待 PTY drain 完成，再创建全新的 OpenSSH 子进程和 TCP 连接。

## 5. 工程结构

项目使用两个 crate：

```text
Cargo.toml
rust-toolchain.toml
crates/
  aether-core/
    Cargo.toml
    src/
      lib.rs
      ids.rs
      event.rs
      terminal.rs
      terminal_io.rs
      osc7.rs
      session.rs
      reconnect.rs
      ssh.rs
      ssh_config.rs
      layout.rs
      workspace.rs
      persistence.rs
      config.rs
      error.rs
  aether-app/
    Cargo.toml
    src/
      main.rs
      app.rs
      event.rs
      geometry.rs
      platform.rs
      persistence_worker.rs
      benchmark.rs
      input/
        mod.rs
        keyboard.rs
        mouse.rs
        shortcuts.rs
      render/
        mod.rs
        viewport.rs
        content.rs
        alacritty/
      ui/
        mod.rs
        tab_bar.rs
        icon_rail.rs
        ssh_drawer.rs
        search_overlay.rs
        status_bar.rs
third_party/
  alacritty/
    LICENSE-APACHE
    SOURCE
packaging/
  macos/
    Info.plist
scripts/
  benchmark-terminal.sh
  package-macos.sh
```

`aether-core` 不依赖 `winit`、`glutin` 或 AppKit。`aether-app` 依赖核心 crate，并负责窗口、GPU、输入事件和视觉布局。

## 6. 核心数据模型

### 6.1 标识符

```rust
pub struct PaneId(pub u64);
pub struct TabId(pub u64);

pub struct IdAllocator {
    next_pane: u64,
    next_tab: u64,
}
```

加载工作区时，allocator 从现有最大 ID 的下一个值继续分配。

### 6.2 会话规格

```rust
pub enum SessionSpec {
    Local(LocalSpec),
    Ssh(SshSpec),
}

pub struct LocalSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
}

pub struct SshSpec {
    pub profile_id: String,
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub jump_host: Option<String>,
    pub identity_file: Option<PathBuf>,
    pub auto_reconnect: bool,
}
```

SSH 密码、私钥内容和 passphrase 不进入这些结构。认证由 OpenSSH、ssh-agent 和系统 Keychain 负责。

### 6.3 会话状态

```rust
pub enum SessionState {
    Dormant,
    Starting,
    Running,
    ReconnectPending {
        attempt: u32,
        retry_at: Instant,
        reason: DisconnectReason,
    },
    Exited {
        code: Option<i32>,
        expected: bool,
    },
    Failed(SessionFailure),
}
```

`Dormant` 用于已恢复但尚未激活的标签页。运行时状态不序列化。

### 6.4 分屏树

```rust
pub enum Axis {
    Horizontal,
    Vertical,
}

pub enum LayoutNode {
    Leaf(PaneId),
    Split {
        axis: Axis,
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}
```

`ratio` 写入前限制在 `0.1..=0.9`。删除 leaf 后自动折叠只剩一个子节点的 split。焦点方向导航使用布局计算后的 pane 矩形，而不是树遍历顺序。

### 6.5 标签页与工作区

```rust
pub struct Tab {
    pub id: TabId,
    pub title_override: Option<String>,
    pub root: LayoutNode,
    pub active_pane: PaneId,
}

pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active_tab: TabId,
    pub panes: HashMap<PaneId, Pane>,
}
```

关闭最后一个 pane 时关闭标签页。关闭最后一个标签页时立即创建一个新的本地 Shell 标签页，应用窗口保持打开。

## 7. 终端运行时

每个活动 pane 拥有一个 `TerminalRuntime`：

```rust
pub struct TerminalRuntime {
    pub term: Arc<FairMutex<Term<TerminalEventProxy>>>,
    pub io: EventLoopSender,
}
```

运行流程：

1. `SessionSpec` 转换为 `tty::Options`。
2. `tty::new` 创建 PTY 和子进程。
3. `AetherEventLoop::new` 保留固定提交的 Alacritty event-loop 逻辑，将 PTY 输出解析到 `Term`。
4. 同一 event loop 将每段原始输出旁路给有界 OSC 7 观察器，观察器只上报本地 pane 的绝对 `file://` cwd，不修改输出字节。
5. `Event::Wakeup` 通过核心事件通道通知 UI 请求 redraw。
6. 输入通过 `Msg::Input` 写入 PTY。
7. pane 像素尺寸转换为行列后通过 `Msg::Resize` 调整 PTY。
8. `Event::ChildExit` 只记录子进程退出码；Alacritty 随后排空 PTY 输出。
9. 排空完成后的 `Event::Exit` 才驱动最终退出或 SSH 重连状态转换。

核心事件先进入 crossbeam channel，再由专用桥接线程转发到 winit `EventLoopProxy`，保证 winit 处于等待状态时 PTY 输出也能立即唤醒 UI。UI 主线程不得直接进行阻塞式 PTY read、process wait 或磁盘网络操作。

## 8. 本地 Shell 行为

macOS 默认读取 `$SHELL`，缺失时使用 `/bin/zsh`，并以 login shell 启动。工作目录按以下顺序确定：

1. 恢复快照中的 cwd。
2. 新分屏继承活动 pane 最近一次 OSC 7 上报的 cwd。
3. 新标签页使用进程当前工作目录。

子进程环境设置：

- `TERM=xterm-256color`。
- `COLORTERM=truecolor`。
- `AETHER_PANE_ID=<pane-id>`。

首版不发布自定义 `aether` terminfo，避免远端缺少 terminfo 时出现兼容问题。

## 9. SSH 实现

### 9.1 命令构造

SSH 通过 `tty::Shell::new("ssh", args)` 启动。参数必须逐项加入 `Vec<String>`，禁止拼接后交给 `/bin/sh -c`。

构造顺序如下：

```text
ssh
  -tt
  -S none
  -o ServerAliveInterval=<配置值>
  -o ServerAliveCountMax=<配置值>
  -o SendEnv=-LC_MESSAGES
  [-J <jump-host>]
  [-p <port>]
  [-i <identity-file>]
  <user@host 或 host>
```

每个 pane 传入 `-S none`，禁止复用用户配置中的 ControlMaster socket，使退出、keepalive 和重连状态与该 pane 的 OpenSSH 子进程一一对应。本地 SSH 进程只增加 `LC_MESSAGES=C`，确保连接错误文本可稳定分类；同时传入 `-o SendEnv=-LC_MESSAGES`，防止该本地分类设置被发送到远端。`LANG`、`LC_CTYPE` 和用户其余 OpenSSH locale 配置不被 Aether 改写。

默认 keepalive 配置为：

- `server_alive_interval_secs = 15`。
- `server_alive_count_max = 3`。

两个值允许在 `config.toml` 修改。

### 9.2 主机发现

`ssh_config.rs` 只扫描 `~/.ssh/config` 和其一层 `Include` 文件中的字面量 `Host` 名称，用于 SSH 抽屉建议列表。包含 `*`、`?` 或 `!` 的 pattern 不展示。

Aether 不自行解释 HostName、ProxyCommand、Match、IdentityAgent 等 OpenSSH 语义。用户选择 alias 后，最终解析仍由系统 `ssh` 完成。

### 9.3 连接抽屉

SSH 抽屉使用已确认的 A1 覆盖式布局：

- 抽屉覆盖 pane 区域，不改变 terminal viewport 和 PTY 行列数。
- 支持搜索最近连接、Aether profile 和扫描出的 SSH alias。
- Enter 在新标签页连接。
- Command+Enter 在活动 pane 右侧创建分屏并连接。
- 选择后抽屉自动关闭。

## 10. 断线重连

### 10.1 判定规则

以下情况不自动重连：

- 用户主动关闭 pane 或点击取消重连。
- SSH 正常退出，exit code 为 0。
- 输出包含 `Permission denied`。
- 输出包含 `Host key verification failed`。
- 输出包含 `REMOTE HOST IDENTIFICATION HAS CHANGED`。
- 输出包含 `Bad configuration option`。
- 输出包含 `Could not resolve hostname`。

SSH exit code 为 255 且未命中永久错误时，进入 `ReconnectPending`。分类必须等到 `Event::Exit`，并从已经完成 drain 的 terminal Grid 中提取最后 16 KiB 文本；不得在较早的 `Event::ChildExit` 上分类。

### 10.2 退避策略

```rust
pub struct ReconnectPolicy {
    pub initial_delay: Duration,
    pub multiplier: u32,
    pub max_delay: Duration,
}
```

默认值为 1 秒、倍数 2、上限 30 秒，不限制总尝试次数。状态栏显示剩余时间、尝试次数，以及“立即重试”和“取消”操作。

### 10.3 重连终端状态

旧 PTY event loop 结束后保留同一个 `Term` 和滚屏。重新连接前向 terminal 注入控制序列，退出 alternate screen、关闭 application cursor/keypad、鼠标报告和 bracketed paste，并输出一条本地重连分隔信息。随后使用同一个 `Term` 创建新的 PTY event loop。

应用重启后的工作区恢复不恢复滚屏；滚屏只在同一次应用运行期间的 SSH 重连中保留。

## 11. UI 规格

首版固定采用紧凑工作区 A 和覆盖式 SSH 抽屉 A1：

- 顶部：标签页和新建标签按钮。
- 左侧：固定宽度图标栏，包含终端、SSH、设置入口；设置入口首版仅打开配置文件所在目录。
- 中央：当前标签页的分屏树。
- 底部：活动 pane 类型、SSH 状态、重连状态、pane 数和 `UTF-8`。
- 浮层：SSH 抽屉和搜索框。

快捷键：

| 动作 | macOS |
|---|---|
| 新建本地标签页 | Command+T |
| 关闭 pane/标签页 | Command+W |
| 左右分屏 | Command+D |
| 上下分屏 | Command+Shift+D |
| 搜索 | Command+F |
| 打开 SSH 抽屉 | Command+Shift+O |
| 下一个标签页 | Command+Shift+] |
| 上一个标签页 | Command+Shift+[ |
| 聚焦相邻 pane | Command+Option+方向键 |
| 调整 pane | Command+Control+方向键 |

Command+C 在存在选择时复制；Control+C 始终发送终端中断字符。Command+V 根据 `BRACKETED_PASTE` 模式决定是否包装粘贴内容。

## 12. 搜索

搜索只作用于活动 pane：

- Command+F 打开覆盖式搜索框。
- 默认执行字面量搜索，对输入使用 regex escape。
- Enter 查找下一个结果。
- Shift+Enter 查找上一个结果。
- Escape 关闭搜索并保留当前滚动位置。
- 搜索结果使用 Alacritty 的 grid search 与高亮逻辑。

首版不提供正则表达式开关。

## 13. 持久化

通过 `directories::ProjectDirs` 获取平台目录，保存：

- `config.toml`：字体、主题、滚屏、keepalive、重连策略。
- `connections.toml`：Aether SSH profiles，不包含秘密信息。
- `workspace.json`：版本化工作区快照。

快照结构包含：

```rust
pub struct WorkspaceSnapshot {
    pub version: u32,
    pub active_tab: TabId,
    pub tabs: Vec<TabSnapshot>,
    pub panes: Vec<PaneSnapshot>,
}
```

当前 schema version 为 1。写入流程为同目录临时文件、`sync_all`，再使用 Unix rename 或 Windows `ReplaceFileW/MoveFileExW` 原子替换。解析失败时保留原文件，使用默认工作区并在 UI 显示错误，不自动覆盖损坏文件。

运行期间的配置、连接和工作区写入统一进入单一后台持久化 worker；UI 线程只发送不可变快照。worker 串行完成原子写入并将结果投递回 winit event loop，退出前排空已入队请求。

恢复规则：

- 立即恢复所有 tab、split、比例、标题和活动 pane。
- 仅启动活动标签页中的 session。
- 其他标签页保持 `Dormant`，首次激活时启动。
- SSH pane 根据 profile 的 `auto_reconnect` 决定是否在激活后自动连接。

## 14. 错误处理与安全

- 缺少 `ssh` 可执行文件：SSH pane 显示可恢复错误，本地 pane 不受影响。
- PTY 创建失败：pane 保留并显示重试按钮。
- renderer/context 丢失：重建 renderer 和 glyph cache，核心 terminal 状态不丢失。
- 配置文件错误：显示路径和解析错误，不退出应用。
- 所有 profile 参数通过 argv 传递，不执行 shell 插值。
- OSC 52 默认只允许复制，不允许读取系统剪贴板。
- URL 打开前只接受明确支持的 scheme。
- 日志不得记录粘贴内容、密码输入、私钥内容或完整环境变量。

## 15. 性能与内存策略

- 事件驱动 redraw，不使用持续 60 FPS 空转。
- 一个窗口共享一个 renderer 和 glyph atlas。
- 非活动标签页不绘制，也不持有 pane 级 GPU framebuffer。
- 终端滚屏由 `scrollback_lines` 配置控制，默认沿用 Alacritty 的 10000 行。
- SSH 抽屉覆盖 terminal，不触发无意义 resize 和远端 SIGWINCH。
- 批量处理 PTY 输出，避免逐字节 UI 消息。
- 性能验收使用 release build 和同机同负载对比，不设置单一绝对门槛。
- benchmark 模式自动创建“一本地 pane”“四本地 pane”“两本地加两 SSH 模拟 pane”三种固定场景，处理同一 VT fixture 后记录首次完整 redraw 耗时与 RSS；SSH 模拟 pane 只复用本地 PTY 数据路径，不发起真实网络连接。

## 16. 跨平台边界

`aether-core` 必须在 macOS、Linux 和 Windows 编译。平台差异集中在：

- 默认 Shell 发现。
- Command 与 Control 快捷键映射。
- 系统字体和窗口装饰。
- OpenSSH 可执行文件探测。
- 应用打包。

Windows 使用 Alacritty ConPTY 实现，并要求系统安装 OpenSSH Client。Linux 使用 Unix PTY 和系统 OpenSSH。

首版 macOS 最低系统版本固定为 13.0。构建和打包使用 `MACOSX_DEPLOYMENT_TARGET=13.0`，`Info.plist` 使用同一 `LSMinimumSystemVersion`。

## 17. 测试策略

### 17.1 单元测试

- 分屏树 split、remove、resize、focus 和序列化。
- SSH argv 构造与参数安全。
- SSH config 字面 Host 扫描。
- disconnect 分类与退避计算。
- workspace schema roundtrip 和损坏文件行为。
- pane viewport、行列换算和最小尺寸。

### 17.2 集成测试

- 启动本地 Shell，验证输出、输入和 exit status。
- 使用临时假 `ssh` 可执行文件模拟成功、认证失败和 exit 255。
- 使用 `stty size` 验证 split resize 最终传入 PTY。
- 验证 SSH 抽屉打开不改变 PTY 行列。
- 验证重连复用 pane 并保留应用运行期间滚屏。

### 17.3 兼容性测试

- Alacritty reference fixtures。
- xterm.js escape sequence fixtures 中许可证允许复用的输入与期望输出。
- UTF-8 被拆分到多个 PTY read chunk。
- 中文、emoji、组合字符、宽字符和彩色字形。
- vim、tmux、top、less、fzf 等交互式程序。

### 17.4 质量门禁

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --workspace --release
```

## 18. 验收标准

实施完成必须满足：

1. macOS 上可启动 login shell，并正确运行常见 TUI。
2. 支持标签页、水平/垂直分屏、焦点切换和尺寸调整。
3. CJK、emoji、组合字符和分块 UTF-8 输出不出现替换字符或错位回归。
4. 支持 OpenSSH alias、密钥、Agent、Keychain 和 `ProxyJump`。
5. 网络断开后进入明确重连状态，可自动重试、立即重试或取消。
6. 远端正常 `exit` 不自动重连。
7. 应用重启恢复工作区布局，不声称恢复旧进程。
8. 打开 A1 SSH 抽屉不触发 PTY resize。
9. 所有质量门禁命令通过。
10. release build 的同机对比结果有记录，发现明显回归时不得发布。
