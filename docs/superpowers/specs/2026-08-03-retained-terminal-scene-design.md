# Aether 持久化终端场景渲染设计

**日期：** 2026-08-03

## 目标

在不改变终端输入、VT 解析、SSH、选择、光标、IME 和 UI 行为的前提下，降低终端输出期间的 CPU 占用。

验收目标：

- 单次命令输出完成后，窗口平均 CPU 接近空闲水平；
- 连续输出场景平均 CPU 目标低于 3%；
- 输出期间最多约 30 FPS；
- 没有可见变化时不提交新的窗口帧；
- 未激活 tab 的 PTY 继续解析，但不触发窗口绘制。

## 现状与根因

当前 Aether 已经合并重复重绘请求，并将输出帧率限制到约 30 FPS。但每次 `draw()` 仍然清空默认 framebuffer，重新遍历每个可见 pane 的 `RenderableContent`，重新提交全部 cell，然后交换窗口 buffer。

因此，即使 PTY 只改变一行，CPU 和图形驱动仍承担近似整屏绘制工作。Alacritty 的 `TermDamage` 可以准确提供变化行，但单独接入它不能解决默认 framebuffer 每帧清空和全量合成的问题。

## 设计概览

终端内容改为渲染到持久化的窗口级场景纹理：

```text
PTY read
  -> Term parser updates terminal and damage rows
  -> pane dirty state is merged
  -> at most one frame is scheduled per output interval
  -> only damaged pane rows are cleared and redrawn into scene FBO
  -> scene texture is composited as one quad
  -> UI rectangles, labels, cursor and overlays draw above it
```

窗口级场景纹理而不是每 pane 一个纹理，原因是可以统一处理 pane 分割线、underlay、窗口 resize 和最终合成。终端 pane 的 dirty rect 会映射到场景纹理中的物理像素区域。

## 组件边界

### 输出与重绘调度

`terminal_io` 保持现有大块 PTY 读取和 VT 解析。每次解析完成只更新对应 pane 的输出 dirty 状态；重复 `Wakeup` 不重复创建窗口 redraw 请求。

`RedrawScheduler` 保留当前 dirty、pending、occluded 和 deadline 状态，输出场景使用约 30 FPS 的上限。UI 输入、resize、主题和 renderer recovery 可以立即标记 full invalidation，但仍通过同一个 pending 状态合并重复请求。

### Pane render model

每个 pane 保存：

- 终端尺寸和布局版本；
- 最近一次 `TermDamage` 转换出的行范围；
- 每个可见行的 `RenderableCell` 和 underline/strikeout 数据；
- 最近一次 cursor、selection、IME 和搜索状态的版本。

收到 partial damage 时只重建受影响行。以下情况强制 full rebuild：尺寸变化、字体或主题变化、滚动 display offset 变化、selection/search 变化、cursor 旧位置或新位置变化，以及 GPU context reset。

终端锁只覆盖 damage 读取和 CPU render model 更新；所有 OpenGL 调用在锁释放后执行。

### 持久化 scene FBO

renderer 创建一个与物理 framebuffer 尺寸匹配的 RGBA scene texture 和 framebuffer object。scene FBO 保存上一次完成的 pane underlay 与终端内容。

- full invalidation：清空 scene FBO，并按当前布局绘制所有 visible panes；
- partial invalidation：对 dirty pane rect 使用 scissor 清理，再绘制对应行的 cell 和矩形；
- 无 dirty：不绑定 scene FBO，不执行终端绘制；
- scene FBO 完成后解绑，并用固定的 textured quad 一次合成到默认 framebuffer。

默认 framebuffer 仍负责最终透明背景、UI chrome、cursor/IME 和 overlay。终端 scene 的 alpha 必须保留，以兼容当前窗口透明度和 cell 背景 alpha 语义。

### Fallback

FBO 创建、纹理分配、尺寸重建或 context recovery 失败时，renderer 标记 scene full invalidation，并回退到现有全量绘制路径完成当前帧。下一帧继续尝试重建 scene FBO；不能丢失 PTY 数据或阻塞终端输入。

## 状态失效规则

以下状态变更会触发 full scene invalidation：

- 窗口物理尺寸、scale factor 或 pane 布局变化；
- 终端字体、字号、主题、透明度变化；
- active tab、pane 可见性或 SSH drawer 改变终端区域；
- terminal display offset、selection、search decoration 改变；
- OpenGL context reset 或 scene texture 被重新创建。

以下状态只触发局部 invalidation：

- PTY 输出导致的 `TermDamage::Partial`；
- 光标从旧 cell 移动到新 cell；
- 光标 blink 切换；
- 单行 underline、strikeout 或 IME preedit 变化。

## 测试与验收

纯逻辑测试覆盖：

- partial damage 合并相邻行；
- full invalidation 覆盖所有 pane；
- cursor 旧/新位置同时失效；
- resize、主题和 selection 强制 full rebuild；
- 无 dirty 时 scheduler 不请求新帧；
- scene FBO 尺寸变化会重新创建并保留 full invalidation。

渲染验证覆盖 GLSL3 和 GLES2：

- 单 pane、多 pane、透明背景和分割线；
- cursor、selection、IME、搜索和 UI overlay；
- context reset 和 FBO 创建失败 fallback；
- resize 后没有旧纹理内容残留。

性能验收使用现有 macOS benchmark：

- idle 15 秒；
- visible continuous output 15 秒；
- background tab output 15 秒；
- 记录 CPU、实际 FPS、RSS 和 scene partial/full frame 比例。

目标是连续输出低于 3%，单次输出后回到接近 idle；若只通过降低 FPS 达标而 partial frame 比例没有下降，则视为未完成。

## 非目标

本设计不迁移到 Metal 或 wgpu，不暂停后台 PTY，不改变 SSH/plux 行为，不修改终端协议语义，也不把 UI chrome 强行放入终端 scene FBO。
