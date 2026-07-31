use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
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
