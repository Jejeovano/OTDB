export type EngineKind = "postgres" | "mysql" | "mariadb" | "sqlite";

export interface ConnectionPublic {
  id: string;
  name: string;
  engine: EngineKind;
  host: string | null;
  port: number | null;
  database_name: string | null;
  sqlite_path: string | null;
  username: string | null;
  has_password: boolean;
  ssl_mode: string;
  ssl_ca_pem: string | null;
  ssl_client_cert_pem: string | null;
  has_ssl_client_key: boolean;
  ssh_enabled: boolean;
  ssh_host: string | null;
  ssh_port: number | null;
  ssh_username: string | null;
  ssh_auth_kind: string | null;
  has_ssh_password: boolean;
  has_ssh_private_key: boolean;
  has_ssh_passphrase: boolean;
  ssh_host_key_sha256: string | null;
  is_read_only: boolean;
  color_tag: string | null;
  timezone: string | null;
  sort_order: number;
  tested_in_session: boolean;
  created_at: string;
  updated_at: string;
}

export interface ConnectionFormPayload {
  name: string;
  engine: EngineKind;
  host?: string | null;
  port?: number | null;
  database_name?: string | null;
  sqlite_path?: string | null;
  username?: string | null;
  password?: string | null;
  clear_password?: boolean;
  ssl_mode: string;
  ssl_ca_pem?: string | null;
  ssl_client_cert_pem?: string | null;
  ssl_client_key_pem?: string | null;
  clear_ssl_client_key?: boolean;
  ssh_enabled: boolean;
  ssh_host?: string | null;
  ssh_port?: number | null;
  ssh_username?: string | null;
  ssh_auth_kind?: string | null;
  ssh_password?: string | null;
  clear_ssh_password?: boolean;
  ssh_private_key?: string | null;
  clear_ssh_private_key?: boolean;
  ssh_passphrase?: string | null;
  clear_ssh_passphrase?: boolean;
  clear_ssh_host_key?: boolean;
  is_read_only: boolean;
  color_tag?: string | null;
  timezone?: string | null;
}

export interface ConnectionTestResult {
  ok: boolean;
  server_version: string;
  latency_ms: number;
  is_read_only: boolean;
}

export interface ConnectionDisconnectAlert {
  id: string;
  connection_id: string;
  connection_name: string;
  engine: string;
  host: string | null;
  error: string;
  detected_at: string;
}

export interface CreateDatabasePayload {
  name: string;
}

export interface CreateDatabaseResult {
  database_name: string;
}

export interface DatabaseActionResult {
  database_name: string;
  affected_count: number;
  message: string;
}

export interface TableActionPayload {
  database?: string | null;
  schema?: string | null;
  table: string;
}

export interface RenameTablePayload extends TableActionPayload {
  new_name: string;
}

export interface SetAutoIncrementPayload extends TableActionPayload {
  column?: string | null;
  next_value: number;
}

export interface TableActionResult {
  table: string;
  message: string;
}

export interface NormalizedSchema {
  connection_id: string;
  engine: EngineKind;
  server_version: string;
  database_name: string;
  available_databases: string[];
  default_charset: string | null;
  default_collation: string | null;
  namespaces: SchemaNamespace[];
}

export interface ViewDef {
  schema: string;
  name: string;
  definition_sql: string;
}

export interface RoutineDef {
  schema: string;
  name: string;
  routine_type: string;
  definition_sql: string;
}

export interface TriggerDef {
  schema: string;
  name: string;
  table_name: string;
  definition_sql: string;
}

export interface EventDef {
  schema: string;
  name: string;
  definition_sql: string;
}

export interface SchemaNamespace {
  name: string;
  tables: NormalizedTable[];
  sequences: SequenceDef[];
  views?: ViewDef[];
  routines?: RoutineDef[];
  triggers?: TriggerDef[];
  events?: EventDef[];
}

export interface NormalizedTable {
  schema: string;
  name: string;
  columns: NormalizedColumn[];
  primary_key: PrimaryKeyDef | null;
  foreign_keys: ForeignKeyDef[];
  indexes: IndexDef[];
  row_count_estimate: number | null;
  size_bytes: number | null;
  auto_increment_value?: number | null;
  charset: string | null;
  collation: string | null;
}

