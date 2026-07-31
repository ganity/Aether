# Aether Terminal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 构建一个 macOS 优先、Rust 实现、支持本地 Shell、标签页、分屏、搜索、工作区恢复，以及 OpenSSH ProxyJump 和断线重连的轻量终端应用。

**Architecture:** 使用两个 crate。`aether-core` 持有终端、会话、SSH、布局和持久化逻辑，不依赖窗口系统；`aether-app` 使用 winit、glutin 和选择性移植的 Alacritty renderer/input 创建单窗口多 pane UI。SSH 通过系统 OpenSSH 子进程运行，不实现内嵌 SSH 协议或远端守护程序。

**Tech Stack:** Rust 2024、`alacritty_terminal`、winit 0.30、glutin 0.32、crossfont 0.8、serde、TOML/JSON、crossbeam-channel、copypasta、glob、regex、url、thiserror、tracing。

## Global Constraints

- macOS 是首个发布平台，但 `aether-core` 必须保持 macOS、Linux、Windows 可编译。
- 首版 macOS 最低系统版本固定为 13.0，构建和打包均使用 `MACOSX_DEPLOYMENT_TARGET=13.0`。
- Rust 最低版本为 1.85.0。
- `home` 必须精确固定为 0.5.11；0.5.12 的 MSRV 是 Rust 1.88，与项目基线不兼容。
- Alacritty 来源固定为提交 `852e971cddfabe222d2d5bcda466e130f53af207`。
- 不引入 Electron、WebView、Tokio、`portable-pty` 或第二套终端解析器。
- 本地 Shell 与 SSH 必须走相同的 `TerminalRuntime`、pane 和 renderer 路径。
- SSH 参数必须以 argv 形式传递，禁止使用 `/bin/sh -c`。
- 不保存密码、passphrase 或私钥内容。
- 默认 `TERM=xterm-256color`，不在首版发布自定义 terminfo。
- SSH 重连创建新远端 Shell，不恢复远端进程。
- A1 SSH 抽屉是覆盖层，打开和关闭不得改变 PTY 行列数。
- 性能使用同机同负载对比，不设置固定绝对阈值。
- 手工移植的 Alacritty 代码必须保留 Apache-2.0 许可证与来源提交。

**Reference Spec:** `docs/superpowers/specs/2026-07-30-aether-terminal-design.md`

---

## File Map

| Path | Responsibility |
|---|---|
| `Cargo.toml` | workspace、统一依赖和 release profile |
| `rust-toolchain.toml` | 固定 Rust channel 与组件 |
| `crates/aether-core/src/ids.rs` | `PaneId`、`TabId` 和 ID 分配 |
| `crates/aether-core/src/config.rs` | 应用配置、默认值和平台目录 |
| `crates/aether-core/src/session.rs` | `SessionSpec`、`SessionState` 和 pane session 生命周期 |
| `crates/aether-core/src/terminal.rs` | Alacritty PTY/Term 组装、runtime registry、input 和 resize |
| `crates/aether-core/src/terminal_io.rs` | 固定提交 event loop 的最小适配与原始输出观察钩子 |
| `crates/aether-core/src/osc7.rs` | 有界、增量式 OSC 7 cwd 观察器 |
| `crates/aether-core/src/event.rs` | core 到 app 的事件协议 |
| `crates/aether-core/src/layout.rs` | 二叉分屏树与几何计算 |
| `crates/aether-core/src/workspace.rs` | 标签页、pane、焦点和动作 |
| `crates/aether-core/src/persistence.rs` | 配置和 workspace 原子读写 |
| `crates/aether-core/src/ssh.rs` | OpenSSH argv、profile 和错误分类 |
| `crates/aether-core/src/ssh_config.rs` | OpenSSH `Host` alias 扫描 |
| `crates/aether-core/src/reconnect.rs` | 重连策略和状态转换 |
| `crates/aether-app/build.rs` | OpenGL bindings 生成 |
| `crates/aether-app/src/app.rs` | winit 生命周期、event dispatch、redraw |
| `crates/aether-app/src/platform.rs` | 打开目录和平台命令边界 |
| `crates/aether-app/src/persistence_worker.rs` | 后台原子保存配置、连接与工作区 |
| `crates/aether-app/src/benchmark.rs` | 自动化性能场景与 readiness 协议 |
| `crates/aether-app/src/geometry.rs` | tab、rail、status、drawer 和 pane rect |
| `crates/aether-app/src/render/` | 共享 renderer、pane viewport、UI primitives |
| `crates/aether-app/src/input/` | IME、键盘、鼠标和快捷键 |
| `crates/aether-app/src/ui/` | A/A1 工作区组件和 hit testing |
| `third_party/alacritty/` | Apache-2.0 文本和来源记录 |
| `packaging/macos/Info.plist` | macOS 13.0 应用 bundle 元数据 |
| `scripts/benchmark-terminal.sh` | 同机同负载基线采集 |
| `scripts/package-macos.sh` | `.app` bundle 组装与 ad-hoc 签名 |
| `.github/workflows/ci.yml` | macOS 全量门禁和跨平台 core 门禁 |

---

### Task 1: Bootstrap the Rust Workspace and Identifier Types

**Files:**
- Create: `.gitignore`
- Create: `LICENSE`
- Create: `Cargo.toml`
- Create: `rust-toolchain.toml`
- Create: `crates/aether-core/Cargo.toml`
- Create: `crates/aether-core/src/lib.rs`
- Create: `crates/aether-core/src/ids.rs`
- Create: `crates/aether-core/src/error.rs`
- Create: `crates/aether-app/Cargo.toml`
- Create: `crates/aether-app/src/main.rs`

**Interfaces:**
- Produces: `PaneId`, `TabId`, `IdAllocator`, `AetherError`, two compiling crates.

- [ ] **Step 1: Initialize version control and create the workspace manifest**

Run:

```bash
git init
```

Create `Cargo.toml` with:

```toml
[workspace]
members = ["crates/aether-core", "crates/aether-app"]
resolver = "2"

[workspace.package]
edition = "2024"
rust-version = "1.85.0"
license = "Apache-2.0"

[workspace.dependencies]
alacritty_terminal = { git = "https://github.com/alacritty/alacritty", rev = "852e971cddfabe222d2d5bcda466e130f53af207" }
crossbeam-channel = "0.5.16"
directories = "6.0.0"
glob = "0.3.4"
home = "=0.5.11"
log = "0.4"
polling = "3.11"
regex = "1"
serde = { version = "1.0.229", features = ["derive"] }
serde_json = "1"
tempfile = "3.12"
thiserror = "2.0.19"
toml = "0.9"
tracing = "0.1.44"
tracing-subscriber = { version = "0.3", features = ["env-filter", "fmt"] }
url = "2"

[profile.release]
lto = "thin"
debug = 1
incremental = false
```

Create `rust-toolchain.toml` with:

```toml
[toolchain]
channel = "1.85.0"
components = ["clippy", "rustfmt"]
profile = "minimal"
```

Create `crates/aether-core/Cargo.toml` with:

```toml
[package]
name = "aether-core"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[dependencies]
alacritty_terminal.workspace = true
crossbeam-channel.workspace = true
directories.workspace = true
glob.workspace = true
home.workspace = true
log.workspace = true
polling.workspace = true
serde.workspace = true
serde_json.workspace = true
thiserror.workspace = true
toml.workspace = true
tracing.workspace = true
url.workspace = true

[dev-dependencies]
tempfile.workspace = true

[target.'cfg(windows)'.dependencies]
windows-sys = { version = "0.59", features = ["Win32_Foundation", "Win32_Storage_FileSystem"] }
```

Create `crates/aether-app/Cargo.toml` with:

```toml
[package]
name = "aether-app"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[dependencies]
aether-core = { path = "../aether-core" }
```

Create `.gitignore` with `/target/`, `.DS_Store`, and generated benchmark output covered by `/target/`.
Create the root `LICENSE` with the unmodified Apache License 2.0 text matching `workspace.package.license`.

- [ ] **Step 2: Write identifier tests before implementation**

Add to `crates/aether-core/src/ids.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocator_continues_after_restored_ids() {
        let mut ids = IdAllocator::from_existing(
            [PaneId(2), PaneId(9)],
            [TabId(3), TabId(7)],
        );

        assert_eq!(ids.next_pane(), PaneId(10));
        assert_eq!(ids.next_tab(), TabId(8));
    }
}
```

- [ ] **Step 3: Run the test and verify the missing types fail compilation**

Run:

```bash
cargo test -p aether-core ids::tests::allocator_continues_after_restored_ids
```

Expected: compilation fails because `IdAllocator`, `PaneId`, and `TabId` are not defined.

- [ ] **Step 4: Implement identifiers and the root error type**

Implement in `crates/aether-core/src/ids.rs`:

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PaneId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

#[derive(Debug, Clone)]
pub struct IdAllocator {
    next_pane: u64,
    next_tab: u64,
}

impl IdAllocator {
    pub fn new() -> Self {
        Self { next_pane: 1, next_tab: 1 }
    }

    pub fn from_existing(
        panes: impl IntoIterator<Item = PaneId>,
        tabs: impl IntoIterator<Item = TabId>,
    ) -> Self {
        let next_pane = panes.into_iter().map(|id| id.0).max().unwrap_or(0) + 1;
        let next_tab = tabs.into_iter().map(|id| id.0).max().unwrap_or(0) + 1;
        Self { next_pane, next_tab }
    }

    pub fn next_pane(&mut self) -> PaneId {
        let id = PaneId(self.next_pane);
        self.next_pane += 1;
        id
    }

    pub fn next_tab(&mut self) -> TabId {
        let id = TabId(self.next_tab);
        self.next_tab += 1;
        id
    }
}

impl Default for IdAllocator {
    fn default() -> Self {
        Self::new()
    }
}
```

Implement in `crates/aether-core/src/error.rs`:

```rust
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AetherError {
    #[error("配置错误：{0}")]
    Config(String),
    #[error("布局错误：{0}")]
    Layout(String),
    #[error("终端错误：{0}")]
    Terminal(String),
    #[error("渲染错误：{0}")]
    Renderer(String),
    #[error("SSH 错误：{0}")]
    Ssh(String),
    #[error("持久化错误：{0}")]
    Persistence(String),
    #[error("平台错误：{0}")]
    Platform(String),
}
```

Create `crates/aether-core/src/lib.rs` with:

```rust
pub mod error;
pub mod ids;

pub use error::AetherError;
pub use ids::{IdAllocator, PaneId, TabId};
```

Create `crates/aether-app/src/main.rs` with:

```rust
fn main() {}
```

- [ ] **Step 5: Verify the workspace**

Run:

```bash
cargo test --workspace
cargo fmt --check
```

Expected: all tests pass and formatting is clean.

- [ ] **Step 6: Commit**

```bash
git add .gitignore LICENSE Cargo.toml rust-toolchain.toml crates
git commit -m "chore: bootstrap aether workspace"
```

---

### Task 2: Define Configuration and Session Specifications

**Files:**
- Create: `crates/aether-core/src/config.rs`
- Create: `crates/aether-core/src/session.rs`
- Modify: `crates/aether-core/src/lib.rs`
- Test: `crates/aether-core/src/config.rs`
- Test: `crates/aether-core/src/session.rs`

**Interfaces:**
- Consumes: `PaneId`.
- Produces: `AppConfig`, `TerminalConfig`, `ThemeConfig`, `SshRuntimeConfig`, `ReconnectConfig`, `LocalSpec`, `SshSpec`, `SessionSpec`, `SessionState`, `SessionFailure`, `Pane`.

- [ ] **Step 1: Write failing default and serialization tests**

Add tests:

```rust
#[test]
fn default_config_matches_product_policy() {
    let config = AppConfig::default();
    assert_eq!(config.terminal.scrollback_lines, 10_000);
    assert_eq!(config.theme.opacity_percent, 100);
    assert_eq!(config.ssh.server_alive_interval_secs, 15);
    assert_eq!(config.ssh.server_alive_count_max, 3);
    assert_eq!(config.reconnect.initial_delay_ms, 1_000);
    assert_eq!(config.reconnect.max_delay_ms, 30_000);
}

