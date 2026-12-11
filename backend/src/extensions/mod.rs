use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::{core::value::CanonicalValue, error::AppError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub event_type: String,
    pub actor: String,
    pub resource_type: String,
    pub resource_id: Option<String>,
    pub details: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyDecision {
    pub allowed: bool,
    pub reason: Option<String>,
}

/// Open-Core hook invoked per projected row during migration/copy pipelines.
/// Out-of-tree Pro crates can implement PII masking, redaction, or custom enrichment.
#[async_trait]
#[allow(dead_code)]
pub trait RowInterceptor: Send + Sync {
    async fn intercept_row(
        &self,
        _table: &str,
        _columns: &[String],
        _row: &mut [CanonicalValue],
    ) -> Result<(), AppError> {
        Ok(())
    }
}

/// Open-Core authentication extension point for external SSO/OIDC/SAML providers.
#[async_trait]
#[allow(dead_code)]
pub trait AuthProvider: Send + Sync {
    async fn authenticate_header(
        &self,
        _auth_header: Option<&str>,
    ) -> Result<Option<String>, AppError> {
        Ok(Some("local_operator".to_string()))
    }
}

/// Open-Core policy hook for RBAC or dual-approval enforcement on sensitive actions.
#[async_trait]
#[allow(dead_code)]
pub trait PolicyHook: Send + Sync {
    async fn check_action(
        &self,
        _actor: &str,
        _action: &str,
        _resource_id: Option<&str>,
    ) -> Result<PolicyDecision, AppError> {
        Ok(PolicyDecision {
            allowed: true,
            reason: None,
        })
    }
}

/// Open-Core audit event sink.
#[async_trait]
pub trait AuditSink: Send + Sync {
    async fn record(&self, event: AuditEvent) -> Result<(), AppError>;
}

pub struct NoopRowInterceptor;
#[async_trait]
impl RowInterceptor for NoopRowInterceptor {}

pub struct LocalAuthProvider;
#[async_trait]
impl AuthProvider for LocalAuthProvider {}

pub struct AllowAllPolicyHook;
#[async_trait]
impl PolicyHook for AllowAllPolicyHook {}

pub struct SqliteAuditSink {
    pool: SqlitePool,
}

impl SqliteAuditSink {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AuditSink for SqliteAuditSink {
    async fn record(&self, event: AuditEvent) -> Result<(), AppError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let details_json =
            serde_json::to_string(&event.details).unwrap_or_else(|_| "{}".to_string());
        sqlx::query(
            r#"
            INSERT INTO audit_events (id, event_type, actor, resource_type, resource_id, details_json, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
        )
        .bind(&id)
        .bind(&event.event_type)
        .bind(&event.actor)
        .bind(&event.resource_type)
        .bind(&event.resource_id)
        .bind(&details_json)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[derive(Clone)]
#[allow(dead_code)]
pub struct ExtensionRegistry {
    pub row_interceptor: Arc<dyn RowInterceptor>,
    pub auth_provider: Arc<dyn AuthProvider>,
    pub policy_hook: Arc<dyn PolicyHook>,
    pub audit_sink: Arc<dyn AuditSink>,
}

impl ExtensionRegistry {
    pub fn community_default(meta_pool: SqlitePool) -> Self {
        Self {
            row_interceptor: Arc::new(NoopRowInterceptor),
            auth_provider: Arc::new(LocalAuthProvider),
            policy_hook: Arc::new(AllowAllPolicyHook),
            audit_sink: Arc::new(SqliteAuditSink::new(meta_pool)),
        }
    }

    pub async fn emit_audit(
        &self,
        event_type: &str,
        resource_type: &str,
        resource_id: Option<&str>,
        details: JsonValue,
    ) {
        let ev = AuditEvent {
            event_type: event_type.to_string(),
            actor: "local_operator".to_string(),
            resource_type: resource_type.to_string(),
            resource_id: resource_id.map(str::to_string),
            details,
        };
        if let Err(err) = self.audit_sink.record(ev).await {
            tracing::warn!(error = %err, "Failed to persist audit event");
        }
    }
}
