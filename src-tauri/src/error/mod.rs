use serde::{Serialize, Serializer};

/// Unified application error type. It serializes to a human readable string
/// so the frontend can display the message directly in a toast or inline hint.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Message(String),
    #[error("文件读写失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("数据库操作失败：{0}")]
    Database(#[from] rusqlite::Error),
    #[error("数据序列化失败：{0}")]
    Serde(#[from] serde_json::Error),
    #[error("编码或封装失败：{0}")]
    Encoder(String),
    #[error("屏幕采集失败：{0}")]
    Capture(String),
    #[error("音频采集失败：{0}")]
    Audio(String),
    #[error("当前平台暂不支持：{0}")]
    Unsupported(String),
    #[error("窗口操作失败：{0}")]
    Tauri(#[from] tauri::Error),
}

impl AppError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    pub fn encoder(message: impl Into<String>) -> Self {
        Self::Encoder(message.into())
    }

    pub fn capture(message: impl Into<String>) -> Self {
        Self::Capture(message.into())
    }

    pub fn audio(message: impl Into<String>) -> Self {
        Self::Audio(message.into())
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl From<String> for AppError {
    fn from(value: String) -> Self {
        Self::Message(value)
    }
}

impl From<&str> for AppError {
    fn from(value: &str) -> Self {
        Self::Message(value.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