export interface NormalizedColumn {
  name: string;
  ordinal_position: number;
  native_type: string;
  data_type_family: string;
  is_nullable: boolean;
  is_unsigned: boolean;
  is_auto_increment: boolean;
  max_length: number | null;
  numeric_precision: number | null;
  numeric_scale: number | null;
  charset: string | null;
  collation: string | null;
  default_expr: string | null;
}

export interface PrimaryKeyDef {
  name: string | null;
  columns: string[];
}

export interface ForeignKeyDef {
  name: string;
  columns: string[];
  referenced_schema: string;
  referenced_table: string;
  referenced_columns: string[];
  on_delete: string | null;
  on_update: string | null;
}

export interface IndexDef {
  name: string;
  columns: string[];
  is_unique: boolean;
  is_primary: boolean;
  index_type: string | null;
}

export interface SequenceDef {
  schema: string;
  name: string;
  data_type: string | null;
  current_value: number | null;
  owned_by_table: string | null;
  owned_by_column: string | null;
}

export interface ApiProblem {
  code: string;
  title: string;
  detail: string;
  status: number;
  reasons?: string[];
}

export interface QueryColumnMeta {
  name: string;
  type_name: string;
}

export interface SqlClassification {
  statement_count: number;
  is_mutating: boolean;
  is_destructive: boolean;
  destructive_reasons: string[];
  is_single_select_without_limit: boolean;
}

export interface ExecuteQueryPayload {
  connection_id: string;
  sql: string;
  limit?: number;
  confirm_destructive?: boolean;
  database_name?: string | null;
}

export interface QueryExecuteResponse {
  columns: QueryColumnMeta[];
  rows: unknown[][];
  rows_affected: number;
  truncated: boolean;
  duration_ms: number;
  classification: SqlClassification;
}

export type DmlOperation =
  | {
      op: "update";
      primary_key: Record<string, unknown>;
      updates: Record<string, unknown>;
    }
  | {
      op: "insert";
      values: Record<string, unknown>;
    }
  | {
      op: "delete";
      primary_key: Record<string, unknown>;
    };

export interface PreviewDmlPayload {
  connection_id: string;
  schema?: string | null;
  table: string;
  operations: DmlOperation[];
}

export interface PreviewDmlResponse {
  statements: string[];
  combined_sql: string;
  statement_count: number;
}

export interface CommitDmlPayload extends PreviewDmlPayload {
  database_name?: string | null;
  confirm_destructive?: boolean;
}