#[test]
fn ssh_spec_roundtrips_without_secret_fields() {
    let spec = SessionSpec::Ssh(SshSpec {
        profile_id: "prod".into(),
        host: "api-prod".into(),
        user: Some("deploy".into()),
        port: Some(22),
        jump_host: Some("jump-01".into()),
        identity_file: None,
        auto_reconnect: true,
    });

    let json = serde_json::to_string(&spec).unwrap();
    assert!(!json.contains("password"));
    assert_eq!(serde_json::from_str::<SessionSpec>(&json).unwrap(), spec);
}
```

- [ ] **Step 2: Run tests and verify missing types fail compilation**

Run:

```bash
cargo test -p aether-core default_config_matches_product_policy
cargo test -p aether-core ssh_spec_roundtrips_without_secret_fields
```

Expected: compilation fails because configuration and session types do not exist.

- [ ] **Step 3: Implement configuration structures**

Implement these public structures in `config.rs`:

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub terminal: TerminalConfig,
    pub theme: ThemeConfig,
    pub ssh: SshRuntimeConfig,
    pub reconnect: ReconnectConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub scrollback_lines: usize,
    pub font_family: String,
    pub font_size: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    pub ansi: [String; 16],
    pub opacity_percent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SshRuntimeConfig {
    pub server_alive_interval_secs: u64,
    pub server_alive_count_max: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReconnectConfig {
    pub initial_delay_ms: u64,
    pub multiplier: u32,
    pub max_delay_ms: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            terminal: TerminalConfig::default(),
            theme: ThemeConfig::default(),
            ssh: SshRuntimeConfig::default(),
            reconnect: ReconnectConfig::default(),
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            foreground: "#d8dee9".into(),
            background: "#1e1e1e".into(),
            cursor: "#ffffff".into(),
            ansi: [
                "#000000".into(), "#cd3131".into(), "#0dbc79".into(), "#e5e510".into(),
                "#2472c8".into(), "#bc3fbc".into(), "#11a8cd".into(), "#e5e5e5".into(),
                "#666666".into(), "#f14c4c".into(), "#23d18b".into(), "#f5f543".into(),
                "#3b8eea".into(), "#d670d6".into(), "#29b8db".into(), "#ffffff".into(),
            ],
            opacity_percent: 100,
        }
    }
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            scrollback_lines: 10_000,
            font_family: "Menlo".into(),
            font_size: 13,
        }
    }
}

impl Default for SshRuntimeConfig {
    fn default() -> Self {
        Self {
            server_alive_interval_secs: 15,
            server_alive_count_max: 3,
        }
    }
}

impl Default for ReconnectConfig {
    fn default() -> Self {
        Self {
            initial_delay_ms: 1_000,
            multiplier: 2,
            max_delay_ms: 30_000,
        }
    }
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), AetherError>;
}
```

On load, validate that every theme color is exactly `#RRGGBB`, `font_family` is nonempty, `font_size`, both SSH keepalive values, and reconnect delays are nonzero, `opacity_percent` is in `20..=100`, `initial_delay_ms <= max_delay_ms`, and `multiplier >= 1`. Return `AetherError::Config` with the field name on violation; do not silently clamp persisted configuration.

- [ ] **Step 4: Implement session specifications and runtime-free pane state**

Add to `session.rs`:

```rust
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::ids::PaneId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionSpec {
    Local(LocalSpec),
    Ssh(SshSpec),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshSpec {
    pub profile_id: String,
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub jump_host: Option<String>,
    pub identity_file: Option<PathBuf>,
    pub auto_reconnect: bool,
    pub last_used_unix_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectReason {
    Network,
    Authentication,
    HostKey,
    Configuration,
    NameResolution,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionFailure {
    PtyCreation(String),
    SshExecutableMissing,
    SshPermanent {
        reason: DisconnectReason,
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone)]
pub struct Pane {
    pub id: PaneId,
    pub spec: SessionSpec,
    pub state: SessionState,
    pub title: String,
    pub cwd: Option<PathBuf>,
}
```

- [ ] **Step 5: Run tests and quality checks**

```bash
cargo test -p aether-core
cargo clippy -p aether-core --all-targets -- -D warnings
```

Expected: tests and clippy pass.

- [ ] **Step 6: Commit**

```bash
git add crates/aether-core
git commit -m "feat: define aether configuration and sessions"
```

---

### Task 3: Implement the Binary Split Tree and Pane Geometry

**Files:**
- Create: `crates/aether-core/src/layout.rs`
- Modify: `crates/aether-core/src/lib.rs`
- Test: `crates/aether-core/src/layout.rs`

**Interfaces:**
- Consumes: `PaneId`.
- Produces: `Axis`, `Direction`, `Rect`, `LayoutNode::split`, `LayoutNode::remove`, `LayoutNode::set_ratio`, `LayoutNode::pane_rects`, `LayoutNode::neighbor`, `LayoutNode::expand_toward`.

- [ ] **Step 1: Write failing split, collapse, ratio and neighbor tests**

```rust
#[test]
fn split_and_remove_collapses_parent() {
    let mut root = LayoutNode::Leaf(PaneId(1));
    root.split(PaneId(1), PaneId(2), Axis::Horizontal, InsertSide::After).unwrap();
    assert_eq!(root.leaves(), vec![PaneId(1), PaneId(2)]);

    root.remove(PaneId(2)).unwrap();
    assert_eq!(root, LayoutNode::Leaf(PaneId(1)));
}

#[test]
fn ratio_is_clamped() {
    let mut root = LayoutNode::split_pair(PaneId(1), PaneId(2), Axis::Vertical);
    root.set_ratio(&[], 0.99).unwrap();
    assert_eq!(root.ratio(), Some(0.9));
}

#[test]
fn neighbor_uses_computed_rectangles() {
    let root = LayoutNode::split_pair(PaneId(1), PaneId(2), Axis::Horizontal);
    assert_eq!(
        root.neighbor(PaneId(1), Direction::Right, Rect::new(0.0, 0.0, 1000.0, 600.0)),
        Some(PaneId(2)),
    );
}

#[test]
fn active_pane_expands_toward_adjacent_divider() {
    let mut root = LayoutNode::split_pair(PaneId(1), PaneId(2), Axis::Horizontal);
    assert!(root.expand_toward(PaneId(2), Direction::Left, 0.05).unwrap());
    assert_eq!(root.ratio(), Some(0.45));
}
```

- [ ] **Step 2: Run tests and verify failure**

```bash
cargo test -p aether-core layout::tests
```

Expected: compilation fails because layout types and operations are missing.

- [ ] **Step 3: Implement the public layout model**

Use these exact public declarations:

```rust
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::ids::PaneId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis { Horizontal, Vertical }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction { Left, Right, Up, Down }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertSide { Before, After }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

Implement recursive operations with these signatures:

```rust
impl LayoutNode {
    pub fn split_pair(first: PaneId, second: PaneId, axis: Axis) -> Self;
    pub fn split(
        &mut self,
        target: PaneId,
        new_pane: PaneId,
        axis: Axis,
        side: InsertSide,
    ) -> Result<(), AetherError>;
    pub fn remove(&mut self, pane: PaneId) -> Result<(), AetherError>;
    pub fn set_ratio(&mut self, path: &[usize], ratio: f32) -> Result<(), AetherError>;
    pub fn ratio(&self) -> Option<f32>;
    pub fn leaves(&self) -> Vec<PaneId>;
    pub fn pane_rects(&self, bounds: Rect) -> HashMap<PaneId, Rect>;
    pub fn neighbor(&self, pane: PaneId, direction: Direction, bounds: Rect) -> Option<PaneId>;
    pub fn expand_toward(
        &mut self,
        pane: PaneId,
        direction: Direction,
        delta: f32,
    ) -> Result<bool, AetherError>;
    pub fn validate_ratios(&self) -> bool;
}
```

The `neighbor` implementation filters candidates whose center lies in the requested direction, then minimizes primary-axis distance followed by secondary-axis distance.
`expand_toward` walks from the leaf toward the root and adjusts the nearest divider located in the requested direction: a pane in the second horizontal/vertical subtree can expand left/up by decreasing the first-child ratio, while a pane in the first subtree can expand right/down by increasing it. Clamp the result to `0.1..=0.9`; return `Ok(false)` when no adjacent divider exists.
`validate_ratios` recursively returns `false` if any split ratio is non-finite or outside `0.1..=0.9`.

- [ ] **Step 4: Add property-style invariants without a new dependency**

Add a test that performs a fixed sequence of splits and removals, then asserts:

```rust
assert!(root.leaves().iter().all(|id| unique.insert(*id)));
assert!(root.validate_ratios());
assert_eq!(root.pane_rects(bounds).len(), root.leaves().len());
```

- [ ] **Step 5: Run tests**

```bash
cargo test -p aether-core layout::tests
```

Expected: all layout tests pass.

- [ ] **Step 6: Commit**

```bash
git add crates/aether-core/src/layout.rs crates/aether-core/src/lib.rs
git commit -m "feat: add split tree layout model"
```

---

### Task 4: Implement Workspace, Tabs, Actions, and Atomic Persistence

**Files:**
- Create: `crates/aether-core/src/workspace.rs`
- Create: `crates/aether-core/src/persistence.rs`
- Modify: `crates/aether-core/src/lib.rs`
- Test: `crates/aether-core/src/workspace.rs`
- Test: `crates/aether-core/src/persistence.rs`

**Interfaces:**
- Consumes: IDs, `Pane`, `SessionSpec`, `LayoutNode`.
- Produces: `Workspace`, `Tab`, `WorkspaceAction`, `WorkspaceEffect`, `WorkspaceSnapshot`, `TabSnapshot`, `PaneSnapshot`, `WorkspaceStore`.

- [ ] **Step 1: Write failing workspace action tests**

```rust
#[test]
fn closing_last_tab_creates_local_replacement() {
    let mut workspace = Workspace::with_local_shell(local_spec("/bin/zsh"));
    let active = workspace.active_pane().unwrap().id;
    workspace.apply(WorkspaceAction::ClosePane(active)).unwrap();

    assert_eq!(workspace.tabs.len(), 1);
    assert!(matches!(&workspace.active_pane().unwrap().spec, SessionSpec::Local(_)));
}

#[test]
fn split_inherits_active_pane_cwd() {
    let mut workspace = Workspace::with_local_shell(local_spec("/bin/zsh"));
    workspace.active_pane_mut().unwrap().cwd = Some("/tmp/project".into());
    workspace.apply(WorkspaceAction::SplitActive(Axis::Horizontal)).unwrap();

    assert_eq!(workspace.active_pane().unwrap().cwd.as_deref(), Some(Path::new("/tmp/project")));
}
```

- [ ] **Step 2: Write failing persistence tests**

```rust
#[test]
fn snapshot_roundtrips() {
    let workspace = Workspace::with_local_shell(local_spec("/bin/zsh"));
    let snapshot = WorkspaceSnapshot::from_workspace(&workspace);
    let json = serde_json::to_vec_pretty(&snapshot).unwrap();
    let decoded: WorkspaceSnapshot = serde_json::from_slice(&json).unwrap();
    assert_eq!(decoded, snapshot);
}

