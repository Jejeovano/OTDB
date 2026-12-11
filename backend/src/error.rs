use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

/// Unified application error type serialized as RFC-7807 style JSON responses.
#[derive(Debug, thiserror::Error)]
#[allow(dead_code)]
pub enum AppError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("resource not found: {0}")]
    NotFound(String),

    #[error("read-only connection violation: {0}")]
    ReadOnlyViolation(String),

    #[error("destructive SQL confirmation required: {message}")]
    ConfirmationRequired {
        message: String,
        reasons: Vec<String>,
    },

    #[error("cryptographic operation failed: {0}")]
    Crypto(String),

    #[error("SSH tunnel error: {0}")]
    SshTunnel(String),

    #[error("database driver error: {0}")]
    Driver(String),

    #[error("metadata database error: {0}")]
    MetadataDb(#[from] sqlx::Error),

    #[error("application vault is locked: {0}")]
    Locked(String),

    #[error("authentication failed: {0}")]
    Unauthorized(String),

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("recovery code required: {0}")]
    RecoveryCodeRequired(String),

    #[error("too many requests: {0}")]
    TooManyRequests(String),

    #[error("internal error: {0}")]
    Internal(String),
}

#[derive(Serialize)]
struct ProblemBody<'a> {
    code: &'a str,
    title: &'a str,
    detail: String,
    status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasons: Option<Vec<String>>,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, title) = match &self {
            AppError::Config(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "config_error",
                "Server Configuration Error",
            ),
            AppError::Validation(_) => (
                StatusCode::BAD_REQUEST,
                "validation_error",
                "Invalid Request",
            ),
            AppError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found", "Resource Not Found"),
            AppError::ReadOnlyViolation(_) => (
                StatusCode::FORBIDDEN,
                "read_only_violation",
                "Read-Only Connection Guard",
            ),
            AppError::ConfirmationRequired { .. } => (
                StatusCode::CONFLICT,
                "confirmation_required",
                "Destructive SQL Confirmation Required",
            ),
            AppError::Crypto(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "crypto_error",
                "Credential Vault Error",
            ),
            AppError::SshTunnel(_) => (
                StatusCode::BAD_GATEWAY,
                "ssh_tunnel_error",
                "SSH Tunnel Failure",
            ),
            AppError::Driver(_) => (
                StatusCode::BAD_GATEWAY,
                "database_driver_error",
                "Database Connection or Query Error",
            ),
            AppError::MetadataDb(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "metadata_db_error",
                "Internal Metadata Store Error",
            ),
            AppError::Locked(_) => (
                StatusCode::LOCKED,
                "vault_locked",
                "Application Vault Locked",
            ),
            AppError::Unauthorized(_) => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Authentication Failed",
            ),
            AppError::Forbidden(_) => (StatusCode::FORBIDDEN, "forbidden", "Access Forbidden"),
            AppError::RecoveryCodeRequired(_) => (
                StatusCode::FORBIDDEN,
                "recovery_code_required",
                "Recovery Code Required",
            ),
            AppError::TooManyRequests(_) => (
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "Too Many Requests",
            ),
            AppError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Internal Server Error",
            ),
        };

        let reasons = match &self {
            AppError::ConfirmationRequired { reasons, .. } => Some(reasons.clone()),
            _ => None,
        };

        let body = ProblemBody {
            code,
            title,
            detail: self.to_string(),
            status: status.as_u16(),
            reasons,
        };

        (status, Json(body)).into_response()
    }
}
