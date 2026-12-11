use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::{error::AppError, security::crypto::CredentialVault};

const MAX_HISTORY_PER_CONNECTION: i64 = 500;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SavedSnippet {
    pub id: String,
    pub connection_id: Option<String>,
    pub title: String,
    pub sql_text: String,
    pub tags_json: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSnippetInput {
    pub connection_id: Option<String>,
    pub title: String,
    pub sql_text: String,
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct QueryHistoryEntry {
    pub id: String,
    pub connection_id: String,
    pub database_name: Option<String>,
    pub sql_text: String,
    pub duration_ms: i64,
    pub row_count: Option<i64>,
    pub status: String,
    pub error_message: Option<String>,
    pub executed_at: String,
}

pub struct RecordHistoryInput<'a> {
    pub connection_id: &'a str,
    pub database_name: Option<&'a str>,
    pub sql_text: &'a str,
    pub duration_ms: i64,
    pub row_count: Option<i64>,
    pub status: &'a str,
    pub error_message: Option<&'a str>,
}

#[derive(Clone)]
pub struct QueryWorkspaceRepo {
    pool: SqlitePool,
}

impl QueryWorkspaceRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list_snippets_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        connection_id: Option<&str>,
    ) -> Result<Vec<SavedSnippet>, AppError> {
        let mut rows = if let Some(conn_id) = connection_id {
            sqlx::query_as::<_, SavedSnippet>(
                "SELECT id, connection_id, title, sql_text, tags_json, created_at, updated_at
                 FROM saved_snippets
                 WHERE profile_id = ?1 AND (connection_id IS NULL OR connection_id = ?2)
                 ORDER BY updated_at DESC",
            )
            .bind(profile_id)
            .bind(conn_id)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query_as::<_, SavedSnippet>(
                "SELECT id, connection_id, title, sql_text, tags_json, created_at, updated_at
                 FROM saved_snippets
                 WHERE profile_id = ?1
                 ORDER BY updated_at DESC",
            )
            .bind(profile_id)
            .fetch_all(&self.pool)
            .await?
        };
        for row in &mut rows {
            row.title = vault.decrypt_string_b64(&row.title)?;
            row.sql_text = vault.decrypt_string_b64(&row.sql_text)?;
            if let Some(tags) = row.tags_json.as_deref() {
                row.tags_json = Some(vault.decrypt_string_b64(tags)?);
            }
        }
        Ok(rows)
    }

    pub async fn create_snippet_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        input: CreateSnippetInput,
    ) -> Result<SavedSnippet, AppError> {
        if input.title.trim().is_empty() {
            return Err(AppError::Validation("Snippet title cannot be empty".into()));
        }
        if input.sql_text.trim().is_empty() {
            return Err(AppError::Validation("Snippet SQL cannot be empty".into()));
        }

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let tags_json = input
            .tags
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| AppError::Internal(format!("serialize tags: {e}")))?;

        let enc_title = vault.encrypt_string_b64(input.title.trim())?;
        let enc_sql = vault.encrypt_string_b64(&input.sql_text)?;
        let enc_tags = tags_json
            .as_deref()
            .map(|t| vault.encrypt_string_b64(t))
            .transpose()?;

        sqlx::query(
            "INSERT INTO saved_snippets (id, profile_id, connection_id, title, sql_text, tags_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(profile_id)
        .bind(&input.connection_id)
        .bind(&enc_title)
        .bind(&enc_sql)
        .bind(&enc_tags)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(SavedSnippet {
            id,
            connection_id: input.connection_id,
            title: input.title.trim().to_string(),
            sql_text: input.sql_text,
            tags_json,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub async fn delete_snippet_for_profile(
        &self,
        profile_id: &str,
        id: &str,
    ) -> Result<(), AppError> {
        let res = sqlx::query("DELETE FROM saved_snippets WHERE id = ? AND profile_id = ?")
            .bind(id)
            .bind(profile_id)
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!("Snippet {id} not found")));
        }
        Ok(())
    }

    pub async fn record_history_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        input: RecordHistoryInput<'_>,
    ) -> Result<(), AppError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let enc_db = input
            .database_name
            .map(|d| vault.encrypt_string_b64(d))
            .transpose()?;
        let enc_sql = vault.encrypt_string_b64(input.sql_text)?;
        let enc_err = input
            .error_message
            .map(|e| vault.encrypt_string_b64(e))
            .transpose()?;

        sqlx::query(
            "INSERT INTO query_history
             (id, profile_id, connection_id, database_name, sql_text, duration_ms, row_count, status, error_message, executed_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(profile_id)
        .bind(input.connection_id)
        .bind(&enc_db)
        .bind(&enc_sql)
        .bind(input.duration_ms)
        .bind(input.row_count)
        .bind(input.status)
        .bind(&enc_err)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        // Bounded retention per connection within profile
        sqlx::query(
            "DELETE FROM query_history
             WHERE profile_id = ? AND connection_id = ?
               AND id NOT IN (
                 SELECT id FROM query_history
                 WHERE profile_id = ? AND connection_id = ?
                 ORDER BY executed_at DESC
                 LIMIT ?
               )",
        )
        .bind(profile_id)
        .bind(input.connection_id)
        .bind(profile_id)
        .bind(input.connection_id)
        .bind(MAX_HISTORY_PER_CONNECTION)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn list_history_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        connection_id: Option<&str>,
        limit: i64,
    ) -> Result<Vec<QueryHistoryEntry>, AppError> {
        let clamped = limit.clamp(1, 200);
        let mut rows = if let Some(conn_id) = connection_id {
            sqlx::query_as::<_, QueryHistoryEntry>(
                "SELECT id, connection_id, database_name, sql_text, duration_ms, row_count, status, error_message, executed_at
                 FROM query_history
                 WHERE profile_id = ?1 AND connection_id = ?2
                 ORDER BY executed_at DESC
                 LIMIT ?3",
            )
            .bind(profile_id)
            .bind(conn_id)
            .bind(clamped)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query_as::<_, QueryHistoryEntry>(
                "SELECT id, connection_id, database_name, sql_text, duration_ms, row_count, status, error_message, executed_at
                 FROM query_history
                 WHERE profile_id = ?1
                 ORDER BY executed_at DESC
                 LIMIT ?2",
            )
            .bind(profile_id)
            .bind(clamped)
            .fetch_all(&self.pool)
            .await?
        };
        for row in &mut rows {
            if let Some(db) = row.database_name.as_deref() {
                row.database_name = Some(vault.decrypt_string_b64(db)?);
            }
            row.sql_text = vault.decrypt_string_b64(&row.sql_text)?;
            if let Some(err) = row.error_message.as_deref() {
                row.error_message = Some(vault.decrypt_string_b64(err)?);
            }
        }
        Ok(rows)
    }

    pub async fn clear_history_for_profile(
        &self,
        profile_id: &str,
        connection_id: Option<&str>,
    ) -> Result<u64, AppError> {
        let res = if let Some(conn_id) = connection_id {
            sqlx::query("DELETE FROM query_history WHERE profile_id = ?1 AND connection_id = ?2")
                .bind(profile_id)
                .bind(conn_id)
                .execute(&self.pool)
                .await?
        } else {
            sqlx::query("DELETE FROM query_history WHERE profile_id = ?1")
                .bind(profile_id)
                .execute(&self.pool)
                .await?
        };
        Ok(res.rows_affected())
    }
}
