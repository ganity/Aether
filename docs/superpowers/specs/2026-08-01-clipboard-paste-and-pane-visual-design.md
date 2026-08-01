# Aether 图片粘贴与分屏视觉设计

创建日期：2026-08-01  
状态：已确认，待规格审阅  
关联范围：macOS 图片剪贴板粘贴、分屏边界与活动 pane 状态

## 1. 背景与问题

当前 `aether-app` 使用 `copypasta 0.10.2` 访问系统剪贴板。该库的 `ClipboardProvider` 接口只提供 `String` 类型的读取和写入。macOS 实现只读取 `NSPasteboardTypeString` 和文件 URL；当剪贴板只有 PNG/TIFF 图片时，`get_contents()` 返回错误。`Cmd+V` 的处理函数只处理文字结果，因此图片不会进入当前 pane，也没有错误反馈。

Aether 当前的终端渲染链路只处理 Alacritty 的字符 cell、光标和矩形覆盖层，没有图片协议解析、图片资源缓存或图片纹理绘制能力。首版设计也把 Kitty Graphics、Sixel 和 iTerm2 inline image 列为非目标。因此本次图片粘贴不做终端内图片显示，而是把图片转换为 shell 可用的临时文件路径。

当前布局树计算出的 pane 矩形彼此相接，没有可见分隔带。活动 pane 的现有标记只在左侧绘制有限高度的短竖线，文字输出较多时无法稳定区分 pane，也不能快速判断活动 pane 的完整边界。

## 2. 目标

本次变更需要达到以下结果：

1. 保持现有文字复制、文字粘贴、括号粘贴和终端内剪贴板请求行为不变。
2. macOS 剪贴板只有图片时，`Cmd+V` 将图片保存到系统临时目录，并向当前 pane 输入经过 shell 转义的路径。
3. 本地 pane 和 SSH pane 使用同一条 PTY 输入路径；Aether 不上传、改写或拦截图片路径，由当前 shell/SSH 工具决定后续处理。
4. 分屏之间有稳定的中性分隔带，横向和纵向 split 都能识别。
5. 活动 pane 有贯穿自身完整高度的左侧高亮竖线，并有一圈低对比度浅色激活描边。
6. 分隔带和激活描边不改变布局比例、终端网格尺寸或 PTY 行列数。

## 3. 非目标

本次不包含：

- 在 Aether 窗口内直接解码或显示图片。
- Kitty Graphics、Sixel、iTerm2 inline image 或其他图片协议支持。
- 将本地图片自动上传到 SSH 服务器。
- 引入图片解码库、图片压缩或格式转换。
- 改造现有 workspace、tab、SSH 重连和终端输入协议。
- 为 Windows/Linux 增加图片剪贴板实现；非 macOS 平台继续保留文字剪贴板行为。

## 4. 交互与数据流

### 4.1 文字优先

`Cmd+V` 保持文字优先顺序：先调用现有文字剪贴板读取逻辑。如果剪贴板包含可读取的文字或文件路径字符串，沿用现有 bracketed paste 包装规则，把文字写入活动 pane。

只有在文字读取失败或剪贴板没有文字时，才尝试读取图片。这样可以避免某些同时提供文字和图片表示的应用在普通文字粘贴场景下产生行为变化。

### 4.2 图片回退

macOS 图片回退读取系统 general pasteboard 的第一个可用图片表示，优先级为 PNG，其次为 TIFF。读取到的内容保持原始字节，不解码、不转换。

图片写入系统临时目录下由 Aether 管理的目录，使用不可预测的唯一文件名和对应扩展名，例如 `aether-paste-unique-id.png`。文件写入成功后生成 shell 单引号字面量：路径中的单引号使用 POSIX shell 的 `'\''` 形式转义，避免路径内容被当成命令或参数。

最终输入内容只包含这个路径，不自动追加换行。若当前终端启用了 `BRACKETED_PASTE`，路径和普通文字一样包裹在 `ESC[200~` 与 `ESC[201~` 之间。

### 4.3 SSH 行为

图片路径直接交给当前 pane 的 PTY。Aether 不根据 `SessionSpec::Ssh` 分支上传文件，也不改变路径内容。这样本地 shell、OpenSSH、跳板连接和远端 shell 继续共享现有终端输入语义；远端工具是否能访问本机路径由 SSH 工具和远端环境自行决定。

### 4.4 失败行为

以下情况不应关闭窗口、结束 pane 或吞掉已有终端状态：

- 剪贴板上下文不可用：保持现有文字粘贴失败行为，并记录可诊断错误。
- 没有 PNG/TIFF 图片表示：本次粘贴无输入，并记录“剪贴板没有可用图片”的诊断信息。
- 临时目录或文件写入失败：不向 PTY 写入半成品路径，向现有错误反馈通道报告失败。
- 图片数据为空：按读取失败处理，不创建空文件。

错误反馈使用现有非致命错误状态，不弹出额外系统窗口；诊断文本不得包含图片二进制内容。

## 5. 技术设计

### 5.1 剪贴板边界

在 `crates/aether-app/src/platform.rs` 增加平台相关图片剪贴板边界。macOS 实现负责：

- 获取 general pasteboard。
- 判断 PNG/TIFF 表示是否存在。
- 读取 `NSData` 字节并返回格式与字节数组。

