use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{
    core::{
        identifiers::quote_qualified,
        schema::{EngineKind, NormalizedSchema},
    },
    drivers::{AnalysisTelemetry, TableTelemetry},
};

use super::AnalysisFinding;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableHealthMetric {
    pub schema: String,
    pub table: String,
    pub row_count_estimate: Option<i64>,
    pub data_bytes: Option<i64>,
    pub index_bytes: Option<i64>,
    pub total_bytes: Option<i64>,
    pub dead_or_free_bytes: Option<i64>,
    pub bloat_pct: Option<f64>,
    pub index_to_data_ratio: Option<f64>,
    pub seq_scans: Option<i64>,
    pub idx_scans: Option<i64>,
    pub last_analyzed_at: Option<String>,
    pub health_score: i64,
}

pub struct StorageBloatAnalyzer;

impl StorageBloatAnalyzer {
    pub fn analyze(
        engine: EngineKind,
        schema: &NormalizedSchema,
        telemetry: &AnalysisTelemetry,
    ) -> (Vec<TableHealthMetric>, Vec<AnalysisFinding>) {
        let mut metrics = Vec::new();
        let mut findings = Vec::new();
        let mut seq_id = 0usize;
        let mut next_id = |prefix: &str| {
            seq_id += 1;
            format!("{prefix}-{seq_id}")
        };

        let stats_map: HashMap<(String, String), &TableTelemetry> = telemetry
            .tables
            .iter()
            .map(|t| {
                (
                    (t.schema.to_ascii_lowercase(), t.table.to_ascii_lowercase()),
                    t,
                )
            })
            .collect();

        for ns in &schema.namespaces {
            for table in &ns.tables {
                let stat = stats_map
                    .get(&(
                        ns.name.to_ascii_lowercase(),
                        table.name.to_ascii_lowercase(),
                    ))
                    .copied();

                let data_bytes = stat.and_then(|s| s.data_bytes).or(table.size_bytes);
                let index_bytes = stat.and_then(|s| s.index_bytes);
                let total_bytes = stat.and_then(|s| s.total_bytes).or(data_bytes);
                let dead_or_free = stat.and_then(|s| s.dead_tuples_or_free_bytes);
                let live_rows = stat
                    .and_then(|s| s.live_tuples_or_rows)
                    .or(table.row_count_estimate);
                let last_analyzed_at = stat.and_then(|s| s.last_analyzed_at.clone());
                let qualified = quote_qualified(engine, Some(&ns.name), &table.name);

                let bloat_pct = match engine {
                    EngineKind::Postgres => {
                        if let (Some(dead), Some(live)) = (dead_or_free, live_rows) {
                            let denom = (dead + live).max(1) as f64;
                            Some(((dead as f64 / denom) * 1000.0).round() / 10.0)
                        } else {
                            None
                        }
                    }
                    EngineKind::Mysql | EngineKind::Mariadb => {
                        if let (Some(free), Some(total)) = (dead_or_free, total_bytes) {
                            if total > 0 {
                                Some(((free as f64 / total as f64) * 1000.0).round() / 10.0)
                            } else {
                                Some(0.0)
                            }
                        } else {
                            None
                        }
                    }
                    EngineKind::Sqlite => None,
                };

                let index_to_data_ratio = match (index_bytes, data_bytes) {
                    (Some(idx), Some(data)) if data > 0 => {
                        Some(((idx as f64 / data as f64) * 100.0).round() / 100.0)
                    }
                    _ => None,
                };

                let mut table_score = 100i64;
                if table.primary_key.is_none() {
                    table_score -= 15;
                }

                if let Some(pct) = bloat_pct {
                    if pct >= 20.0 {
                        table_score -= 20;
                        let sql = match engine {
                            EngineKind::Postgres => format!("VACUUM ANALYZE {qualified};"),
                            EngineKind::Mysql | EngineKind::Mariadb => {
                                format!("OPTIMIZE TABLE {qualified};")
                            }
                            EngineKind::Sqlite => "VACUUM;".into(),
                        };
                        findings.push(AnalysisFinding {
                            id: next_id("bloat"),
                            category: "bloat".into(),
                            severity: if pct >= 40.0 { "critical" } else { "warning" }.into(),
                            schema: ns.name.clone(),
                            table: table.name.clone(),
                            object_name: None,
                            title: format!(
                                "High fragmentation/bloat ({pct:.1}%) on '{}'",
                                table.name
                            ),
                            description: format!(
                                "Table '{}' shows {pct:.1}% dead tuples or free-space fragmentation.",
                                table.name
                            ),
                            recommendation: "Run non-blocking maintenance to reclaim space and refresh planner statistics.".into(),
                            suggested_sql: Some(sql),
                            lock_risk: if engine == EngineKind::Postgres {
                                "none".into()
                            } else {
                                "high".into()
                            },
                            estimated_savings_bytes: if engine == EngineKind::Postgres {
                                None
                            } else {
                                dead_or_free
                            },
                        });
                    }
                }

                if last_analyzed_at.is_none() && live_rows.unwrap_or(0) > 1000 {
                    table_score -= 10;
                    let analyze_sql = match engine {
                        EngineKind::Postgres => format!("ANALYZE {qualified};"),
                        EngineKind::Mysql | EngineKind::Mariadb => {
                            format!("ANALYZE TABLE {qualified};")
                        }
                        EngineKind::Sqlite => format!("ANALYZE {};", table.name),
                    };
                    findings.push(AnalysisFinding {
                        id: next_id("stale-stats"),
                        category: "stale_stats".into(),
                        severity: "info".into(),
                        schema: ns.name.clone(),
                        table: table.name.clone(),
                        object_name: None,
                        title: format!("Missing/stale planner statistics on '{}'", table.name),
                        description: "No recent ANALYZE timestamp found; query planner may pick suboptimal join or scan plans.".into(),
                        recommendation: "Run ANALYZE to refresh table histograms and cardinality estimates.".into(),
                        suggested_sql: Some(analyze_sql),
                        lock_risk: "none".into(),
                        estimated_savings_bytes: None,
                    });
                }

                if let (Some(ratio), Some(idx_b)) = (index_to_data_ratio, index_bytes) {
                    if ratio > 2.0 && idx_b > 1_048_576 {
                        table_score -= 10;
                        findings.push(AnalysisFinding {
                            id: next_id("idx-heavy"),
                            category: "bloat".into(),
                            severity: "info".into(),
                            schema: ns.name.clone(),
                            table: table.name.clone(),
                            object_name: None,
                            title: format!(
                                "Index size exceeds 2x data size on '{}' ({ratio:.2}x)",
                                table.name
                            ),
                            description: "Total index footprint is more than double the table heap/data size.".into(),
                            recommendation: "Audit Redundancy findings for duplicate or unused indexes.".into(),
                            suggested_sql: None,
                            lock_risk: "none".into(),
                            estimated_savings_bytes: None,
                        });
                    }
                }

                metrics.push(TableHealthMetric {
                    schema: ns.name.clone(),
                    table: table.name.clone(),
                    row_count_estimate: live_rows,
                    data_bytes,
                    index_bytes,
                    total_bytes,
                    dead_or_free_bytes: dead_or_free,
                    bloat_pct,
                    index_to_data_ratio,
                    seq_scans: stat.and_then(|s| s.seq_scans),
                    idx_scans: stat.and_then(|s| s.idx_scans),
                    last_analyzed_at,
                    health_score: table_score.clamp(0, 100),
                });
            }
        }

        if engine == EngineKind::Sqlite {
            if let (Some(free), Some(total)) = (
                telemetry.database_freelist_bytes,
                telemetry.database_total_bytes,
            ) {
                if total > 0 && (free as f64 / total as f64) >= 0.20 {
                    let pct = ((free as f64 / total as f64) * 1000.0).round() / 10.0;
                    findings.push(AnalysisFinding {
                        id: next_id("sqlite-free"),
                        category: "bloat".into(),
                        severity: "warning".into(),
                        schema: "main".into(),
                        table: "sqlite_database".into(),
                        object_name: None,
                        title: format!("SQLite database has {pct:.1}% freelist pages"),
                        description: format!(
                            "{free} bytes of {total} total bytes are unused freelist pages."
                        ),
                        recommendation: "Run VACUUM to compact the SQLite database file.".into(),
                        suggested_sql: Some("VACUUM;".into()),
                        lock_risk: "high".into(),
                        estimated_savings_bytes: Some(free),
                    });
                }
            }
        }

        (metrics, findings)
    }
}
