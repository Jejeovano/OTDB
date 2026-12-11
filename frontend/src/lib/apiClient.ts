import type {
  AnalysisReport,
  AnalysisReportSummaryItem,
  ApiProblem,
  BackupArchiveRecord,
  BackupManifest,
  BackupSchedulePayload,
  BackupScheduleRecord,
  CommitDmlPayload,
  ConnectionDisconnectAlert,
  ConnectionFormPayload,
  ConnectionPublic,
  ConnectionTestResult,
  CopyJobConfig,
  CreateDatabasePayload,
  CreateDatabaseResult,
  CreateSnippetPayload,
  DatabaseActionResult,
  ExecuteQueryPayload,
  ExplainResponse,
  JobDetailResponse,
  JobRecord,
  MagicSearchPayload,
  MagicSearchResponse,
  MappingPreset,
  MigrationPlanRequest,
  MigrationPlanResponse,
  NormalizedSchema,
  OptimizeResponse,
  PreviewDmlPayload,
  PreviewDmlResponse,
  QueryExecuteResponse,
  QueryHistoryEntry,
  RenameTablePayload,
  SavedSnippet,
  SchemaDiffReport,
  SetAutoIncrementPayload,
  TableActionPayload,
  TableActionResult,
  ChangePinPayload,
  CreateProfilePayload,
  LockSettingsPayload,
  LockStatusResponse,
  PreviewVaultResponse,
  RestoreVaultResponse,
  UnlockOutcome,
  VaultConflictMode,
  VaultProfileSummary,
} from "../types/api";

export class ApiError extends Error {
  public readonly status: number;
  public readonly code: string;
  public readonly reasons: string[];

  constructor(problem: ApiProblem) {
    super(problem.detail);
    this.status = problem.status;
    this.code = problem.code;
    this.reasons = problem.reasons ?? [];
  }
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    credentials: "include",
    headers: {
      "Content-Type": "application/json",
      ...init?.headers,
    },
    ...init,
  });

  if (!res.ok) {
    if (res.status === 423) {
      window.dispatchEvent(new CustomEvent("otdb:backend-locked"));
    }
    let problem: ApiProblem;
    try {
      problem = (await res.json()) as ApiProblem;
    } catch {
      problem = {
        code: "http_error",
        title: res.statusText || "Request Failed",
        detail: `HTTP ${res.status}`,
        status: res.status,
      };
    }
    throw new ApiError(problem);
  }

  if (res.status === 204) {
    return undefined as T;
  }
  return (await res.json()) as T;
}

