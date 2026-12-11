CREATE TABLE IF NOT EXISTS analysis_reports (
    id TEXT PRIMARY KEY,
    profile_id TEXT,
    connection_id TEXT NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
    database_name TEXT,
    health_score INTEGER NOT NULL,
    summary_json TEXT NOT NULL,
    findings_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_analysis_reports_conn
    ON analysis_reports(connection_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_analysis_reports_profile_id
    ON analysis_reports(profile_id);
