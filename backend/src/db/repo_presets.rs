use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::{core::schema::EngineKind, error::AppError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeMappingRule {
    pub source_family: String,
    pub target_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingPreset {
    pub id: String,
    pub name: String,
    pub source_engine: EngineKind,
    pub target_engine: EngineKind,
    pub is_builtin: bool,
    pub rules: Vec<TypeMappingRule>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreatePresetRequest {
    pub name: String,
    pub source_engine: EngineKind,
    pub target_engine: EngineKind,
    pub rules: Vec<TypeMappingRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdatePresetRequest {
    pub name: Option<String>,
    pub rules: Option<Vec<TypeMappingRule>>,
}

#[derive(FromRow)]
struct PresetRow {
    id: String,
    name: String,
    source_engine: String,
    target_engine: String,
    is_builtin: bool,
    rules_json: String,
    created_at: String,
    updated_at: String,
}

impl TryFrom<PresetRow> for MappingPreset {
    type Error = AppError;

    fn try_from(row: PresetRow) -> Result<Self, Self::Error> {
        let rules: Vec<TypeMappingRule> = serde_json::from_str(&row.rules_json)
            .map_err(|e| AppError::Internal(format!("invalid preset rules_json: {e}")))?;
        Ok(Self {
            id: row.id,
            name: row.name,
            source_engine: EngineKind::parse(&row.source_engine)?,
            target_engine: EngineKind::parse(&row.target_engine)?,
            is_builtin: row.is_builtin,
            rules,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

#[derive(Clone)]
pub struct PresetRepo {
    pool: SqlitePool,
}

impl PresetRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list_for_profile(&self, profile_id: &str) -> Result<Vec<MappingPreset>, AppError> {
        let rows = sqlx::query_as::<_, PresetRow>(
            "SELECT id, name, source_engine, target_engine, is_builtin, rules_json, created_at, updated_at
             FROM mapping_presets
             WHERE is_builtin = 1 OR profile_id = ?1
             ORDER BY is_builtin DESC, name ASC",
        )
        .bind(profile_id)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(MappingPreset::try_from).collect()
    }

    pub async fn get(&self, id: &str) -> Result<MappingPreset, AppError> {
        let row = sqlx::query_as::<_, PresetRow>(
            "SELECT id, name, source_engine, target_engine, is_builtin, rules_json, created_at, updated_at
             FROM mapping_presets WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("mapping preset '{id}' not found")))?;

        MappingPreset::try_from(row)
    }

    pub async fn get_for_profile(
        &self,
        profile_id: &str,
        id: &str,
    ) -> Result<MappingPreset, AppError> {
        let row = sqlx::query_as::<_, PresetRow>(
            "SELECT id, name, source_engine, target_engine, is_builtin, rules_json, created_at, updated_at
             FROM mapping_presets
             WHERE id = ?1 AND (is_builtin = 1 OR profile_id = ?2)",
        )
        .bind(id)
        .bind(profile_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("mapping preset '{id}' not found")))?;

        MappingPreset::try_from(row)
    }

    pub async fn create_for_profile(
        &self,
        profile_id: &str,
        req: CreatePresetRequest,
    ) -> Result<MappingPreset, AppError> {
        if req.name.trim().is_empty() {
            return Err(AppError::Validation("preset name cannot be empty".into()));
        }
        let id = Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let rules_json = serde_json::to_string(&req.rules)
            .map_err(|e| AppError::Internal(format!("failed to serialize preset rules: {e}")))?;

        sqlx::query(
            "INSERT INTO mapping_presets (id, profile_id, name, source_engine, target_engine, is_builtin, rules_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8)",
        )
        .bind(&id)
        .bind(profile_id)
        .bind(req.name.trim())
        .bind(req.source_engine.as_str())
        .bind(req.target_engine.as_str())
        .bind(&rules_json)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_for_profile(profile_id, &id).await
    }

    pub async fn update_for_profile(
        &self,
        profile_id: &str,
        id: &str,
        req: UpdatePresetRequest,
    ) -> Result<MappingPreset, AppError> {
        let existing = self.get_for_profile(profile_id, id).await?;
        if existing.is_builtin {
            return Err(AppError::Validation(
                "built-in mapping presets cannot be modified; create a custom preset instead"
                    .into(),
            ));
        }

        let name = req
            .name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or(existing.name);
        let rules = req.rules.unwrap_or(existing.rules);
        let rules_json = serde_json::to_string(&rules)
            .map_err(|e| AppError::Internal(format!("failed to serialize preset rules: {e}")))?;
        let now = chrono::Utc::now().to_rfc3339();

        sqlx::query(
            "UPDATE mapping_presets SET name = ?1, rules_json = ?2, updated_at = ?3
             WHERE id = ?4 AND profile_id = ?5 AND is_builtin = 0",
        )
        .bind(&name)
        .bind(&rules_json)
        .bind(&now)
        .bind(id)
        .bind(profile_id)
        .execute(&self.pool)
        .await?;

        self.get_for_profile(profile_id, id).await
    }

    pub async fn delete_for_profile(&self, profile_id: &str, id: &str) -> Result<(), AppError> {
        let existing = self.get_for_profile(profile_id, id).await?;
        if existing.is_builtin {
            return Err(AppError::Validation(
                "built-in mapping presets cannot be deleted".into(),
            ));
        }
        sqlx::query(
            "DELETE FROM mapping_presets WHERE id = ?1 AND profile_id = ?2 AND is_builtin = 0",
        )
        .bind(id)
        .bind(profile_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::meta::init_meta_pool;

    #[tokio::test]
    async fn preset_scoping_isolates_profiles_and_preserves_builtins() {
        let tmp =
            std::env::temp_dir().join(format!("otdb_presets_test_{}.db", uuid::Uuid::new_v4()));
        let pool = init_meta_pool(&tmp).await.unwrap();
        let repo = PresetRepo::new(pool);

        let created = repo
            .create_for_profile(
                "profile-a",
                CreatePresetRequest {
                    name: "Custom A".into(),
                    source_engine: EngineKind::Mysql,
                    target_engine: EngineKind::Postgres,
                    rules: vec![],
                },
            )
            .await
            .unwrap();

        let list_a = repo.list_for_profile("profile-a").await.unwrap();
        let list_b = repo.list_for_profile("profile-b").await.unwrap();
        assert!(list_a.iter().any(|p| p.id == created.id));
        assert!(!list_b.iter().any(|p| p.id == created.id));
        assert!(list_b.iter().any(|p| p.is_builtin));

        assert!(repo
            .get_for_profile("profile-b", &created.id)
            .await
            .is_err());
        assert!(repo
            .delete_for_profile("profile-b", &created.id)
            .await
            .is_err());
        repo.delete_for_profile("profile-a", &created.id)
            .await
            .unwrap();

        let _ = std::fs::remove_file(&tmp);
    }
}