#[test]
fn corrupt_snapshot_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    std::fs::write(&path, b"{not-json").unwrap();

    let error = WorkspaceStore::new(path.clone()).load().unwrap_err();
    assert!(path.exists());
    assert!(error.to_string().contains("workspace.json"));
}

#[test]
fn atomic_save_replaces_an_existing_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = WorkspaceStore::new(path.clone());
    let first = WorkspaceSnapshot::from_workspace(&Workspace::with_local_shell(local_spec("/bin/sh")));
    let mut second = first.clone();
    second.tabs[0].title_override = Some("second".into());

    store.save(&first).unwrap();
    store.save(&second).unwrap();
    assert_eq!(store.load().unwrap().unwrap(), second);
    assert!(!dir.path().join("workspace.json.tmp").exists());
}
```

- [ ] **Step 3: Implement workspace actions**

Use these public interfaces:

```rust
#[derive(Debug, Clone)]
pub struct Tab {
    pub id: TabId,
    pub title_override: Option<String>,
    pub root: LayoutNode,
    pub active_pane: PaneId,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceEffect {
    pub sessions_to_start: Vec<PaneId>,
    pub sessions_to_stop: Vec<PaneId>,
    pub panes_to_resize: Vec<PaneId>,
    pub save_snapshot: bool,
}

pub enum WorkspaceAction {
    NewLocalTab,
    NewSshTab(SshSpec),
    ActivateTab(TabId),
    ActivatePane(PaneId),
    SplitActive(Axis),
    SplitActiveWith(SessionSpec, Axis),
    ClosePane(PaneId),
    ResizeSplit { path: Vec<usize>, ratio: f32 },
    ResizeActive(Direction),
    Focus(Direction),
}

pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active_tab: TabId,
    pub panes: HashMap<PaneId, Pane>,
    ids: IdAllocator,
    default_local_spec: LocalSpec,
}

impl Workspace {
    pub fn with_local_shell(spec: LocalSpec) -> Self;
    pub fn apply(&mut self, action: WorkspaceAction) -> Result<WorkspaceEffect, AetherError>;
    pub fn active_pane(&self) -> Option<&Pane>;
    pub fn active_pane_mut(&mut self) -> Option<&mut Pane>;
    pub fn active_tab(&self) -> Option<&Tab>;
    pub fn activate_dormant_tab(
        &mut self,
        tab: TabId,
    ) -> Result<WorkspaceEffect, AetherError>;
    pub fn restore(
        snapshot: WorkspaceSnapshot,
        default_local_spec: LocalSpec,
    ) -> Result<(Self, WorkspaceEffect), AetherError>;
}
```

`WorkspaceEffect` is the only process/disk side-effect contract. `apply` deduplicates all pane ID lists; structural actions set `save_snapshot = true`, while focus-only actions do not. `restore` rejects duplicate tab/pane IDs, an empty tab list, a missing active tab, duplicate leaves, unknown/unreferenced pane IDs, an active pane that is not a leaf of its tab, and any invalid ratio. It initializes panes in inactive tabs as `Dormant`, initializes panes in the active tab as `Starting`, and returns those active pane IDs in `sessions_to_start`.

When closing the active pane, choose the next leaf from the pre-removal leaf order, falling back to the previous leaf. When closing the active tab, choose the next tab in pre-removal order, falling back to the previous tab. Closing the final tab creates one pane from `default_local_spec` and marks it for start.
`SplitActive` inserts after the current leaf, copies the current local pane's latest cwd into the new `LocalSpec` (or uses `default_local_spec.cwd` when the source pane is SSH), makes the new pane active, and returns it in `sessions_to_start`; both old and new panes are returned in `panes_to_resize`. `SplitActiveWith` uses the supplied spec and the same focus/effect rules.

- [ ] **Step 4: Implement versioned snapshots and atomic writes**

Implement:

```rust
pub const WORKSPACE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub version: u32,
    pub active_tab: TabId,
    pub tabs: Vec<TabSnapshot>,
    pub panes: Vec<PaneSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabSnapshot {
    pub id: TabId,
    pub title_override: Option<String>,
    pub root: LayoutNode,
    pub active_pane: PaneId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneSnapshot {
    pub id: PaneId,
    pub spec: SessionSpec,
    pub title: String,
    pub cwd: Option<PathBuf>,
}

impl WorkspaceSnapshot {
    pub fn from_workspace(workspace: &Workspace) -> Self;
}

pub struct WorkspaceStore {
    path: PathBuf,
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), AetherError>;

impl WorkspaceStore {
    pub fn new(path: PathBuf) -> Self;
    pub fn load(&self) -> Result<Option<WorkspaceSnapshot>, AetherError>;
    pub fn save(&self, snapshot: &WorkspaceSnapshot) -> Result<(), AetherError>;
}
```

`load` returns `Ok(None)` when the file does not exist and rejects any present `version` other than `WORKSPACE_SCHEMA_VERSION` without changing the file. `atomic_write` creates `<filename>.tmp` in the same directory, writes all bytes, and calls `File::sync_all`. On Unix, rename it over the destination and sync the parent directory. On Windows, use `ReplaceFileW(..., REPLACEFILE_WRITE_THROUGH, ...)` when the destination exists and `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` otherwise. Never delete the old destination first; remove only a leftover temp file after an error. `WorkspaceStore::save` serializes JSON and calls this helper; config, connections and benchmark readiness reuse the same helper.

- [ ] **Step 5: Run tests**

```bash
cargo test -p aether-core workspace::tests
cargo test -p aether-core persistence::tests
```

Expected: workspace and persistence tests pass.

- [ ] **Step 6: Commit**

```bash
git add crates/aether-core
git commit -m "feat: add workspace model and persistence"
```

---

### Task 5: Implement the Alacritty Terminal Runtime and Local Shell

**Files:**
- Create: `crates/aether-core/src/event.rs`
- Create: `crates/aether-core/src/terminal.rs`
- Create: `crates/aether-core/src/terminal_io.rs`
- Create: `crates/aether-core/src/osc7.rs`
- Create: `third_party/alacritty/LICENSE-APACHE`
- Create: `third_party/alacritty/SOURCE`
- Modify: `crates/aether-core/src/session.rs`
- Modify: `crates/aether-core/src/lib.rs`
- Test: `crates/aether-core/tests/local_terminal.rs`
- Test: `crates/aether-core/src/osc7.rs`

**Interfaces:**
- Consumes: `PaneId`, `SessionSpec`, `TerminalConfig`.
- Produces: `CoreEvent`, `TerminalEventProxy`, `Osc7Tracker`, `AetherEventLoop`, `TerminalRuntime`, `TerminalRegistry`.

- [ ] **Step 1: Write a failing local PTY integration test**

Create `crates/aether-core/tests/local_terminal.rs`:

```rust
#[cfg(unix)]
#[test]
fn local_terminal_reports_output_and_exit() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let spec = LocalSpec {
        program: "/bin/sh".into(),
        args: vec!["-lc".into(), "printf 'aether-ready'; exit 7".into()],
        cwd: None,
        env: Default::default(),
    };

    let runtime = TerminalRuntime::spawn(
        PaneId(1),
        SessionSpec::Local(spec),
        test_window_size(80, 24),
        TerminalConfig::default(),
        SshRuntimeConfig::default(),
        tx,
        None,
    ).unwrap();

    let events = collect_until_terminal_exit(&rx, Duration::from_secs(5));
    assert!(events.iter().any(|event| matches!(event, CoreEvent::Wakeup(PaneId(1)))));
    assert!(events.iter().any(|event| matches!(event, CoreEvent::ChildExit { pane: PaneId(1), code: Some(7) })));
    let child_exit = events.iter().position(|event| matches!(event, CoreEvent::ChildExit { .. })).unwrap();
    let drained_exit = events.iter().position(|event| matches!(event, CoreEvent::Exit(PaneId(1)))).unwrap();
    assert!(child_exit < drained_exit);
    assert!(terminal_text(&runtime.term).contains("aether-ready"));
}

#[test]
fn osc7_survives_every_chunk_split() {
    let sequence = b"\x1b]7;file://localhost/tmp/aether%20project\x07";

    for split in 0..=sequence.len() {
        let mut tracker = Osc7Tracker::default();
        let mut paths = tracker.advance(&sequence[..split]);
        paths.extend(tracker.advance(&sequence[split..]));
        assert_eq!(paths, vec![PathBuf::from("/tmp/aether project")]);
    }
}

#[test]
fn osc7_rejects_non_file_and_oversized_payloads() {
    let mut tracker = Osc7Tracker::default();
    assert!(tracker.advance(b"\x1b]7;https://example.com/tmp\x07").is_empty());

    let oversized = format!("\x1b]7;file:///{}\x07", "a".repeat(OSC7_PAYLOAD_LIMIT + 1));
    assert!(tracker.advance(oversized.as_bytes()).is_empty());
}
```

The integration-test module defines these helpers locally: `test_window_size(columns, lines)` returns an Alacritty `WindowSize` with fixed 9x18 cell dimensions; `collect_until_terminal_exit` receives with a single absolute deadline and stops only on `CoreEvent::Exit`; `terminal_text` locks the `SharedTerm` and converts the range from `Dimensions::topmost_line()` through `Dimensions::bottommost_line()` with `Term::bounds_to_string`.

- [ ] **Step 2: Run the test and verify missing runtime failure**

```bash
cargo test -p aether-core --test local_terminal -- --nocapture
cargo test -p aether-core osc7::tests
```

Expected: compilation fails because terminal runtime and OSC 7 interfaces are absent.

- [ ] **Step 3: Implement the event proxy**

Before copying any upstream source, copy the pinned repository's Apache-2.0 text verbatim to `third_party/alacritty/LICENSE-APACHE` and create `third_party/alacritty/SOURCE` with the repository, pinned commit, original `alacritty_terminal/src/event_loop.rs` path, and a note that the only Task 5 changes are naming plus an output-observer hook.

Use this event protocol:

```rust
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::term::ClipboardType;
use alacritty_terminal::vte::ansi::Rgb;

pub type ClipboardFormatter = Arc<dyn Fn(&str) -> String + Send + Sync + 'static>;
pub type ColorFormatter = Arc<dyn Fn(Rgb) -> String + Send + Sync + 'static>;
pub type SizeFormatter = Arc<dyn Fn(WindowSize) -> String + Send + Sync + 'static>;

#[derive(Clone)]
pub enum CoreEvent {
    Wakeup(PaneId),
    Title { pane: PaneId, title: String },
    ResetTitle(PaneId),
    Bell(PaneId),
    ClipboardStore {
        pane: PaneId,
        clipboard: ClipboardType,
        text: String,
    },
    ClipboardLoad {
        pane: PaneId,
        clipboard: ClipboardType,
        formatter: ClipboardFormatter,
    },
    ColorRequest {
        pane: PaneId,
        index: usize,
        formatter: ColorFormatter,
    },
    PtyWrite { pane: PaneId, text: String },
    TextAreaSizeRequest { pane: PaneId, formatter: SizeFormatter },
    CurrentDirectory { pane: PaneId, cwd: PathBuf },
    CursorBlinkingChanged(PaneId),
    MouseCursorDirty(PaneId),
    ChildExit { pane: PaneId, code: Option<i32> },
    Exit(PaneId),
}