export const api = {
  health: () =>
    request<{ status: string; service: string; version: string }>("/api/health"),

  listConnections: () => request<ConnectionPublic[]>("/api/connections"),

  listTestedConnections: () =>
    request<ConnectionPublic[]>("/api/connections?tested_only=true"),

  createConnection: (payload: ConnectionFormPayload) =>
    request<ConnectionPublic>("/api/connections", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  updateConnection: (id: string, payload: ConnectionFormPayload) =>
    request<ConnectionPublic>(`/api/connections/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(payload),
    }),

  deleteConnection: (id: string) =>
    request<void>(`/api/connections/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  testConnection: (id: string) =>
    request<ConnectionTestResult>(
      `/api/connections/${encodeURIComponent(id)}/test`,
      { method: "POST" }
    ),

  disconnectConnection: (id: string) =>
    request<void>(`/api/connections/${encodeURIComponent(id)}/disconnect`, {
      method: "POST",
    }),

  reorderConnections: (orderedIds: string[]) =>
    request<void>("/api/connections/reorder", {
      method: "PUT",
      body: JSON.stringify({ ordered_ids: orderedIds }),
    }),

  listConnectionAlerts: () =>
    request<ConnectionDisconnectAlert[]>("/api/connections/alerts"),

  dismissConnectionAlert: (alertId: string) =>
    request<void>(
      `/api/connections/alerts/${encodeURIComponent(alertId)}/dismiss`,
      { method: "POST" }
    ),

  dismissAllConnectionAlerts: () =>
    request<void>("/api/connections/alerts/dismiss-all", {
      method: "POST",
    }),

  getSchema: (id: string, database?: string | null) => {
    const qs = database ? `?database=${encodeURIComponent(database)}` : "";
    return request<NormalizedSchema>(
      `/api/connections/${encodeURIComponent(id)}/schema${qs}`
    );
  },

  createDatabase: (id: string, payload: CreateDatabasePayload) =>
    request<CreateDatabaseResult>(
      `/api/connections/${encodeURIComponent(id)}/databases`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    ),

  dropDatabase: (id: string, db: string) =>
    request<DatabaseActionResult>(
      `/api/connections/${encodeURIComponent(id)}/databases/${encodeURIComponent(db)}`,
      { method: "DELETE" }
    ),

  truncateDatabase: (id: string, db: string) =>
    request<DatabaseActionResult>(
      `/api/connections/${encodeURIComponent(id)}/databases/${encodeURIComponent(db)}/truncate`,
      { method: "POST" }
    ),

  emptyDatabase: (id: string, db: string) =>
    request<DatabaseActionResult>(
      `/api/connections/${encodeURIComponent(id)}/databases/${encodeURIComponent(db)}/empty`,
      { method: "POST" }
    ),

  truncateTable: (id: string, payload: TableActionPayload) =>
    request<TableActionResult>(
      `/api/connections/${encodeURIComponent(id)}/tables/truncate`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    ),

  dropTable: (id: string, payload: TableActionPayload) =>
    request<TableActionResult>(
      `/api/connections/${encodeURIComponent(id)}/tables/drop`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    ),

  renameTable: (id: string, payload: RenameTablePayload) =>
    request<TableActionResult>(
      `/api/connections/${encodeURIComponent(id)}/tables/rename`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    ),

  setTableAutoIncrement: (id: string, payload: SetAutoIncrementPayload) =>
    request<TableActionResult>(
      `/api/connections/${encodeURIComponent(id)}/tables/auto-increment`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    ),

  executeQuery: (payload: ExecuteQueryPayload) =>
    request<QueryExecuteResponse>("/api/query/execute", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  exportQuery: async (payload: {
    connection_id: string;
    sql: string;
    format: "csv" | "json";
    limit?: number;
  }): Promise<Blob> => {
    const res = await fetch("/api/query/export", {
      method: "POST",
      credentials: "include",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    if (!res.ok) {
      let problem: ApiProblem;
      try {
        problem = (await res.json()) as ApiProblem;
      } catch {
        problem = {
          code: "export_error",
          title: res.statusText || "Export Failed",
          detail: `HTTP ${res.status}`,
          status: res.status,
        };
      }
      throw new ApiError(problem);
    }
    return await res.blob();
  },

  previewDml: (payload: PreviewDmlPayload) =>
    request<PreviewDmlResponse>("/api/grid/preview-dml", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  commitDml: (payload: CommitDmlPayload) =>
    request<QueryExecuteResponse>("/api/grid/commit-dml", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  listSnippets: (connectionId?: string) =>
    request<SavedSnippet[]>(
      connectionId
        ? `/api/snippets?connection_id=${encodeURIComponent(connectionId)}`
        : "/api/snippets"
    ),

  createSnippet: (payload: CreateSnippetPayload) =>
    request<SavedSnippet>("/api/snippets", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  deleteSnippet: (id: string) =>
    request<void>(`/api/snippets/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  listQueryHistory: (connectionId?: string, limit = 50) => {
    const params = new URLSearchParams({ limit: String(limit) });
    if (connectionId) params.set("connection_id", connectionId);
    return request<QueryHistoryEntry[]>(`/api/query/history?${params.toString()}`);
  },

  magicSearch: (payload: MagicSearchPayload) =>
    request<MagicSearchResponse>("/api/query/magic-search", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  buildMigrationPlan: (payload: MigrationPlanRequest) =>
    request<MigrationPlanResponse>("/api/migrations/plan", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  listPresets: () => request<MappingPreset[]>("/api/presets"),

  computeSchemaDiff: (payload: {
    source_connection_id: string;
    target_connection_id: string;
    source_database?: string | null;
    target_database?: string | null;
    tables?: string[];
  }) =>
    request<SchemaDiffReport>("/api/schema/diff", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  listJobs: (limit = 50) =>
    request<JobRecord[]>(`/api/jobs?limit=${limit}`),

  startMigrationJob: (payload: MigrationPlanRequest) =>
    request<JobRecord>("/api/jobs", {
      method: "POST",
      body: JSON.stringify({ job_type: "migration", ...payload }),
    }),

  startCopyJob: (payload: CopyJobConfig) =>
    request<JobRecord>("/api/jobs", {
      method: "POST",
      body: JSON.stringify({ job_type: "copy", ...payload }),
    }),

  getJobDetail: (id: string) =>
    request<JobDetailResponse>(`/api/jobs/${encodeURIComponent(id)}`),

  resumeJob: (id: string) =>
    request<JobRecord>(`/api/jobs/${encodeURIComponent(id)}/resume`, {
      method: "POST",
    }),

  retryJob: (id: string) =>
    request<JobRecord>(`/api/jobs/${encodeURIComponent(id)}/retry`, {
      method: "POST",
    }),

  pauseJob: (id: string) =>
    request<JobRecord>(`/api/jobs/${encodeURIComponent(id)}/pause`, {
      method: "POST",
    }),

  cancelJob: (id: string) =>
    request<JobRecord>(`/api/jobs/${encodeURIComponent(id)}/cancel`, {
      method: "POST",
    }),

  clearJobsHistory: () =>
    request<{ deleted_count: number }>("/api/jobs", {
      method: "DELETE",
    }),

  clearQueryHistory: (connectionId?: string) =>
    request<{ deleted_count: number }>(
      connectionId
        ? `/api/query/history?connection_id=${encodeURIComponent(connectionId)}`
        : "/api/query/history",
      { method: "DELETE" }
    ),

  lockStatus: () => request<LockStatusResponse>("/api/lock/status"),

  listProfiles: () => request<VaultProfileSummary[]>("/api/lock/profiles"),

  createProfile: (payload: CreateProfilePayload) =>
    request<{ profile: VaultProfileSummary }>("/api/lock/profiles", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  unlockProfile: (profile_id: string, pin: string) =>
    request<UnlockOutcome>("/api/lock/unlock", {
      method: "POST",
      body: JSON.stringify({ profile_id, pin }),
    }),

  lockNow: () =>
    request<void>("/api/lock/lock", {
      method: "POST",
    }),

  updateLockSettings: (payload: LockSettingsPayload) =>
    request<VaultProfileSummary>("/api/lock/settings", {
      method: "PUT",
      body: JSON.stringify(payload),
    }),

  changePin: (payload: ChangePinPayload) =>
    request<void>("/api/lock/change-pin", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  forgotWipeProfile: (
    profile_id: string,
    confirm_text: string,
    recovery_code?: string
  ) =>
    request<{ wiped_profile_id: string; wiped_username: string }>(
      "/api/lock/forgot-wipe",
      {
        method: "POST",
        body: JSON.stringify({
          profile_id,
          confirm_text,
          ...(recovery_code ? { recovery_code } : {}),
        }),
      }
    ),

  exportConnectionsVault: async (
    pin: string,
    backup_passphrase: string
  ): Promise<Blob> => {
    const res = await fetch("/api/connections/vault/export", {
      method: "POST",
      credentials: "include",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ pin, backup_passphrase }),
    });
    if (!res.ok) {
      if (res.status === 423) {
        window.dispatchEvent(new CustomEvent("otdb:backend-locked"));
      }
      let problem: ApiProblem;
      try {
        problem = (await res.json()) as ApiProblem;
      } catch {
        problem = {
          code: "vault_export_error",
          title: res.statusText || "Vault Export Failed",
          detail: `HTTP ${res.status}`,
          status: res.status,
        };
      }
      throw new ApiError(problem);
    }
    return await res.blob();
  },

  previewConnectionsVault: (backup_passphrase: string, file_base64: string) =>
    request<PreviewVaultResponse>("/api/connections/vault/preview", {
      method: "POST",
      body: JSON.stringify({ backup_passphrase, file_base64 }),
    }),

  restoreConnectionsVault: (
    backup_passphrase: string,
    file_base64: string,
    conflict_mode: VaultConflictMode
  ) =>
    request<RestoreVaultResponse>("/api/connections/vault/restore", {
      method: "POST",
      body: JSON.stringify({ backup_passphrase, file_base64, conflict_mode }),
    }),

  analyzeConnection: (
    connectionId: string,
    payload?: { database_name?: string; include_sample_data_check?: boolean }
  ) =>
    request<AnalysisReport>(`/api/connections/${connectionId}/analyze`, {
      method: "POST",
      body: JSON.stringify(payload ?? {}),
    }),

  listAnalysisReports: (connectionId: string, limit = 25) =>
    request<AnalysisReportSummaryItem[]>(
      `/api/connections/${connectionId}/analysis-reports?limit=${limit}`
    ),

  getAnalysisReport: (connectionId: string, reportId: string) =>
    request<AnalysisReport>(
      `/api/connections/${connectionId}/analysis-reports/${reportId}`
    ),

  deleteAnalysisReport: (connectionId: string, reportId: string) =>
    request<void>(
      `/api/connections/${connectionId}/analysis-reports/${reportId}`,
      { method: "DELETE" }
    ),

  explainQuery: (payload: {
    connection_id: string;
    database_name?: string;
    sql: string;
    analyze?: boolean;
    confirm_destructive?: boolean;
  }) =>
    request<ExplainResponse>("/api/analysis/explain", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  runOptimizationAction: (payload: {
    connection_id: string;
    database_name?: string;
    sql: string;
    confirm_destructive?: boolean;
  }) =>
    request<OptimizeResponse>("/api/analysis/optimize", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  startRecheckJob: (payload: {
    migration_job_id?: string | null;
    source_connection_id?: string | null;
    target_connection_id?: string | null;
    source_database?: string | null;
    target_database?: string | null;
    tables?: string[];
    level: "count" | "checksum";
    chunk_size?: number;
  }) =>
    request<JobRecord>("/api/jobs", {
      method: "POST",
      body: JSON.stringify({ job_type: "recheck", ...payload }),
    }),

  startBackupJob: (payload: {
    connection_id: string;
    database_name?: string | null;
    format: "sql_gz" | "otdb_tar_gz";
    mode: "full" | "schema_only" | "data_only";
    tables?: string[];
  }) =>
    request<JobRecord>("/api/jobs", {
      method: "POST",
      body: JSON.stringify({ job_type: "backup", ...payload }),
    }),

  startRestoreJob: (payload: {
    archive_id: string;
    target_connection_id: string;
    target_database?: string | null;
    create_database?: boolean;
    mode?: "full" | "schema_only" | "data_only" | null;
    tables?: string[];
  }) =>
    request<JobRecord>("/api/jobs", {
      method: "POST",
      body: JSON.stringify({ job_type: "restore", ...payload }),
    }),

  listSchedules: () => request<BackupScheduleRecord[]>("/api/schedules"),

  createSchedule: (payload: BackupSchedulePayload) =>
    request<BackupScheduleRecord>("/api/schedules", {
      method: "POST",
      body: JSON.stringify(payload),
    }),

  updateSchedule: (id: string, payload: BackupSchedulePayload) =>
    request<BackupScheduleRecord>(`/api/schedules/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(payload),
    }),

  deleteSchedule: (id: string) =>
    request<void>(`/api/schedules/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  listBackups: () => request<BackupArchiveRecord[]>("/api/backups"),

  getBackupManifest: (id: string) =>
    request<BackupManifest>(`/api/backups/${encodeURIComponent(id)}/manifest`),

  deleteBackup: (id: string) =>
    request<void>(`/api/backups/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  downloadBackup: async (id: string): Promise<Blob> => {
    const res = await fetch(`/api/backups/${encodeURIComponent(id)}/download`, {
      method: "GET",
      credentials: "include",
    });
    if (!res.ok) {
      if (res.status === 423) {
        window.dispatchEvent(new CustomEvent("otdb:backend-locked"));
      }
      let problem: ApiProblem;
      try {
        problem = (await res.json()) as ApiProblem;
      } catch {
        problem = {
          code: "download_error",
          title: res.statusText || "Download Failed",
          detail: `HTTP ${res.status}`,
          status: res.status,
        };
      }
      throw new ApiError(problem);
    }
    return await res.blob();
  },

  uploadBackup: async (file: File): Promise<BackupArchiveRecord> => {
    const form = new FormData();
    form.append("file", file);
    const res = await fetch("/api/backups/upload", {
      method: "POST",
      credentials: "include",
      body: form,
    });
    if (!res.ok) {
      if (res.status === 423) {
        window.dispatchEvent(new CustomEvent("otdb:backend-locked"));
      }
      let problem: ApiProblem;
      try {
        problem = (await res.json()) as ApiProblem;
      } catch {
        problem = {
          code: "upload_error",
          title: res.statusText || "Upload Failed",
          detail: `HTTP ${res.status}`,
          status: res.status,
        };
      }
      throw new ApiError(problem);
    }
    return (await res.json()) as BackupArchiveRecord;
  },
};
