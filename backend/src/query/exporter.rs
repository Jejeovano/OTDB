use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::{core::value::CanonicalRow, drivers::QueryColumnMeta, error::AppError};

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Json,
}

pub struct ResultExporter;

impl ResultExporter {
    pub fn to_csv_bytes(
        columns: &[QueryColumnMeta],
        rows: &[CanonicalRow],
    ) -> Result<Vec<u8>, AppError> {
        let mut wtr = csv::Writer::from_writer(Vec::new());
        let headers: Vec<&str> = columns.iter().map(|c| c.name.as_str()).collect();
        wtr.write_record(&headers)
            .map_err(|e| AppError::Internal(format!("CSV header write failed: {e}")))?;

        for row in rows {
            let record: Vec<String> = row.values.iter().map(|v| v.to_display_string()).collect();
            wtr.write_record(&record)
                .map_err(|e| AppError::Internal(format!("CSV row write failed: {e}")))?;
        }

        wtr.into_inner()
            .map_err(|e| AppError::Internal(format!("CSV flush failed: {e}")))
    }

    pub fn to_json_bytes(
        columns: &[QueryColumnMeta],
        rows: &[CanonicalRow],
    ) -> Result<Vec<u8>, AppError> {
        let col_names: Vec<String> = columns.iter().map(|c| c.name.clone()).collect();
        let records: Vec<JsonValue> = rows.iter().map(|r| r.to_json_object(&col_names)).collect();
        serde_json::to_vec_pretty(&records)
            .map_err(|e| AppError::Internal(format!("JSON export serialization failed: {e}")))
    }
}