impl fmt::Debug for CoreEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wakeup(pane) => f.debug_tuple("Wakeup").field(pane).finish(),
            Self::Title { pane, title } => f
                .debug_struct("Title").field("pane", pane).field("title", title).finish(),
            Self::ResetTitle(pane) => f.debug_tuple("ResetTitle").field(pane).finish(),
            Self::Bell(pane) => f.debug_tuple("Bell").field(pane).finish(),
            Self::ClipboardStore { pane, clipboard, .. } => f
                .debug_struct("ClipboardStore")
                .field("pane", pane).field("clipboard", clipboard).finish_non_exhaustive(),
            Self::ClipboardLoad { pane, clipboard, .. } => f
                .debug_struct("ClipboardLoad")
                .field("pane", pane).field("clipboard", clipboard).finish_non_exhaustive(),
            Self::ColorRequest { pane, index, .. } => f
                .debug_struct("ColorRequest")
                .field("pane", pane).field("index", index).finish_non_exhaustive(),
            Self::PtyWrite { pane, .. } => f
                .debug_struct("PtyWrite").field("pane", pane).finish_non_exhaustive(),
            Self::TextAreaSizeRequest { pane, .. } => f
                .debug_struct("TextAreaSizeRequest")
                .field("pane", pane).finish_non_exhaustive(),
            Self::CurrentDirectory { pane, cwd } => f
                .debug_struct("CurrentDirectory")
                .field("pane", pane).field("cwd", cwd).finish(),
            Self::CursorBlinkingChanged(pane) => {
                f.debug_tuple("CursorBlinkingChanged").field(pane).finish()
            },
            Self::MouseCursorDirty(pane) => {
                f.debug_tuple("MouseCursorDirty").field(pane).finish()
            },
            Self::ChildExit { pane, code } => f
                .debug_struct("ChildExit").field("pane", pane).field("code", code).finish(),
            Self::Exit(pane) => f.debug_tuple("Exit").field(pane).finish(),
        }
    }
}

#[derive(Clone)]
pub struct TerminalEventProxy {
    pane: PaneId,
    tx: crossbeam_channel::Sender<CoreEvent>,
}
```

The manual `Debug` implementation intentionally redacts clipboard text, PTY writes, and formatter closures so diagnostic logs cannot expose pasted text or terminal query responses. Implement `alacritty_terminal::event::EventListener` as an exhaustive conversion of every variant in the pinned Alacritty `event::Event`. Do not discard query callbacks: the app must answer `ClipboardLoad`, `ColorRequest`, `PtyWrite`, and `TextAreaSizeRequest` by writing the formatter result back through the owning pane runtime. `ResetTitle`, `CursorBlinkingChange`, and `MouseCursorDirty` update app state; `Wakeup` requests redraw.

Implement the independent OSC observer in `osc7.rs`:

```rust
pub const OSC7_PAYLOAD_LIMIT: usize = 8 * 1024;

#[derive(Debug, Default)]
enum OscState {
    #[default]
    Ground,
    Escape,
    Osc,
    OscEscape,
    Discard,
}

#[derive(Debug, Default)]
pub struct Osc7Tracker {
    state: OscState,
    payload: Vec<u8>,
}

impl Osc7Tracker {
    pub fn advance(&mut self, bytes: &[u8]) -> Vec<PathBuf>;
}
```

Use a finite-state scanner with `Ground`, `Escape`, `Osc`, `OscEscape`, and `Discard` states. It recognizes both BEL and ST termination across arbitrary read boundaries, buffers at most `OSC7_PAYLOAD_LIMIT`, and never removes or changes bytes sent to Alacritty. On completion, accept only UTF-8 payloads beginning `7;`; parse the remainder with `url::Url`; require the `file` scheme, no username/password/port/query/fragment, and an absolute decoded path. Remove the URI host before `to_file_path` so standard `file://hostname/path` emitted by local shells is accepted. Reject control characters and reset cleanly after malformed or oversized sequences.

- [ ] **Step 4: Implement command and environment conversion**

Add:

```rust
pub fn tty_options(
    pane: PaneId,
    spec: &SessionSpec,
    ssh_config: &SshRuntimeConfig,
) -> Result<tty::Options, AetherError>;

pub fn default_local_spec() -> LocalSpec {
    #[cfg(target_os = "macos")]
    let program = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"));

    #[cfg(all(unix, not(target_os = "macos")))]
    let program = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/sh"));

    #[cfg(unix)]
    let args = vec!["-l".into()];

    #[cfg(windows)]
    let program = std::env::var_os("COMSPEC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));

    #[cfg(windows)]
    let args = Vec::new();

    LocalSpec {
        program,
        args,
        cwd: std::env::current_dir().ok(),
        env: BTreeMap::new(),
    }
}
```

Every option set must include `TERM=xterm-256color`, `COLORTERM=truecolor`, and `AETHER_PANE_ID`.

- [ ] **Step 5: Implement `TerminalRuntime`**

Expose:

```rust
pub type SharedTerm = Arc<FairMutex<Term<TerminalEventProxy>>>;

pub struct TerminalRuntime {
    pub term: SharedTerm,
    io: EventLoopSender,
}

pub type TerminalRegistry = HashMap<PaneId, TerminalRuntime>;

impl TerminalRuntime {
    pub fn spawn(
        pane: PaneId,
        spec: SessionSpec,
        size: WindowSize,
        config: TerminalConfig,
        ssh_config: SshRuntimeConfig,
        tx: Sender<CoreEvent>,
        existing_term: Option<SharedTerm>,
    ) -> Result<Self, AetherError>;

    pub fn input(&self, bytes: Vec<u8>) -> Result<(), AetherError>;
    pub fn resize(&self, size: WindowSize) -> Result<(), AetherError>;
    pub fn shutdown(&self) -> Result<(), AetherError>;
}
```

Copy the pinned `alacritty_terminal/src/event_loop.rs` into `terminal_io.rs` as `AetherEventLoop`, retaining its poll, write queue, resize, shutdown, drain and ordering logic. Since the pinned Unix PTY token constants are crate-private, define target-specific mirrors in the copied module: read/write `0` and child `1` on Unix; read/write `2` and child `1` on Windows. Record these values in `SOURCE`; the Unix local-PTY test and Windows core CI compile/test gate protect the fixed-commit contract. Add only an optional `{ pane, Osc7Tracker, Sender<CoreEvent> }` output observer. In `pty_read`, immediately before each existing `ansi::Processor::advance` call, pass that same `buf[..unprocessed]` slice to the observer exactly once; emit `CoreEvent::CurrentDirectory` for every accepted path. Enable the observer only for `SessionSpec::Local`, so remote OSC 7 paths are never treated as local filesystem paths.

Create `Term::new` only when `existing_term` is `None`. Spawn `AetherEventLoop` with `drain_on_exit = true` and retain only its `EventLoopSender`; the join handle may detach because `Msg::Shutdown` and child exit terminate the worker. Preserve upstream event ordering: `ChildExit` reports the status before the last PTY read, while `Exit` is emitted by `Term::exit()` only after that drain finishes. When the app receives `CurrentDirectory` for a local pane, update `Pane::cwd`; enqueue a workspace snapshot only when the path actually changed.

- [ ] **Step 6: Add input and resize integration tests**

Test `/bin/cat` by sending `aether-input\n` and asserting it appears in the terminal. Test `/bin/sh -lc 'stty size; read x; stty size'`, resize from 80x24 to 100x40, send a line, and assert both sizes are present.

- [ ] **Step 7: Run tests and commit**

```bash
cargo test -p aether-core --test local_terminal -- --nocapture
cargo test -p aether-core osc7::tests
cargo clippy -p aether-core --all-targets -- -D warnings
git add crates/aether-core
git commit -m "feat: run local terminals with alacritty pty"
```

---

### Task 6: Port the Alacritty Renderer and Show One Interactive Pane

**Files:**
- Create: `crates/aether-app/build.rs`
- Create: `crates/aether-app/src/gl.rs`
- Create: `crates/aether-app/src/geometry.rs`
- Create: `crates/aether-app/src/render/mod.rs`
- Create: `crates/aether-app/src/render/viewport.rs`
- Create: `crates/aether-app/src/render/content.rs`
- Create: `crates/aether-app/src/render/alacritty/`
- Create: `crates/aether-app/src/app.rs`
- Create: `crates/aether-app/src/event.rs`
- Modify: `crates/aether-app/src/main.rs`
- Modify: `crates/aether-app/Cargo.toml`
- Modify: `third_party/alacritty/SOURCE`
- Test: `crates/aether-app/src/render/viewport.rs`

**Interfaces:**
- Consumes: `SharedTerm`, `CoreEvent`, `Rect`.
- Produces: `PaneViewport`, `SizeInfo`, `SharedRenderer`, `AppEvent`, visible single-pane terminal window.

- [ ] **Step 1: Record third-party provenance before copying code**

Update the existing `third_party/alacritty/SOURCE` so it contains:

```text
Project: Alacritty
Repository: https://github.com/alacritty/alacritty
Commit: 852e971cddfabe222d2d5bcda466e130f53af207
License: Apache-2.0
Imported areas: terminal event loop, renderer, glyph cache, GL shaders, terminal renderable cell conversion, keyboard sequence construction
Local changes: event-loop output observer, namespace changes, minimal configuration types, multi-pane viewport/scissor support, Aether event integration
```

Verify the Apache-2.0 text copied in Task 5 still exactly matches the pinned repository.

- [ ] **Step 2: Add renderer dependencies and GL binding generation**

Add app dependencies matching the pinned Alacritty source:

```toml
[dependencies]
aether-core = { path = "../aether-core" }
ahash = { version = "0.8.6", features = ["no-rng"] }
alacritty_terminal.workspace = true
bitflags = "2.10"
copypasta = { version = "0.10.2", default-features = false }
crossbeam-channel.workspace = true
crossfont = "0.8.1"
glutin = { version = "0.32.2", default-features = false, features = ["egl", "wgl"] }
log.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true
unicode-width = "0.2"
winit = { version = "0.30.9", default-features = false, features = ["rwh_06", "serde"] }
regex.workspace = true

[build-dependencies]
gl_generator = "0.14"

[target.'cfg(target_os = "macos")'.dependencies]
objc2 = "0.6.1"
objc2-app-kit = { version = "0.3.1", default-features = false, features = ["std", "NSColorSpace", "NSResponder", "NSView", "NSWindow"] }
objc2-foundation = { version = "0.3.1", default-features = false, features = ["std", "NSLocale", "NSString", "NSUserDefaults"] }
```

Implement `build.rs` from the pinned Alacritty build script, excluding Windows resource embedding until the Windows packaging task.

- [ ] **Step 3: Write failing viewport conversion tests**

```rust
#[test]
fn viewport_uses_bottom_left_gl_origin() {
    let pane = Rect::new(40.0, 70.0, 800.0, 500.0);
    let viewport = PaneViewport::from_top_left(pane, 900.0, 700.0);
    assert_eq!(viewport.x, 40);
    assert_eq!(viewport.y, 130);
    assert_eq!(viewport.width, 800);
    assert_eq!(viewport.height, 500);
}

#[test]
fn terminal_size_never_reports_zero_rows_or_columns() {
    let size = TerminalSize::from_pixels(5.0, 5.0, 9.0, 18.0);
    assert!(size.columns >= 2);
    assert!(size.lines >= 1);
}
```

- [ ] **Step 4: Port exact renderer source areas**

From the pinned Alacritty commit, port these directories and files into `render/alacritty/`:

