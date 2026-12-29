use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Message(String),

    #[error("主机不存在: {0}")]
    HostNotFound(String),

    #[error("会话不存在: {0}")]
    SessionNotFound(String),

    #[error("主密码错误或加密文件已损坏")]
    Crypto,

    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),

    #[error("SSH 错误: {0}")]
    Ssh(String),

    #[error("SFTP 错误: {0}")]
    Sftp(String),

    #[error("网络同步错误: {0}")]
    Sync(String),
}

impl From<russh::Error> for AppError {
    fn from(e: russh::Error) -> Self {
        Self::Ssh(e.to_string())
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        Self::Sync(e.to_string())
    }
}

impl From<AppError> for String {
    fn from(e: AppError) -> Self {
        e.to_string()
    }
}

impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
