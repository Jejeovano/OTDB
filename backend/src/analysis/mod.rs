pub mod bloat;
pub mod explain;
pub mod optimizer;
pub mod redundancy;

use serde::{Deserialize, Serialize};

use crate::{
    core::schema::EngineKind,
    db::{repo_analysis::AnalysisRepo, repo_connections::ConnectionRepo},
    drivers::{CapabilityNotice, DriverRegistry},
    error::AppError,
    security::crypto::CredentialVault,
};

use self::{
    bloat::{StorageBloatAnalyzer, TableHealthMetric},
    redundancy::RedundancyAnalyzer,
};

#[derive(Debug, Clone, Deserialize)]
pub struct RunAnalysisRequest {
    #[serde(default)]
    pub database_name: Option<String>,
    #[serde(default)]
    pub include_sample_data_check: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisFinding {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub schema: String,
    pub table: String,
    pub object_name: Option<String>,
    pub title: String,
    pub description: String,
    pub recommendation: String,
    pub suggested_sql: Option<String>,
    pub lock_risk: String,
    pub estimated_savings_bytes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisSummary {
    pub total_tables: usize,
    pub total_indexes: usize,
    pub total_data_bytes: i64,
    pub total_index_bytes: i64,
    pub critical_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub index_health_score: i64,
    pub storage_health_score: i64,
    pub schema_health_score: i64,
    pub capability_notices: Vec<CapabilityNotice>,
    pub table_metrics: Vec<TableHealthMetric>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisReportPayload {
    pub id: String,
    pub connection_id: String,
    pub engine: EngineKind,
    pub database_name: String,
    pub health_score: i64,
    pub summary: AnalysisSummary,
    pub findings: Vec<AnalysisFinding>,
    pub created_at: String,
}

#[derive(Clone)]
pub struct DatabaseAnalysisService {
    connections: ConnectionRepo,
    drivers: DriverRegistry,
    repo: AnalysisRepo,
}

impl DatabaseAnalysisService {
    pub fn new(connections: ConnectionRepo, drivers: DriverRegistry, repo: AnalysisRepo) -> Self {
        Self {
            connections,
            drivers,
            repo,
        }
    }

    pub async fn run_analysis(
        &self,
        profile_id: &str,
        vault: CredentialVault,
        connection_id: &str,
        req: &RunAnalysisRequest,
    ) -> Result<AnalysisReportPayload, AppError> {
        let mut resolved = self
            .connections
            .with_vault(vault)
            .get_resolved_for_profile(profile_id, connection_id)
            .await?;

        if let Some(db) = req
            .database_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            resolved.database_name = Some(db.trim().to_string());
        }

        let connected = self.drivers.connect(&resolved).await?;
        let schema = connected.driver.introspect_schema(connection_id).await?;
        let telemetry = connected.driver.collect_analysis_telemetry(&schema).await?;

        let mut findings = RedundancyAnalyzer::analyze(schema.engine, &schema, &telemetry);
        let (table_metrics, bloat_findings) =
            StorageBloatAnalyzer::analyze(schema.engine, &schema, &telemetry);
        findings.extend(bloat_findings);

        if req.include_sample_data_check {
            let sample_findings = RedundancyAnalyzer::sample_duplicate_rows(
                &*connected.driver,
                schema.engine,
                &schema,
            )
            .await;
            findings.extend(sample_findings);

            let fk_val_findings = RedundancyAnalyzer::sample_fk_denormalized_values(
                &*connected.driver,
                schema.engine,
                &schema,
            )
            .await;
            findings.extend(fk_val_findings);
        } else {
            findings.extend(RedundancyAnalyzer::fk_candidate_findings(
                schema.engine,
                &schema,
            ));
        }

        let critical_count = findings.iter().filter(|f| f.severity == "critical").count();
        let warning_count = findings.iter().filter(|f| f.severity == "warning").count();
        let info_count = findings.iter().filter(|f| f.severity == "info").count();

        let index_penalties = findings
            .iter()
            .filter(|f| {
                matches!(
                    f.category.as_str(),
                    "duplicate_index" | "prefix_index" | "unused_index" | "missing_fk_index"
                )
            })
            .map(|f| if f.severity == "critical" { 12 } else { 5 })
            .sum::<i64>();
        let storage_penalties = findings
            .iter()
            .filter(|f| matches!(f.category.as_str(), "bloat" | "stale_stats"))
            .map(|f| if f.severity == "critical" { 15 } else { 6 })
            .sum::<i64>();
        let schema_penalties = findings
            .iter()
            .filter(|f| {
                matches!(
                    f.category.as_str(),
                    "keyless_table"
                        | "schema_redundancy"
                        | "data_redundancy"
                        | "denormalized_fk_value"
                )
            })
            .map(|f| if f.severity == "warning" { 8 } else { 3 })
            .sum::<i64>();

        let index_health_score = (100 - index_penalties).clamp(0, 100);
        let storage_health_score = (100 - storage_penalties).clamp(0, 100);
        let schema_health_score = (100 - schema_penalties).clamp(0, 100);
        let health_score =
            ((index_health_score + storage_health_score + schema_health_score) / 3).clamp(0, 100);

        let total_tables: usize = schema.namespaces.iter().map(|n| n.tables.len()).sum();
        let total_indexes: usize = schema
            .namespaces
            .iter()
            .flat_map(|n| n.tables.iter())
            .map(|t| t.indexes.len())
            .sum();
        let total_data_bytes: i64 = table_metrics.iter().filter_map(|m| m.data_bytes).sum();
        let total_index_bytes: i64 = table_metrics.iter().filter_map(|m| m.index_bytes).sum();

        let summary = AnalysisSummary {
            total_tables,
            total_indexes,
            total_data_bytes,
            total_index_bytes,
            critical_count,
            warning_count,
            info_count,
            index_health_score,
            storage_health_score,
            schema_health_score,
            capability_notices: telemetry.notices,
            table_metrics,
        };

        let summary_val = serde_json::to_value(&summary)
            .map_err(|e| AppError::Internal(format!("summary serialization failed: {e}")))?;
        let findings_val = serde_json::to_value(&findings)
            .map_err(|e| AppError::Internal(format!("findings serialization failed: {e}")))?;

        let saved = self
            .repo
            .save_report(
                profile_id,
                connection_id,
                Some(&schema.database_name),
                health_score,
                &summary_val,
                &findings_val,
            )
            .await?;

        Ok(AnalysisReportPayload {
            id: saved.id,
            connection_id: saved.connection_id,
            engine: schema.engine,
            database_name: schema.database_name,
            health_score: saved.health_score,
            summary,
            findings,
            created_at: saved.created_at,
        })
    }
}
