# Aether

macOS 优先的 Rust 终端。

## 开发

```bash
cargo test --workspace
cargo run -p aether-app
```

## 外观配置

首次启动会生成 `config.toml`。点击左下角 `CFG` 可直接打开；修改后重启 Aether 生效。

```toml
[terminal]
font_family = "Menlo"
font_size = 16
scrollback_lines = 10000

[theme]
foreground = "#d8dee9"
background = "#1e1e1e"
cursor = "#ffffff"
opacity_percent = 100
```

完整配置文件还包含 16 个 ANSI 颜色，可直接修改对应色值。

## Benchmark

```bash
./scripts/benchmark-terminal.sh
```

## 打包

```bash
./scripts/package-macos.sh
```