```text
alacritty/src/renderer/mod.rs
alacritty/src/renderer/platform.rs
alacritty/src/renderer/rects.rs
alacritty/src/renderer/shader.rs
alacritty/src/renderer/text/
```

Replace imports with Aether equivalents:

```text
crate::display::SizeInfo              -> crate::render::viewport::SizeInfo
crate::display::content::RenderableCell -> crate::render::content::RenderableCell
crate::display::color::Rgb            -> crate::render::content::Rgb
crate::config::font::*                 -> crate::render::FontConfig
crate::config::ui_config::Delta        -> crate::render::FontDelta
crate::config::debug::RendererPreference -> crate::render::RendererPreference
crate::gl                              -> crate::gl
crate::renderer::*                     -> crate::render::alacritty::*
```

Do not port Alacritty window, CLI, hints, message bar, scheduler, YAML migration, config watcher or multi-window code.

- [ ] **Step 5: Add multi-pane viewport and scissor support**

Change renderer entrypoints to accept `PaneViewport`:

```rust
pub fn begin_pane(&self, viewport: PaneViewport) {
    unsafe {
        gl::Enable(gl::SCISSOR_TEST);
        gl::Viewport(viewport.x, viewport.y, viewport.width, viewport.height);
        gl::Scissor(viewport.x, viewport.y, viewport.width, viewport.height);
    }
}

pub fn end_pane(&self) {
    unsafe {
        gl::Disable(gl::SCISSOR_TEST);
    }
}
```

Projection matrices remain pane-local. Draw window background once, then clear each pane background while its scissor is active.

- [ ] **Step 6: Implement minimal terminal content conversion**

Build `RenderableCell` directly from `Term::renderable_content()`. Resolve ANSI colors, inverse, dim, bold, wide characters, zero-width extras, cursor shape, selection and search matches. Keep the Aether config limited to foreground, background, ANSI palette, cursor color and opacity.

- [ ] **Step 7: Create the winit application and render one pane**

`AetherApp` owns:

```rust
#[derive(Debug, Clone)]
pub enum AppEvent {
    Core(CoreEvent),
}

pub struct AetherApp {
    window: Option<Window>,
    renderer: Option<SharedRenderer>,
    workspace: Workspace,
    terminals: HashMap<PaneId, TerminalRuntime>,
    pending_exit_codes: HashMap<PaneId, Option<i32>>,
    core_tx: Sender<CoreEvent>,
}
```

Build a typed winit event loop and bridge the core channel before `run_app`:

```rust
let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
let event_proxy = event_loop.create_proxy();
let (core_tx, core_rx) = crossbeam_channel::unbounded();

std::thread::Builder::new()
    .name("aether-core-events".into())
    .spawn(move || {
        while let Ok(event) = core_rx.recv() {
            if event_proxy.send_event(AppEvent::Core(event)).is_err() {
                break;
            }
        }
    })?;
```

Implement `ApplicationHandler<AppEvent>::user_event` so every background PTY event wakes the UI even while winit is waiting. On `resumed`, create the native window and GL context, spawn the active local terminal, and request redraw. Handle `CoreEvent::Wakeup` with `request_redraw`; execute terminal query formatters and send their result through the matching `TerminalRuntime`; update title, cursor blink, bell, and mouse cursor state for their respective events. On `WindowEvent::Resized`, recompute rows/columns and send exactly one `Msg::Resize` when the calculated terminal size changes.

- [ ] **Step 8: Verify a visible interactive terminal**

Run:

```bash
cargo run -p aether-app --release
```

Expected: one native macOS window opens, login zsh accepts input, resizing preserves alignment, and output is rendered through the shared Alacritty renderer.

Run automated checks:

```bash
cargo test -p aether-app
cargo clippy -p aether-app --all-targets -- -D warnings
```

- [ ] **Step 9: Commit**

```bash
git add crates/aether-app third_party
git commit -m "feat: render an interactive terminal pane"
```

---

### Task 7: Implement A/A1 Workspace Chrome, Tabs, and Splits

**Files:**
- Create: `crates/aether-app/src/ui/mod.rs`
- Create: `crates/aether-app/src/ui/tab_bar.rs`
- Create: `crates/aether-app/src/ui/icon_rail.rs`
- Create: `crates/aether-app/src/ui/ssh_drawer.rs`
- Create: `crates/aether-app/src/ui/status_bar.rs`
- Create: `crates/aether-app/src/input/shortcuts.rs`
- Modify: `crates/aether-app/src/app.rs`
- Modify: `crates/aether-app/src/geometry.rs`
- Test: `crates/aether-app/src/geometry.rs`
- Test: `crates/aether-app/src/input/shortcuts.rs`

**Interfaces:**
- Consumes: `WorkspaceAction`, `LayoutNode::pane_rects`, renderer UI primitives.
- Produces: `UiGeometry`, `ShortcutAction`, tab/split UI, A1 overlay drawer geometry.

- [ ] **Step 1: Write failing stable geometry tests**

```rust
#[test]
fn ssh_drawer_does_not_change_terminal_bounds() {
    let closed = UiGeometry::compute(Size::new(1200.0, 800.0), false);
    let open = UiGeometry::compute(Size::new(1200.0, 800.0), true);
    assert_eq!(closed.terminal_area, open.terminal_area);
    assert!(open.ssh_drawer.is_some());
}

#[test]
fn chrome_reserves_fixed_bands() {
    let geometry = UiGeometry::compute(Size::new(1200.0, 800.0), false);
    assert_eq!(geometry.icon_rail.width, 40.0);
    assert_eq!(geometry.tab_bar.height, 34.0);
    assert_eq!(geometry.status_bar.height, 24.0);
}
```

- [ ] **Step 2: Implement UI geometry**

Use constants:

```rust
pub const TAB_BAR_HEIGHT: f32 = 34.0;
pub const ICON_RAIL_WIDTH: f32 = 40.0;
pub const STATUS_BAR_HEIGHT: f32 = 24.0;
pub const SSH_DRAWER_WIDTH: f32 = 280.0;
pub const SPLIT_DIVIDER_WIDTH: f32 = 1.0;
```

The terminal area excludes tab bar, icon rail and status bar and clamps width/height at zero for minimized or undersized windows. The drawer rect starts at the right edge of the icon rail and overlaps the terminal area; its effective width is `min(SSH_DRAWER_WIDTH, terminal_area.width)`, so it never produces negative or off-window geometry.

- [ ] **Step 3: Write shortcut mapping tests**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    NewLocalTab,
    CloseActive,
    SplitHorizontal,
    SplitVertical,
    ToggleSshDrawer,
    Search,
    NextTab,
    PreviousTab,
    Focus(Direction),
    ResizeActive(Direction),
}