非 macOS 实现返回“不支持图片剪贴板”的结构化结果，避免在主流程中散落条件编译。现有 `copypasta::ClipboardContext` 继续负责文字剪贴板，不替换其职责。

`crates/aether-app/Cargo.toml` 只补充现有 `objc2-app-kit` 与 `objc2-foundation` 所需的 pasteboard/data feature；不新增第三方图片库。依赖版本和 lockfile 必须保持当前 Rust 1.85 MSRV 约束。

### 5.2 应用粘贴流程

在 `crates/aether-app/src/app.rs` 把现有 `paste_clipboard_to_active_pane` 拆成清晰的文字路径和图片回退路径。两条路径最终都调用现有 `input_to_pane`，从而复用活动 pane、重连保护和 bracketed paste 规则。

图片路径生成、shell quoting 和临时文件写入使用可独立测试的纯函数/小边界，主应用只负责协调剪贴板、文件写入、错误反馈和 PTY 输入。不要把图片字节放入 `CoreEvent` 或 workspace 持久化结构。

### 5.3 分屏视觉层

在 `crates/aether-core/src/layout.rs` 或与现有布局计算同一边界的渲染辅助函数中，增加基于同一 split ratio 的分隔矩形计算。逻辑 pane 矩形和 PTY 尺寸保持不变；分隔矩形作为绘制层覆盖在 pane 边缘的现有 padding 区域，因此不抢占终端 cell。

分隔带使用约 6 个逻辑像素，并按窗口 scale factor 转换到物理像素。颜色使用 theme-aware 的中性 surface/border 色，横向 split 生成竖向分隔带，纵向 split 生成横向分隔带。嵌套 split 必须递归生成，不重复叠加同一条边界。

活动 pane 绘制顺序如下：

1. 终端 cell、光标和下划线等现有内容。
2. 所有 split 分隔带。
3. 活动 pane 内侧浅色激活描边，约 1 个逻辑像素，使用主题 accent 的低 alpha。
4. 活动 pane 左侧高亮竖线，约 3 个逻辑像素，从 pane 顶部贯穿到底部。
5. 现有关闭按钮、错误浮层、搜索框和其他 UI overlay。

激活描边必须 inset 到 pane 内部，避免覆盖相邻 pane 的内容；左侧竖线与描边共享主题 accent，但竖线保持更高对比度。非活动 pane 不增加完整边框，继续使用分隔带区分。

## 6. 组件关系与文件范围

预期代码范围如下，实际实施时只在确有必要的文件中修改：

- `crates/aether-app/Cargo.toml`：启用现有 macOS pasteboard/data API 所需 features。
- `Cargo.lock`：依赖 feature 变化后的锁文件同步。
- `crates/aether-app/src/platform.rs`：macOS 图片剪贴板读取和非 macOS fallback。
- `crates/aether-app/src/app.rs`：Cmd+V 文字优先、图片回退、临时文件路径输入和活动 pane 绘制调用。
- `crates/aether-core/src/layout.rs` 或对应渲染辅助模块：递归生成 split 分隔矩形。
- `crates/aether-app/src/geometry.rs`、`crates/aether-app/src/ui/mod.rs` 或现有 UI 模块：主题色、scale factor 和分隔/激活 scene 的几何辅助。
- 相关单元测试文件：shell quoting、图片选择、分隔几何和 active scene。

不修改已有用户工作区中的无关设置、文档或其他未关联功能。

## 7. 验证标准

### 自动化验证

- 图片格式选择优先 PNG、无 PNG 时回退 TIFF、空数据被拒绝。
- shell quoting 能处理空格、单引号和普通临时路径。
- 文字粘贴的 bracketed/unbracketed 两种序列保持原样。
- 分隔矩形覆盖横向、纵向和嵌套 split，边界不超出 terminal area。
- active scene 的竖线高度等于 pane 高度，描边只位于活动 pane 内部。
- `cargo fmt --check` 通过。
- `cargo test --locked --all-targets` 通过；macOS 目标额外运行 app/core 测试。

### 手工验收

在 macOS 窗口中分别验证：

1. 普通文字 `Cmd+V` 仍按原行为输入。
2. 从截图工具复制 PNG，`Cmd+V` 后当前 shell 出现带引号的临时路径，路径对应文件存在且可被图片工具读取。
3. 从可产生 TIFF 表示的应用复制图片，路径扩展名和文件内容匹配 TIFF。
4. 本地 pane 和 SSH pane 都走同一个输入动作，不出现额外上传或 Aether 内置图片预览。
5. 2-pane、3-pane、嵌套横纵 split 下分隔带清晰，活动 pane 左竖线贯穿完整高度，浅色描边不遮挡文字。
6. Retina scale factor 下分隔带、竖线和描边仍稳定，不发生尺寸跳动。

## 8. 已确认的决策

- 图片粘贴采用“临时文件 + shell 路径”，不采用终端内图片显示。
- SSH pane 不做上传或特殊改写，交给当前 SSH/远端工具处理。
- 分屏采用方案 A：中性分隔带 + active 全高左竖线。
- active 状态叠加浅色低对比度描边。
- macOS 原生 pasteboard 是首版图片读取边界；不引入图片解码器或图片协议。
