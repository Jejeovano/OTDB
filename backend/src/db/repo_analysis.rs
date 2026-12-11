use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct AnalysisReportRow {
    pub id: String,
    pub profile_id: Option<String>,
    pub connection_id: String,
    pub database_name: Option<String>,
    pub health_score: i64,
    pub summary_json: String,
    pub findings_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisReportSummaryItem {
    pub id: String,
    pub connection_id: String,
    pub database_name: Option<String>,
    pub health_score: i64,
    pub summary: serde_json::Value,
    pub findings_count: usize,
    pub created_at: String,
}

#[derive(Clone)]
pub struct AnalysisRepo {
    pool: SqlitePool,
}

impl AnalysisRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn save_report(
        &self,
        profile_id: &str,
        connection_id: &str,
        database_name: Option<&str>,
        health_score: i64,
        summary_json: &serde_json::Value,
        findings_json: &serde_json::Value,
    ) -> Result<AnalysisReportRow, AppError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let summary_str = serde_json::to_string(summary_json)
            .map_err(|e| AppError::Internal(format!("failed to serialize summary_json: {e}")))?;
        let findings_str = serde_json::to_string(findings_json)
            .map_err(|e| AppError::Internal(format!("failed to serialize findings_json: {e}")))?;

        sqlx::query(
            "INSERT INTO analysis_reports
                (id, profile_id, connection_id, database_name, health_score, summary_json, findings_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(&id)
        .bind(profile_id)
        .bind(connection_id)
        .bind(database_name)
        .bind(health_score)
        .bind(&summary_str)
        .bind(&findings_str)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(AnalysisReportRow {
            id,
            profile_id: Some(profile_id.to_string()),
            connection_id: connection_id.to_string(),
            database_name: database_name.map(ToString::to_string),
            health_score,
            summary_json: summary_str,
            findings_json: findings_str,
            created_at: now,
        })
    }

    pub async fn list_reports_for_profile(
        &self,
        profile_id: &str,
        connection_id: &str,
        limit: i64,
    ) -> Result<Vec<AnalysisReportSummaryItem>, AppError> {
        let rows: Vec<AnalysisReportRow> = sqlx::query_as(
            "SELECT id, profile_id, connection_id, database_name, health_score, summary_json, findings_json, created_at
             FROM analysis_reports
             WHERE profile_id = ?1 AND connection_id = ?2
             ORDER BY created_at DESC
             LIMIT ?3",
        )
        .bind(profile_id)
        .bind(connection_id)
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let summary: serde_json::Value =
                    serde_json::from_str(&r.summary_json).unwrap_or(serde_json::Value::Null);
                let findings_count =
                    serde_json::from_str::<Vec<serde_json::Value>>(&r.findings_json)
                        .map(|v| v.len())
                        .unwrap_or(0);
                AnalysisReportSummaryItem {
                    id: r.id,
                    connection_id: r.connection_id,
                    database_name: r.database_name,
                    health_score: r.health_score,
                    summary,
                    findings_count,
                    created_at: r.created_at,
                }
            })
            .collect())
    }

    pub async fn get_report_for_profile(
        &self,
        profile_id: &str,
        connection_id: &str,
        report_id: &str,
    ) -> Result<AnalysisReportRow, AppError> {
        sqlx::query_as::<_, AnalysisReportRow>(
            "SELECT id, profile_id, connection_id, database_name, health_score, summary_json, findings_json, created_at
             FROM analysis_reports
             WHERE id = ?1 AND profile_id = ?2 AND connection_id = ?3",
        )
        .bind(report_id)
        .bind(profile_id)
        .bind(connection_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("analysis report '{report_id}' not found")))
    }

    pub async fn delete_report_for_profile(
        &self,
        profile_id: &str,
        connection_id: &str,
        report_id: &str,
    ) -> Result<(), AppError> {
        let res = sqlx::query(
            "DELETE FROM analysis_reports
             WHERE id = ?1 AND profile_id = ?2 AND connection_id = ?3",
        )
        .bind(report_id)
        .bind(profile_id)
        .bind(connection_id)
        .execute(&self.pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!(
                "analysis report '{report_id}' not found"
            )));
        }
        Ok(())
    }
}
