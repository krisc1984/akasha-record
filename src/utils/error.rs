//! 错误处理

use thiserror::Error;

/// 阿卡夏记录错误类型
#[derive(Error, Debug)]
pub enum AkashaError {
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON 解析错误: {0}")]
    Json(#[from] serde_json::Error),

    #[error("实体不存在: {0}")]
    EntityNotFound(String),

    #[error("LoreEntry 不存在: {0}")]
    LoreNotFound(String),

    #[error("无效的输入: {0}")]
    InvalidInput(String),

    #[error("AI 服务错误: {0}")]
    AIService(String),

    #[error("文件格式不支持: {0}")]
    UnsupportedFormat(String),

    #[error("超出预算限制: {0}")]
    BudgetExceeded(String),

    #[error("导入失败: {0}")]
    ImportFailed(String),
}

/// 结果类型别名
pub type AkashaResult<T> = Result<T, AkashaError>;