export interface SavedSnippet {
  id: string;
  connection_id: string | null;
  title: string;
  sql_text: string;
  tags_json: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateSnippetPayload {
  connection_id?: string | null;
  title: string;
  sql_text: string;
  tags?: string[];
}

export interface QueryHistoryEntry {
  id: string;
  connection_id: string;
  database_name: string | null;
  sql_text: string;
  duration_ms: number;
  row_count: number | null;
  status: string;
  error_message: string | null;
  executed_at: string;
}

export type MagicSearchMode =
  | "any_word"
  | "all_words"
  | "exact_phrase"
  | "exact_match"
  | "regex";

export interface MagicSearchTableTarget {
  schema?: string | null;
  table: string;
  columns: string[];
}

export interface MagicSearchPayload {
  connection_id: string;
  database_name?: string | null;
  query: string;
  mode: MagicSearchMode;
  case_sensitive: boolean;
  fast_mode?: boolean;
  tables: MagicSearchTableTarget[];
  max_rows_per_table?: number;
}

export interface MagicSearchTableResult {
  schema: string;
  table: string;
  match_count: number;
  generated_sql: string;
  error: string | null;
}

export interface MagicSearchResponse {
  query: string;
  mode: MagicSearchMode;
  fast_mode: boolean;
  total_matches: number;
  tables_searched: number;
  tables_matched: number;
  duration_ms: number;
  results: MagicSearchTableResult[];
}

// ============================================================================
// Milestone 3: Migration Planner, Presets, Copy, Schema Diff & Jobs
// ============================================================================

export type ValueTransform =
  | "trim"
  | "lower"
  | "upper"
  | "zero_date_to_null"
  | "strip_nul_bytes"
  | "empty_to_null";

export type SplitStrategy =
  | { mode: "delimiter"; delimiter: string }
  | { mode: "char_slice"; ranges: { start: number; end: number | null }[] }
  | { mode: "regex_capture"; pattern: string };

export interface SplitOutputColumn {
  name: string;
  target_type: string;
  is_nullable: boolean;
}

export interface ColumnSplitRule {
  source_column: string;
  strategy: SplitStrategy;
  outputs: SplitOutputColumn[];
  keep_source_column: boolean;
}

export interface ColumnMergeRule {
  source_columns: string[];
  target_column: string;
  target_type: string;
  is_nullable: boolean;
  separator: string;
  skip_null_or_empty: boolean;
  keep_source_columns: boolean;
}

export interface TransferOptions {
  use_transaction: boolean;
  commit_every_rows: number | null;
  disable_foreign_keys: boolean;
  defer_constraints: boolean;
  transaction_check: boolean;
}

export interface TableMigrationSpec {
  table_name: string;
  target_table_name?: string | null;
  included_columns: string[];
  where_clause?: string | null;
  id_min?: number | null;
  id_max?: number | null;
  updated_at_column?: string | null;
  transaction_check?: boolean | null;
  column_renames: Record<string, string>;
  column_type_overrides: Record<string, string>;
  column_transforms: Record<string, ValueTransform[]>;
  split_rules: ColumnSplitRule[];
  merge_rules: ColumnMergeRule[];
  target_charset?: string | null;
  target_collation?: string | null;
}

export interface MigrationPlanRequest {
  source_connection_id: string;
  target_connection_id: string;
  source_database?: string | null;
  target_database?: string | null;
  preset_id?: string | null;
  target_schema?: string | null;
  target_charset?: string | null;
  target_collation?: string | null;
  batch_size: number;
  drop_existing: boolean;
  transfer_options: TransferOptions;
  tables: TableMigrationSpec[];
}

export type MappingTier = "builtin" | "preset" | "column_override";

export interface PlannedColumnInfo {
  source_column: string;
  target_column: string;
  source_type: string;
  target_type: string;
  tier: MappingTier;
  is_split_output: boolean;
  is_merge_output?: boolean;
  warning: string | null;
}

export interface PlannedTableInfo {
  source_table: string;
  target_table: string;
  has_primary_key: boolean;
  pk_columns: string[];
  row_count_estimate: number | null;
  pre_data_ddl: string;
  post_data_ddl: string[];
  columns: PlannedColumnInfo[];
  warnings: string[];
}

export interface MigrationPlanResponse {
  source_engine: EngineKind;
  target_engine: EngineKind;
  ordered_tables: string[];
  cyclic_groups: string[][];
  pre_data_script: string;
  post_data_script: string;
  warnings: string[];
  tables: PlannedTableInfo[];
}

export interface TypeMappingRule {
  source_family: string;
  target_type: string;
}

export interface MappingPreset {
  id: string;
  name: string;
  source_engine: EngineKind;
  target_engine: EngineKind;
  is_builtin: boolean;
  rules: TypeMappingRule[];
  created_at: string;
  updated_at: string;
}

export type CopyMode = "schema_and_data" | "schema_only" | "data_only";
export type CopyConflictPolicy =
  | "fail_if_exists"
  | "drop_and_recreate"
  | "truncate_and_load";

export interface CopyJobConfig {
  source_connection_id: string;
  target_connection_id: string;
  source_database?: string | null;
  target_database?: string | null;
  target_schema?: string | null;
  mode: CopyMode;
  conflict_policy: CopyConflictPolicy;
  tables: string[];
  transaction_check_tables?: string[];
  batch_size: number;
  include_views: boolean;
  include_procedures: boolean;
  include_functions: boolean;
  include_triggers: boolean;
  include_events: boolean;
  transfer_options: TransferOptions;
}

export type DiffKind =
  | "missing_in_target"
  | "extra_in_target"
  | "modified"
  | "matched";

export interface ColumnDiffItem {
  column_name: string;
  kind: DiffKind;
  source_type: string | null;
  target_type: string | null;
  details: string | null;
}

export interface TableDiffItem {
  table_name: string;
  kind: DiffKind;
  column_diffs: ColumnDiffItem[];
  sync_ddl: string[];
}

export interface SchemaDiffReport {
  source_engine: EngineKind;
  target_engine: EngineKind;
  tables: TableDiffItem[];
  full_sync_script: string;
}

export type JobType = "migration" | "copy" | "backup" | "restore" | "recheck";
export type JobStatus =
  | "queued"
  | "running"
  | "paused_error"
  | "completed"
  | "failed"
  | "cancelled";
export type CheckpointStatus =
  | "pending"
  | "copying"
  | "verifying"
  | "completed"
  | "failed";

export interface FailedJobItem {
  phase: string;
  target: string;
  attempts: number;
  error: string;
  raw_query: string;
}

export interface JobRecord {
  id: string;
  job_type: JobType;
  status: JobStatus;
  source_connection_id: string | null;
  target_connection_id: string | null;
  source_connection_name?: string | null;
  source_database?: string | null;
  target_connection_name?: string | null;
  target_database?: string | null;
  table_count?: number | null;
  config: Record<string, unknown>;
  summary: Record<string, unknown> | null;
  started_at: string | null;
  finished_at: string | null;
  error_message: string | null;
  created_at: string;
}

export interface JobCheckpointRecord {
  job_id: string;
  table_name: string;
  status: CheckpointStatus;
  last_pk_json: unknown;
  rows_processed: number;
  rows_total_estimate: number | null;
  verification_json: unknown;
  updated_at: string;
}

export interface JobLogRecord {
  id: number;
  job_id: string;
  level: string;
  phase: string;
  table_name: string | null;
  message: string;
  meta_json: unknown;
  created_at: string;
}

export interface JobDetailResponse {
  job: JobRecord;
  checkpoints: JobCheckpointRecord[];
  logs: JobLogRecord[];
}

export type JobSseEvent =
  | {
      event: "status";
      job_id: string;
      status: JobStatus;
      error_message: string | null;
    }
  | {
      event: "progress";
      job_id: string;
      table_name: string;
      status: CheckpointStatus;
      rows_processed: number;
      rows_total_estimate: number | null;
      rows_per_sec: number;
      eta_seconds: number | null;
    }
  | ({ event: "log" } & JobLogRecord);

export interface VaultProfileSummary {
  id: string;
  username: string;
  is_enabled: boolean;
  frontend_timeout_secs: number;
  backend_timeout_secs: number;
  max_attempts: number;
  failed_attempts: number;
  pause_on_active_jobs: boolean;
  created_at: string;
  updated_at: string;
}

export interface LockStatusResponse {
  needs_setup: boolean;
  is_locked: boolean;
  secret_key_configured: boolean;
  bypass_starter_lock: boolean;
  profiles: VaultProfileSummary[];
  active_profile: VaultProfileSummary | null;
}

export interface CreateProfilePayload {
  username: string;
  pin: string;
  is_enabled?: boolean;
  frontend_timeout_secs?: number;
  backend_timeout_secs?: number;
  max_attempts?: number;
  pause_on_active_jobs?: boolean;
  recovery_code?: string;
}

export type UnlockOutcome =
  | { outcome: "unlocked"; profile: VaultProfileSummary }
  | { outcome: "wrong_pin"; remaining_attempts: number; cooldown_ms: number }
  | { outcome: "wiped"; profile_id: string; username: string };

export interface LockSettingsPayload {
  current_pin?: string;
  is_enabled: boolean;
  frontend_timeout_secs: number;
  backend_timeout_secs: number;
  max_attempts: number;
  pause_on_active_jobs: boolean;
}

export interface ChangePinPayload {
  current_pin: string;
  new_pin: string;
}

export interface VaultPreviewConnection {
  name: string;
  engine: EngineKind;
  host: string | null;
  database_name: string | null;
  already_exists: boolean;
}

export interface PreviewVaultResponse {
  exported_at: string;
  profile_username: string;
  total_count: number;
  connections: VaultPreviewConnection[];
}

export type VaultConflictMode = "skip" | "overwrite" | "copy";

export interface RestoreVaultResponse {
  imported_count: number;
  skipped_count: number;
  updated_count: number;
}

export interface CapabilityNotice {
  capability: string;
  available: boolean;
  message: string;
}

export interface TableHealthMetric {
  schema: string;
  table: string;
  row_count_estimate: number | null;
  data_bytes: number | null;
  index_bytes: number | null;
  total_bytes: number | null;
  dead_or_free_bytes: number | null;
  bloat_pct: number | null;
  index_to_data_ratio: number | null;
  seq_scans: number | null;
  idx_scans: number | null;
  last_analyzed_at: string | null;
  health_score: number;
}

export interface AnalysisFinding {
  id: string;
  category: string;
  severity: "critical" | "warning" | "info" | string;
  schema: string;
  table: string;
  object_name: string | null;
  title: string;
  description: string;
  recommendation: string;
  suggested_sql: string | null;
  lock_risk: "none" | "low" | "high" | string;
  estimated_savings_bytes: number | null;
}

export interface AnalysisSummary {
  total_tables: number;
  total_indexes: number;
  total_data_bytes: number;
  total_index_bytes: number;
  critical_count: number;
  warning_count: number;
  info_count: number;
  index_health_score: number;
  storage_health_score: number;
  schema_health_score: number;
  capability_notices: CapabilityNotice[];
  table_metrics: TableHealthMetric[];
}

export interface AnalysisReport {
  id: string;
  connection_id: string;
  engine: EngineKind;
  database_name: string;
  health_score: number;
  summary: AnalysisSummary;
  findings: AnalysisFinding[];
  created_at: string;
}

export interface AnalysisReportSummaryItem {
  id: string;
  connection_id: string;
  database_name: string | null;
  health_score: number;
  summary: AnalysisSummary;
  findings_count: number;
  created_at: string;
}

export interface ExplainNode {
  operation: string;
  relation: string | null;
  startup_cost: number | null;
  total_cost: number | null;
  plan_rows: number | null;
  actual_time_ms: number | null;
  actual_rows: number | null;
  detail: string | null;
  children: ExplainNode[];
}

export interface ExplainResponse {
  engine: EngineKind;
  analyzed: boolean;
  rolled_back: boolean;
  explain_sql: string;
  nodes: ExplainNode[];
  warnings: string[];
  raw_output: string;
}

export interface OptimizeResponse {
  executed: boolean;
  sql: string;
  lock_risk: string;
  duration_ms: number;
  message: string;
}

export type RecheckLevel = "count" | "checksum";

export interface RecheckJobRequest {
  migration_job_id?: string | null;
  source_connection_id?: string | null;
  target_connection_id?: string | null;
  source_database?: string | null;
  target_database?: string | null;
  tables?: string[];
  level: RecheckLevel;
  chunk_size?: number;
}

export interface ColumnValueDiff {
  column: string;
  source_value: unknown;
  target_value: unknown;
}

export interface MismatchedRowDiff {
  pk: Record<string, unknown>;
  reason: string;
  column_diffs: ColumnValueDiff[];
}

export interface TableRecheckResult {
  source_table: string;
  target_table: string;
  level: RecheckLevel;
  source_count: number;
  target_count: number;
  count_match: boolean;
  checksum_match: boolean | null;
  chunks_checked: number;
  mismatched_chunks: number;
  mismatched_rows_total: number;
  sample_diffs: MismatchedRowDiff[];
  passed: boolean;
  note?: string | null;
}

export interface RecheckReport {
  migration_job_id: string | null;
  level: RecheckLevel;
  all_passed: boolean;
  tables_checked: number;
  tables_passed: number;
  tables_failed: number;
  duration_ms: number;
  tables: TableRecheckResult[];
}

export type BackupFormat = "sql_gz" | "otdb_tar_gz";
export type BackupMode = "full" | "schema_only" | "data_only";

export interface ManifestTableEntry {
  schema: string | null;
  name: string;
  columns: string[];
  pk_columns: string[];
  row_count: number;
  data_file: string | null;
  data_sha256: string | null;
}

export interface BackupManifest {
  version: number;
  engine: string;
  database_name: string;
  format: BackupFormat;
  mode: BackupMode;
  created_at: string;
  tables: ManifestTableEntry[];
  files: Array<{ path: string; size_bytes: number; sha256_hex: string }>;
}

export interface BackupArchiveRecord {
  id: string;
  schedule_id: string | null;
  job_id: string | null;
  connection_id: string | null;
  engine: string;
  database_name: string;
  format: BackupFormat;
  mode: BackupMode;
  file_name: string;
  file_path: string;
  size_bytes: number;
  sha256_hex: string;
  manifest: BackupManifest;
  created_at: string;
}

export interface BackupScheduleRecord {
  id: string;
  name: string;
  connection_id: string;
  database_name: string;
  cron_expr: string;
  retention_count: number;
  config_json: {
    format?: BackupFormat;
    mode?: BackupMode;
    tables?: string[];
  };
  webhook_url: string | null;
  has_webhook_secret: boolean;
  enabled: boolean;
  last_run_at: string | null;
  next_run_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface BackupSchedulePayload {
  name: string;
  connection_id: string;
  database_name: string;
  cron_expr: string;
  retention_count: number;
  config_json: {
    format: BackupFormat;
    mode: BackupMode;
    tables?: string[];
  };
  webhook_url?: string | null;
  webhook_secret?: string | null;
  clear_webhook_secret?: boolean;
  enabled: boolean;
}