assert_eq!(map_shortcut(cmd(KeyCode::KeyT)), Some(ShortcutAction::NewLocalTab));
assert_eq!(map_shortcut(cmd(KeyCode::KeyW)), Some(ShortcutAction::CloseActive));
assert_eq!(map_shortcut(cmd(KeyCode::KeyD)), Some(ShortcutAction::SplitHorizontal));
assert_eq!(map_shortcut(cmd_shift(KeyCode::KeyD)), Some(ShortcutAction::SplitVertical));
assert_eq!(map_shortcut(cmd_shift(KeyCode::KeyO)), Some(ShortcutAction::ToggleSshDrawer));
assert_eq!(map_shortcut(cmd(KeyCode::KeyF)), Some(ShortcutAction::Search));
assert_eq!(map_shortcut(cmd_shift(KeyCode::BracketRight)), Some(ShortcutAction::NextTab));
assert_eq!(map_shortcut(cmd_shift(KeyCode::BracketLeft)), Some(ShortcutAction::PreviousTab));
assert_eq!(map_shortcut(cmd_option(KeyCode::ArrowLeft)), Some(ShortcutAction::Focus(Direction::Left)));
assert_eq!(map_shortcut(cmd_control(KeyCode::ArrowLeft)), Some(ShortcutAction::ResizeActive(Direction::Left)));
```

- [ ] **Step 4: Implement tabs and split actions**

Shortcut matching uses winit `PhysicalKey::Code(KeyCode)` plus modifier state so Command shortcuts remain stable across keyboard layouts; unconsumed keys continue through the terminal input path using their logical text. Map `ShortcutAction::ResizeActive(direction)` to `WorkspaceAction::ResizeActive(direction)` with a fixed ratio step of `0.05`; the core calls `LayoutNode::expand_toward`. Map next/previous tab by resolving the adjacent tab ID with wraparound, then dispatching `ActivateTab`. Map all other UI actions directly to core `WorkspaceAction`. After every structural change:

1. Start or stop returned pane sessions.
2. Recompute pane rectangles.
3. Resize only panes whose row or column count changed.
4. Queue a workspace snapshot save.
5. Request redraw.

- [ ] **Step 5: Render UI chrome and hit regions**

Use renderer rectangles and monospaced UI text. Keep hit regions in the same `UiGeometry` object used for drawing. Render buttons as icons for new tab, SSH drawer and close; tooltips appear after hover without resizing any region.

- [ ] **Step 6: Verify multi-pane behavior**

Manual matrix:

```text
Command+T                creates a local tab
Command+D                splits left/right
Command+Shift+D          splits top/bottom
Command+W                closes active pane and collapses the tree
Command+Option+Arrow     focuses the spatial neighbor
Command+Control+Arrow    changes the nearest split ratio
Opening SSH drawer       leaves every PTY row/column unchanged
```

Run:

```bash
cargo test -p aether-app geometry::tests
cargo test -p aether-app shortcuts::tests
```

- [ ] **Step 7: Commit**

```bash
git add crates/aether-app
git commit -m "feat: add tabs splits and compact workspace ui"
```

---

### Task 8: Port Terminal Input, IME, Mouse, Clipboard, and Search

**Files:**
- Create: `crates/aether-app/src/input/mod.rs`
- Create: `crates/aether-app/src/input/keyboard.rs`
- Create: `crates/aether-app/src/input/mouse.rs`
- Create: `crates/aether-app/src/ui/search_overlay.rs`
- Modify: `crates/aether-app/src/app.rs`
- Modify: `crates/aether-app/src/render/content.rs`
- Test: `crates/aether-app/src/input/keyboard.rs`
- Test: `crates/aether-core/src/terminal.rs`

**Interfaces:**
- Consumes: active pane `TermMode`, winit keyboard/IME/mouse events, clipboard context.
- Produces: terminal byte sequences, selection actions, literal search state.

- [ ] **Step 1: Port and retain upstream keyboard sequence tests**

Port Alacritty `input/keyboard.rs` sequence builder and its tests from the pinned commit. Preserve tests for:

```text
normal arrow keys
APP_CURSOR arrow keys
Control combinations
Alt sends Escape
Kitty keyboard protocol
key repeat and release reporting
numpad application mode
```

Remove Alacritty config binding dependencies by passing only `KeyEvent`, `ModifiersState`, and `TermMode` to:

```rust
pub fn terminal_key_bytes(
    event: KeyEvent,
    modifiers: ModifiersState,
    mode: TermMode,
) -> Vec<u8>;
```

- [ ] **Step 2: Run keyboard tests before wiring UI input**

```bash
cargo test -p aether-app input::keyboard::tests
```

Expected: ported upstream cases pass without a running PTY.

- [ ] **Step 3: Implement IME commit and preedit behavior**

Rules:

```text
Ime::Preedit     stored only in app UI and drawn at the active cursor
Ime::Commit      UTF-8 bytes sent once to active pane
Keyboard text    suppressed while IME is composing
Search open      IME commit updates search text instead of PTY
SSH drawer open  IME commit updates drawer query instead of PTY
```

- [ ] **Step 4: Implement clipboard behavior**

Use `copypasta` with these rules:

```rust
pub enum ClipboardAction {
    CopySelection,
    Paste(String),
}
```

Command+C copies only when a terminal selection exists. Control+C remains a terminal key sequence. Command+V wraps text with `\x1b[200~` and `\x1b[201~` only when `TermMode::BRACKETED_PASTE` is active.

- [ ] **Step 5: Implement mouse selection and terminal mouse reports**

Use pane-local coordinates converted to `alacritty_terminal::index::Point`. When `TermMode::MOUSE_MODE` is active, encode SGR or normal reports; otherwise single/double/triple click starts simple/semantic/line selection.

- [ ] **Step 6: Implement literal search**

Store:

```rust
use alacritty_terminal::term::search::Match;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchDirection {
    Forward,
    Backward,
}

pub struct SearchState {
    pub query: String,
    pub direction: SearchDirection,
    pub focused_match: Option<Match>,
}
```

Call `regex::escape(&state.query)` before creating `RegexSearch`. Map `SearchDirection::Forward` to Alacritty `index::Direction::Right` and `SearchDirection::Backward` to `index::Direction::Left`; this keeps search direction distinct from the layout module's four-way `Direction`. Enter advances forward, Shift+Enter advances backward, and Escape closes the overlay without resetting the current display offset.

- [ ] **Step 7: Add Unicode regression tests**

Feed the same UTF-8 string using every split point between bytes and assert terminal text equals:

```text
中文🙂é
```

The combining accent must remain associated with `e`, and no Unicode replacement character may appear.

- [ ] **Step 8: Run tests and commit**

```bash
cargo test -p aether-app input::keyboard::tests
cargo test -p aether-core unicode_chunking
cargo test --workspace
git add crates
git commit -m "feat: add terminal input selection and search"
```

---

### Task 9: Implement OpenSSH Profiles, ProxyJump, and Host Discovery

**Files:**
- Create: `crates/aether-core/src/ssh.rs`
- Create: `crates/aether-core/src/ssh_config.rs`
- Modify: `crates/aether-core/src/config.rs`
- Modify: `crates/aether-core/src/terminal.rs`
- Modify: `crates/aether-app/src/ui/ssh_drawer.rs`
- Test: `crates/aether-core/src/ssh.rs`
- Test: `crates/aether-core/src/ssh_config.rs`

**Interfaces:**
- Consumes: `SshSpec`, `SshRuntimeConfig`.
- Produces: `SshCommand`, `SshProfile`, `ConnectionsFile`, `discover_hosts`, SSH drawer model.

- [ ] **Step 1: Write failing SSH argv tests**

```rust
#[test]
fn command_uses_argv_and_proxy_jump() {
    let spec = SshSpec {
        profile_id: "prod".into(),
        host: "api-prod".into(),
        user: Some("deploy".into()),
        port: Some(2222),
        jump_host: Some("jump-01".into()),
        identity_file: Some("/tmp/id key".into()),
        auto_reconnect: true,
    };
    let command = build_ssh_command(&spec, &SshRuntimeConfig::default()).unwrap();

    assert_eq!(command.program, "ssh");
    assert_eq!(command.args, vec![
        "-tt", "-S", "none", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3",
        "-o", "SendEnv=-LC_MESSAGES", "-J", "jump-01", "-p", "2222",
        "-i", "/tmp/id key", "deploy@api-prod",
    ]);
    assert_eq!(command.env.get("LC_MESSAGES").map(String::as_str), Some("C"));
    assert!(!command.env.contains_key("LC_ALL"));
}
```

- [ ] **Step 2: Write failing Host discovery tests**

```rust
#[test]
fn discovers_literal_hosts_and_skips_patterns() {
    let input = b"Host api-prod db-stage\n  User deploy\nHost *.internal !blocked\nHost jump-01\n";
    assert_eq!(parse_literal_hosts(input), vec!["api-prod", "db-stage", "jump-01"]);
}
```

- [ ] **Step 3: Implement `SshCommand` and validation**

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshProfile {
    pub id: String,
    pub label: String,
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub jump_host: Option<String>,
    pub identity_file: Option<PathBuf>,
    pub auto_reconnect: bool,
}

impl SshProfile {
    pub fn to_session_spec(&self) -> SshSpec;
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionsFile {
    pub profiles: Vec<SshProfile>,
}

pub fn load_connections(path: &Path) -> Result<ConnectionsFile, AetherError>;
pub fn save_connections(path: &Path, connections: &ConnectionsFile) -> Result<(), AetherError>;

pub struct SshCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

pub fn build_ssh_command(
    spec: &SshSpec,
    runtime: &SshRuntimeConfig,
) -> Result<SshCommand, AetherError>;
```

`build_ssh_command` always adds `-S none` so an Aether pane never reuses or leaves behind a ControlMaster socket. It also adds `-o SendEnv=-LC_MESSAGES`, sets only the child environment variable `LC_MESSAGES=C`, and leaves `LANG`/`LC_CTYPE` untouched. Reject empty host values, host/jump-host values beginning with `-`, and all ASCII control characters in host, user and jump host. Reject an empty profile ID and duplicate IDs when loading `ConnectionsFile`. Accept spaces in identity file paths because argv preserves them. A missing `connections.toml` loads `ConnectionsFile::default`; a malformed file returns an error without changing it. `save_connections` serializes TOML and calls `persistence::atomic_write`. It contains no password, passphrase, private-key content, or expanded environment.

- [ ] **Step 4: Implement one-level Include discovery**

Parse `Host` directives case-insensitively. Resolve `~`, absolute paths, and paths relative to the containing config file. Expand filesystem globs for one Include level only. Deduplicate aliases while preserving first-seen order.

Do not interpret OpenSSH option values. `discover_hosts` returns labels only:

```rust
pub fn discover_hosts(root_config: &Path) -> Result<Vec<String>, AetherError>;
```

- [ ] **Step 5: Wire SSH specs into `tty_options`**

Convert `SshCommand` into `tty::Shell::new(program, args)` and merge its environment with the standard terminal environment. The runtime path remains identical to a local session after options construction.

- [ ] **Step 6: Implement SSH drawer filtering and launch actions**

Drawer entries combine profiles sorted by `last_used_unix_ms` descending with discovered aliases; do not impose a fixed recent-item count. Case-insensitive substring filtering operates on label, host and jump host. Enter dispatches `NewSshTab`; Command+Enter dispatches `SplitActiveWith(SessionSpec::Ssh, Axis::Horizontal)`. After a saved profile launches successfully, update its timestamp and atomically save `connections.toml`; alias-only launches are not persisted unless the user explicitly saves a profile.

- [ ] **Step 7: Run tests and perform local SSH smoke checks**

```bash
cargo test -p aether-core ssh::tests
cargo test -p aether-core ssh_config::tests
ssh -G localhost >/dev/null
cargo run -p aether-app --release
```

Expected: unit tests pass; the drawer can launch an SSH pane and show native OpenSSH password, passphrase and host-key prompts inside the terminal.

- [ ] **Step 8: Commit**

```bash
git add crates
git commit -m "feat: add openssh profiles and proxy jump"
```

---

### Task 10: Implement Disconnect Classification and Reconnection

**Files:**
- Create: `crates/aether-core/src/reconnect.rs`
- Modify: `crates/aether-core/src/session.rs`
- Modify: `crates/aether-core/src/terminal.rs`
- Modify: `crates/aether-app/src/app.rs`
- Modify: `crates/aether-app/src/ui/status_bar.rs`
- Test: `crates/aether-core/src/reconnect.rs`
- Test: `crates/aether-core/tests/ssh_reconnect.rs`

**Interfaces:**
- Consumes: SSH exit status, diagnostic tail, `ReconnectConfig`, existing `SharedTerm`.
- Produces: `ReconnectDecision`, retry deadline, terminal preparation sequence, retry/cancel UI actions.

- [ ] **Step 1: Write failing classification and delay tests**

```rust
#[test]
fn authentication_failure_is_permanent() {
    assert_eq!(
        classify_ssh_exit(Some(255), b"Permission denied (publickey)."),
        ReconnectDecision::Stop(DisconnectReason::Authentication),
    );
}

#[test]
fn every_permanent_message_maps_to_the_expected_reason() {
    let cases = [
        ("Permission denied", DisconnectReason::Authentication),
        ("Host key verification failed", DisconnectReason::HostKey),
        ("REMOTE HOST IDENTIFICATION HAS CHANGED", DisconnectReason::HostKey),
        ("Bad configuration option", DisconnectReason::Configuration),
        ("Could not resolve hostname", DisconnectReason::NameResolution),
    ];

    for (message, reason) in cases {
        assert_eq!(
            classify_ssh_exit(Some(255), message.as_bytes()),
            ReconnectDecision::Stop(reason),
        );
    }
}

#[test]
fn transport_failure_retries() {
    assert_eq!(
        classify_ssh_exit(Some(255), b"client_loop: send disconnect: Broken pipe"),
        ReconnectDecision::Retry(DisconnectReason::Network),
    );
}

#[test]
fn backoff_caps_without_limiting_attempts() {
    let policy = ReconnectPolicy::default();
    assert_eq!(policy.delay_for_attempt(0), Duration::from_secs(1));
    assert_eq!(policy.delay_for_attempt(5), Duration::from_secs(30));
    assert_eq!(policy.delay_for_attempt(100), Duration::from_secs(30));
}
```

- [ ] **Step 2: Implement stable classification**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconnectDecision {
    Retry(DisconnectReason),
    Stop(DisconnectReason),
    CleanExit,
}

pub fn classify_ssh_exit(code: Option<i32>, diagnostic_tail: &[u8]) -> ReconnectDecision;

pub fn terminal_tail(term: &SharedTerm, max_bytes: usize) -> Vec<u8>;
```

Rules, in order:

1. Exit code 0 returns `CleanExit`.
2. Permanent diagnostic strings return `Stop` with their specific reason.
3. Exit code 255 returns `Retry(Network)`.
4. All other statuses return `Stop(Unknown)`.

The permanent mappings are exact case-sensitive substring checks because every SSH process receives `LC_MESSAGES=C`: `Permission denied` -> `Authentication`; `Host key verification failed` and `REMOTE HOST IDENTIFICATION HAS CHANGED` -> `HostKey`; `Bad configuration option` -> `Configuration`; `Could not resolve hostname` -> `NameResolution`.

`terminal_tail` locks the term and walks the active Grid backward from `Dimensions::bottommost_line()`, converting one line at a time with `Term::bounds_to_string`. Stop when accumulated UTF-8 text reaches `max_bytes` or `topmost_line`, reverse the collected lines, then retain exactly the final `max_bytes`. This avoids materializing the entire 10,000-line scrollback. Call it with `16 * 1024`. Never write that diagnostic tail to logs at info level.

- [ ] **Step 3: Implement configurable exponential delay**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub initial_delay: Duration,
    pub multiplier: u32,
    pub max_delay: Duration,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial_delay: Duration::from_secs(1),
            multiplier: 2,
            max_delay: Duration::from_secs(30),
        }
    }
}

impl From<&ReconnectConfig> for ReconnectPolicy {
    fn from(config: &ReconnectConfig) -> Self {
        Self {
            initial_delay: Duration::from_millis(config.initial_delay_ms),
            multiplier: config.multiplier.max(1),
            max_delay: Duration::from_millis(config.max_delay_ms),
        }
    }
}

impl ReconnectPolicy {
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let factor = self.multiplier.saturating_pow(attempt);
        self.initial_delay.saturating_mul(factor).min(self.max_delay)
    }
}
```

- [ ] **Step 4: Preserve same-run scrollback before restarting**

Before spawning the new PTY with the existing `SharedTerm`, feed this sequence through a one-shot `ansi::Processor`:

```rust
const RECONNECT_RESET: &[u8] = b"\x1b[?1049l\x1b[?1l\x1b>\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[0m\r\n";
```

Then feed a dim local line containing the retry attempt and timestamp. Do not send this line to the remote PTY.

- [ ] **Step 5: Drive retries from the winit event loop**

Treat Alacritty exit notifications as a two-phase protocol:

1. On `CoreEvent::ChildExit`, store only `code` in `AetherApp::pending_exit_codes`; do not classify, replace the runtime, or schedule a retry.
2. On the later `CoreEvent::Exit`, remove that code, call `terminal_tail(term, 16 * 1024)`, then classify. This ordering is required because the pinned Alacritty event loop drains PTY output between `ChildExit` and `Exit`.
3. Local sessions transition directly to `Exited`. SSH sessions with `auto_reconnect = false`, expected shutdowns, clean exits, and permanent failures never schedule an automatic retry.

Use `ControlFlow::WaitUntil` with the earlier of the next retry deadline and the next one-second countdown repaint boundary. Countdown wakeups only redraw the status bar; they never start a connection early. On due retry:

1. Set state to `Starting`.
2. Call `TerminalRuntime::spawn` with `existing_term = Some(old_term)`.
3. Replace the old runtime sender.
4. On success set state to `Running`.
5. On another retryable exit use `attempt.saturating_add(1)` and schedule again.

Immediate retry sets deadline to `Instant::now()`. Cancel sets state to `Exited { expected: true }` and suppresses future attempts.

While a pane is `ReconnectPending`, do not buffer or send terminal input. Scrolling, selection, copy, search, immediate retry, and cancel remain active; paste and ordinary key events are ignored with no audible bell. This prevents stale keystrokes from being replayed into the newly created remote shell.

- [ ] **Step 6: Add a fake SSH integration test**

At test runtime use `tempfile::tempdir()` to create an executable temporary shell file named `ssh` that records invocation count, exits 255 with `Broken pipe` twice, then prints `connected` and exits 0. Prepend its directory to the test PATH for this test only. Drive the same two-phase `ChildExit`/`Exit` handler and use this test policy so the test does not wait for production delays:

```rust
let policy = ReconnectPolicy {
    initial_delay: Duration::from_millis(10),
    multiplier: 1,
    max_delay: Duration::from_millis(10),
};
```

Wait with a five-second absolute deadline and assert:

```rust
assert_eq!(recorded_invocations(), 3);
assert!(terminal_text(&runtime.term).contains("connected"));
assert!(matches!(session.state, SessionState::Exited { code: Some(0), expected: false }));
```

- [ ] **Step 7: Run tests and commit**

```bash
cargo test -p aether-core reconnect::tests
cargo test -p aether-core --test ssh_reconnect -- --nocapture
git add crates
git commit -m "feat: reconnect interrupted ssh sessions"
```

---

### Task 11: Complete Workspace Restore, Lazy Session Start, and Error Surfaces

**Files:**
- Modify: `crates/aether-core/src/config.rs`
- Modify: `crates/aether-core/src/persistence.rs`
- Modify: `crates/aether-core/src/workspace.rs`
- Create: `crates/aether-app/src/platform.rs`
- Create: `crates/aether-app/src/persistence_worker.rs`
- Modify: `crates/aether-app/src/app.rs`
- Modify: `crates/aether-app/src/event.rs`
- Modify: `crates/aether-app/src/ui/status_bar.rs`
- Test: `crates/aether-core/tests/workspace_restore.rs`
- Test: `crates/aether-app/src/geometry.rs`

**Interfaces:**
- Consumes: versioned snapshots, `WorkspaceEffect`, session registry.
- Produces: startup restoration, dormant tabs, `PersistenceWorker`, `RendererState`, recoverable error overlays, config directory action.

- [ ] **Step 1: Write failing lazy restore tests**

```rust
#[test]
fn only_active_tab_starts_after_restore() {
    let snapshot = fixture_two_tab_snapshot();
    let (workspace, effects) = Workspace::restore(snapshot, local_spec("/bin/zsh")).unwrap();

    assert_eq!(effects.sessions_to_start.len(), workspace.active_tab().unwrap().root.leaves().len());
    assert!(workspace.tabs.iter().filter(|tab| tab.id != workspace.active_tab).all(|tab| {
        tab.root.leaves().iter().all(|pane| matches!(workspace.panes[pane].state, SessionState::Dormant))
    }));
}

fn fixture_two_tab_snapshot() -> WorkspaceSnapshot {
    WorkspaceSnapshot {
        version: WORKSPACE_SCHEMA_VERSION,
        active_tab: TabId(1),
        tabs: vec![
            TabSnapshot {
                id: TabId(1),
                title_override: None,
                root: LayoutNode::Leaf(PaneId(1)),
                active_pane: PaneId(1),
            },
            TabSnapshot {
                id: TabId(2),
                title_override: Some("Dormant".into()),
                root: LayoutNode::Leaf(PaneId(2)),
                active_pane: PaneId(2),
            },
        ],
        panes: vec![
            PaneSnapshot {
                id: PaneId(1),
                spec: SessionSpec::Local(local_spec("/bin/zsh")),
                title: "Shell".into(),
                cwd: Some("/tmp/active".into()),
            },
            PaneSnapshot {
                id: PaneId(2),
                spec: SessionSpec::Local(local_spec("/bin/zsh")),
                title: "Dormant".into(),
                cwd: Some("/tmp/dormant".into()),
            },
        ],
    }
}
```

- [ ] **Step 2: Implement platform directories and config loading**

Use:

```rust
pub struct AppPaths {
    pub config: PathBuf,
    pub connections: PathBuf,
    pub workspace: PathBuf,
    pub logs: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self, AetherError>;
}

pub fn load_config(path: &Path) -> Result<AppConfig, AetherError>;
pub fn save_config(path: &Path, config: &AppConfig) -> Result<(), AetherError>;
```

Build paths from `ProjectDirs::from("dev", "Aether", "Aether")`. Create directories, but do not create config files until values differ from defaults or a profile is saved. A missing config returns `AppConfig::default`; an existing config is deserialized and passed through `AppConfig::validate`. `save_config` validates, serializes TOML and uses `persistence::atomic_write`.

Define the app-side worker contract:

```rust
pub enum PersistenceRequest {
    SaveWorkspace(WorkspaceSnapshot),
    SaveConfig(AppConfig),
    SaveConnections(ConnectionsFile),
    Shutdown,
}

pub struct PersistenceWorker {
    tx: Sender<PersistenceRequest>,
    join: Option<JoinHandle<()>>,
}

impl PersistenceWorker {
    pub fn spawn(paths: AppPaths, proxy: EventLoopProxy<AppEvent>) -> Result<Self, AetherError>;
    pub fn send(&self, request: PersistenceRequest) -> Result<(), AetherError>;
    pub fn shutdown(mut self) -> Result<(), AetherError>;
}
```

Task 11 extends `AppEvent` with `PersistenceFinished { path: PathBuf, error: Option<String> }`. The worker serially executes the appropriate core save function and sends that event after every request. Structural UI actions enqueue `SaveWorkspace`; profile/config changes enqueue their matching request. `Shutdown` drains all earlier requests, then joins the worker. No UI callback writes files directly.

On application close, first enqueue the latest `WorkspaceSnapshot`, then mark every session exit as expected, send each runtime `Msg::Shutdown`, send `PersistenceRequest::Shutdown`, join the persistence worker, and finally call `ActiveEventLoop::exit`. Expected shutdown events must never enter reconnect classification.

- [ ] **Step 3: Restore structural state before processes**

Load config, connections, discovered SSH aliases and workspace before creating `AetherApp`. A missing workspace (`Ok(None)`) starts a single local tab without an error. If config, connections or alias discovery fails, retain the error and continue with defaults/empty aliases; if a present workspace fails to load, retain the error and start a single local tab. Render every error path and message in a dismissible overlay; never overwrite an invalid file.

- [ ] **Step 4: Implement dormant activation**

When a dormant tab becomes active, call `Workspace::activate_dormant_tab`, execute every pane ID in the returned `WorkspaceEffect::sessions_to_start`, and respect `SshSpec::auto_reconnect`. A dormant SSH pane with auto reconnect disabled transitions to `Exited` and displays a manual Connect action.

- [ ] **Step 5: Implement recoverable pane errors**

Pane-level failures render inside that pane with exact actions:

```text
PTY creation failure       Retry | Close Pane
ssh executable missing     Open Config Directory | Retry | Close Pane
permanent SSH failure      Retry | Close Pane
renderer reinitializing    no destructive action
```

These states must not block output or interaction in sibling panes. Map the first three rows directly from `SessionFailure::{PtyCreation, SshExecutableMissing, SshPermanent}`. `SshPermanent.detail` contains only a short localized reason derived from the matched category, never the captured 16 KiB diagnostic tail.

Track renderer recovery separately from session state:

```rust
pub enum RendererState {
    Ready(SharedRenderer),
    Reinitializing,
    Failed(String),
}
```

Implement `platform::open_directory(path: &Path) -> Result<(), AetherError>` with argv-only process launches: `/usr/bin/open <path>` on macOS, `xdg-open <path>` on Linux, and `explorer.exe <path>` on Windows. The icon-rail settings action and `Open Config Directory` error action both call this function.

On a GL surface/context error, keep every `SharedTerm`, set the renderer state to reinitializing, drop only GL-owned objects, and rebuild the context, renderer and shared glyph cache on the next event-loop opportunity. If rebuilding fails, retain the error and retry only on explicit user action; never close pane sessions because rendering failed.

- [ ] **Step 6: Run restore and geometry tests**

```bash
cargo test -p aether-core --test workspace_restore
cargo test -p aether-app geometry::tests
cargo test --workspace
```

- [ ] **Step 7: Commit**

```bash
git add crates
git commit -m "feat: restore workspaces and lazy sessions"
```

---

### Task 12: Compatibility Fixtures, Performance Baseline, and macOS Packaging

**Files:**
- Create: `crates/aether-core/tests/fixtures/`
- Create: `crates/aether-core/tests/vt_compat.rs`
- Create: `crates/aether-app/tests/viewport_regression.rs`
- Create: `crates/aether-app/src/benchmark.rs`
- Create: `scripts/benchmark-terminal.sh`
- Create: `scripts/package-macos.sh`
- Create: `packaging/macos/Info.plist`
- Create: `.github/workflows/ci.yml`
- Create: `THIRD_PARTY_NOTICES.md`
- Modify: `crates/aether-app/src/app.rs`
- Modify: `crates/aether-app/src/main.rs`
- Modify: `README.md`

**Interfaces:**
- Consumes: completed app.
- Produces: compatibility regression suite, repeatable measurement output, macOS `.app` bundle metadata.

- [ ] **Step 1: Import licensed VT fixtures with provenance**

Import a focused set covering printable text, wrapping, cursor movement, erase, alternate screen, OSC title, OSC 8 hyperlinks, bracketed paste and wide characters. For every imported directory, add a `LICENSE` file and a `SOURCE` file with repository, commit and original path.

- [ ] **Step 2: Create fixture runner tests**

`vt_compat.rs` reads each `.in` byte stream, feeds it through `ansi::Processor` using multiple chunk sizes, serializes the grid, and compares it with the checked-in expected output. Run every fixture with chunk sizes 1, 2, 3, 7, 64 and full length.

- [ ] **Step 3: Add renderer viewport regression tests**

Verify that two pane viewports never overlap outside the divider, scissor rectangles stay inside the framebuffer, and HiDPI conversion rounds consistently at scale factors 1.0, 1.5 and 2.0.

- [ ] **Step 4: Add a repeatable benchmark command**

Add a hidden, automation-only app entrypoint with exact options:

```text
aether-app --benchmark-scenario <one-local|four-local|two-local-two-ssh-sim> \
  --benchmark-fixture <path> \
  --benchmark-ready-file <path>
```

Define `BenchmarkScenario::{OneLocal, FourLocal, TwoLocalTwoSshSim}` in `benchmark.rs` and unit-test all three spellings plus rejection of unknown values. Each scenario builds its pane tree through `WorkspaceAction`: `OneLocal` creates one `/bin/cat <fixture>` pane; `FourLocal` creates four; `TwoLocalTwoSshSim` creates two normal local panes plus two local PTY simulator panes titled `SSH simulator`. The simulator deliberately avoids real network I/O because local and SSH sessions share the same `TerminalRuntime` after command construction. After all fixture processes emit `CoreEvent::Exit` and the first complete redraw finishes, write `scenario=<name> elapsed_ms=<value>` atomically to the ready file. Normal launches never enter this path.

Use `crates/aether-core/tests/fixtures/benchmark/vt-heavy.in` as the fixed input. Create `scripts/benchmark-terminal.sh` with `set -euo pipefail`. It must:

1. Build `aether-app --release`.
2. Launch each of the three scenario names above and wait up to 10 seconds for its ready file, failing with the captured app log if readiness never arrives.
3. Record process RSS using `ps -o rss= -p "$pid"` only after readiness.
4. Append the app-reported fixture-to-first-redraw elapsed time and RSS to the result.
5. Terminate and `wait` for each benchmark process before starting the next scenario.
6. Write timestamped plain-text results under `target/benchmarks/` and print that path.

The script reports values without enforcing a pass/fail threshold. Run it under the same display scale, window size and fixture when comparing Aether with another terminal.

- [ ] **Step 5: Add macOS bundle metadata**

Set bundle identifier `dev.aether.terminal`, executable `aether-app`, `NSHighResolutionCapable=true`, and `LSMinimumSystemVersion=13.0`. Create `scripts/package-macos.sh` with `set -euo pipefail`; it builds with `MACOSX_DEPLOYMENT_TARGET=13.0`, creates `target/package/Aether.app/Contents/{MacOS,Resources}`, copies the binary, `Info.plist`, Apache license and notices, verifies the binary's minimum OS with `otool -l`, and applies ad-hoc signing with `codesign --force --deep --sign -`. A non-13.0 load-command result fails the script. A branded icon and notarized distribution are explicitly deferred beyond the functional MVP.

- [ ] **Step 6: Run the complete verification matrix**

Create a CI matrix with `macos`, `ubuntu`, and `windows` runners. macOS runs fmt, workspace clippy, workspace tests, and the release build with `MACOSX_DEPLOYMENT_TARGET=13.0`; Ubuntu and Windows run `cargo fmt --check`, `cargo clippy -p aether-core --all-targets -- -D warnings`, `cargo test -p aether-core`, and `cargo check -p aether-core`. The GUI benchmark remains a local release-gate command because hosted runners do not provide a stable interactive display baseline. This is the first-release cross-platform contract; non-macOS app packaging remains out of scope.

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --workspace --release
./scripts/benchmark-terminal.sh
./scripts/package-macos.sh
```

Manual macOS checks:

```text
zsh login shell
vim and tmux keyboard modes
top and less alternate screen
中文输入法 composition and commit
emoji and combining characters
horizontal and vertical split resize
OpenSSH key and passphrase prompt
ProxyJump through a configured alias
network loss, retry, immediate retry and cancel
normal remote exit without reconnect
application restart and lazy workspace restore
```

- [ ] **Step 7: Review third-party notices**

Confirm Apache-2.0 and MIT texts are present for copied source and fixtures. Confirm no Kitty or iTerm2 GPL source was copied.

- [ ] **Step 8: Commit**

```bash
git add .github README.md THIRD_PARTY_NOTICES.md crates packaging scripts third_party
git commit -m "test: add compatibility and release verification"
```

---

## Final Review Gate

Before declaring implementation complete, verify every requirement in the design spec maps to a passing test or an explicit manual check above. The final branch must satisfy:

| Design acceptance criterion | Implementation/test coverage |
|---|---|
| Local login shell and common TUI | Tasks 5, 6, 8, 12 |
| Tabs, splits, focus and resize | Tasks 3, 4, 7 |
| CJK, emoji, combining and chunked UTF-8 | Tasks 6, 8, 12 |
| OpenSSH aliases, keys, Agent, Keychain and ProxyJump | Task 9 |
| Automatic, immediate and cancelled reconnect | Task 10 |
| Clean remote exit does not reconnect | Task 10 |
| Structural restore without process-resume claim | Tasks 4, 11 |
| A1 drawer never resizes PTY | Task 7 |
| Format, clippy, test and release gates | Tasks 1-12 final commands |
| Same-machine release benchmark record | Task 12 |

```bash
git status --short
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

Expected final state:

- `git status --short` is empty.
- All automated commands exit with code 0.
- The release application opens a local login shell on macOS.
- A/A1 workspace, SSH, ProxyJump, reconnect and restore manual checks pass.
- Benchmark output exists and has been compared against at least one existing terminal under the same workload.

## Implementation Checklist

The detailed checkbox steps above are the source of truth. Execute them in this global order, stopping at every task boundary for review:

1. Execute Task 1 Step 1: initialize Git and create workspace manifests.
2. Execute Task 1 Step 2: add failing identifier tests.
3. Execute Task 1 Step 3: verify the identifier tests fail.
4. Execute Task 1 Step 4: implement IDs and root errors.
5. Execute Task 1 Step 5: verify the workspace.
6. Execute Task 1 Step 6: commit Task 1.
7. Execute Task 2 Step 1: add failing config and session tests.
8. Execute Task 2 Step 2: verify the config and session tests fail.
9. Execute Task 2 Step 3: implement configuration structures and validation.
10. Execute Task 2 Step 4: implement session specifications and pane state.
11. Execute Task 2 Step 5: run core tests and clippy.
12. Execute Task 2 Step 6: commit Task 2.
13. Execute Task 3 Step 1: add failing split-tree tests.
14. Execute Task 3 Step 2: verify the layout tests fail.
15. Execute Task 3 Step 3: implement the layout model.
16. Execute Task 3 Step 4: add layout invariants.
17. Execute Task 3 Step 5: run layout tests.
18. Execute Task 3 Step 6: commit Task 3.
19. Execute Task 4 Step 1: add failing workspace action tests.
20. Execute Task 4 Step 2: add failing persistence tests.
21. Execute Task 4 Step 3: implement workspace actions and effects.
22. Execute Task 4 Step 4: implement snapshots and atomic writes.
23. Execute Task 4 Step 5: run workspace and persistence tests.
24. Execute Task 4 Step 6: commit Task 4.
25. Execute Task 5 Step 1: add the failing local PTY integration test.
26. Execute Task 5 Step 2: verify the PTY test fails.
27. Execute Task 5 Step 3: record provenance and implement the core event proxy plus OSC 7 observer.
28. Execute Task 5 Step 4: implement local and SSH command option conversion.
29. Execute Task 5 Step 5: adapt the pinned event loop and implement `TerminalRuntime` plus registry.
30. Execute Task 5 Step 6: add input and resize integration tests.
31. Execute Task 5 Step 7: verify and commit Task 5.
32. Execute Task 6 Step 1: record Alacritty provenance and license.
33. Execute Task 6 Step 2: add renderer dependencies and GL bindings.
34. Execute Task 6 Step 3: add failing viewport tests.
35. Execute Task 6 Step 4: port the pinned renderer areas.
36. Execute Task 6 Step 5: add pane viewport and scissor support.
37. Execute Task 6 Step 6: implement terminal renderable-content conversion.
38. Execute Task 6 Step 7: implement winit lifecycle and the core-event bridge.
39. Execute Task 6 Step 8: verify one visible interactive pane.
40. Execute Task 6 Step 9: commit Task 6.
41. Execute Task 7 Step 1: add stable A/A1 geometry tests.
42. Execute Task 7 Step 2: implement UI geometry.
43. Execute Task 7 Step 3: add shortcut mapping tests.
44. Execute Task 7 Step 4: implement tab and split actions.
45. Execute Task 7 Step 5: render workspace chrome and hit regions.
46. Execute Task 7 Step 6: verify multi-pane behavior.
47. Execute Task 7 Step 7: commit Task 7.
48. Execute Task 8 Step 1: port upstream keyboard sequence tests.
49. Execute Task 8 Step 2: verify keyboard tests before UI wiring.
50. Execute Task 8 Step 3: implement IME behavior.
51. Execute Task 8 Step 4: implement clipboard behavior.
52. Execute Task 8 Step 5: implement mouse selection and reports.
53. Execute Task 8 Step 6: implement literal active-pane search.
54. Execute Task 8 Step 7: add Unicode chunking regressions.
55. Execute Task 8 Step 8: verify and commit Task 8.
56. Execute Task 9 Step 1: add failing SSH argv tests.
57. Execute Task 9 Step 2: add failing host-discovery tests.
58. Execute Task 9 Step 3: implement profiles, connections and SSH command validation.
59. Execute Task 9 Step 4: implement one-level OpenSSH Include discovery.
60. Execute Task 9 Step 5: wire SSH specs into the shared terminal runtime.
61. Execute Task 9 Step 6: implement SSH drawer filtering and launch actions.
62. Execute Task 9 Step 7: run SSH tests and smoke checks.
63. Execute Task 9 Step 8: commit Task 9.
64. Execute Task 10 Step 1: add reconnect classification and delay tests.
65. Execute Task 10 Step 2: implement permanent-error and exit classification.
66. Execute Task 10 Step 3: implement `ReconnectPolicy` and capped backoff.
67. Execute Task 10 Step 4: reset terminal modes while preserving scrollback.
68. Execute Task 10 Step 5: implement two-phase exit handling and retry scheduling.
69. Execute Task 10 Step 6: add the fast fake-SSH integration test.
70. Execute Task 10 Step 7: verify and commit Task 10.
71. Execute Task 11 Step 1: add lazy workspace restore tests.
72. Execute Task 11 Step 2: implement platform paths and config loading.
73. Execute Task 11 Step 3: restore structure before processes.
74. Execute Task 11 Step 4: implement dormant-tab activation.
75. Execute Task 11 Step 5: implement recoverable pane error surfaces.
76. Execute Task 11 Step 6: run restore and geometry tests.
77. Execute Task 11 Step 7: commit Task 11.
78. Execute Task 12 Step 1: import licensed VT fixtures with provenance.
79. Execute Task 12 Step 2: implement chunked fixture runner tests.
80. Execute Task 12 Step 3: add renderer viewport regressions.
81. Execute Task 12 Step 4: implement automated benchmark scenarios and script.
82. Execute Task 12 Step 5: add macOS 13.0 bundle metadata.
83. Execute Task 12 Step 6: run the complete verification matrix.
84. Execute Task 12 Step 7: review all third-party notices.
85. Execute Task 12 Step 8: commit Task 12 and run the final review gate.
