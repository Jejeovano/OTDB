import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ModalShell } from "../../components/ui/ModalShell";
import {
  Archive,
  CalendarClock,
  Download,
  Eye,
  Play,
  Plus,
  RotateCcw,
  Trash2,
  X,
} from "lucide-react";
import { useState } from "react";
import { useNavigate } from "react-router";
import { PageHeader } from "../../components/layout/PageHeader";
import { api } from "../../lib/apiClient";
import { formatBytes, formatInteger } from "../../lib/formatNumber";
import type {
  BackupArchiveRecord,
  BackupFormat,
  BackupMode,
  BackupSchedulePayload,
  BackupScheduleRecord,
} from "../../types/api";

const CRON_PRESETS = [
  { label: "Daily at 02:00 UTC", expr: "0 2 * * *" },
  { label: "Every 6 hours", expr: "0 */6 * * *" },
  { label: "Hourly", expr: "0 * * * *" },
  { label: "Weekly (Sunday 03:00)", expr: "0 3 * * 0" },
];

export function BackupPage() {
  const navigate = useNavigate();
  const queryClient = useQueryClient();

  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const { data: archives = [], isLoading: loadingArchives } = useQuery({
    queryKey: ["backups"],
    queryFn: api.listBackups,
  });

  const { data: schedules = [], isLoading: loadingSchedules } = useQuery({
    queryKey: ["schedules"],
    queryFn: api.listSchedules,
  });

  const [connId, setConnId] = useState("");
  const [selectedDatabases, setSelectedDatabases] = useState<string[]>([]);
  const [showDbPicker, setShowDbPicker] = useState(false);
  const [manualDb, setManualDb] = useState("");
  const [selectedTables, setSelectedTables] = useState<string[]>([]);
  const [tableFilter, setTableFilter] = useState("");
  const [showTablePicker, setShowTablePicker] = useState(false);
  const [format, setFormat] = useState<BackupFormat>("otdb_tar_gz");
  const [mode, setMode] = useState<BackupMode>("full");
  const [backupError, setBackupError] = useState<string | null>(null);

  const [scheduleModalOpen, setScheduleModalOpen] = useState(false);
  const [editingSchedule, setEditingSchedule] =
    useState<BackupScheduleRecord | null>(null);
  const [schedName, setSchedName] = useState("");
  const [schedConnId, setSchedConnId] = useState("");
  const [schedDbs, setSchedDbs] = useState<string[]>([]);
  const [schedManualDb, setSchedManualDb] = useState("");
  const [schedTables, setSchedTables] = useState<string[]>([]);
  const [schedCron, setSchedCron] = useState("0 2 * * *");
  const [schedRetention, setSchedRetention] = useState(7);
  const [schedFormat, setSchedFormat] = useState<BackupFormat>("otdb_tar_gz");
  const [schedMode, setSchedMode] = useState<BackupMode>("full");
  const [schedWebhookUrl, setSchedWebhookUrl] = useState("");
  const [schedWebhookSecret, setSchedWebhookSecret] = useState("");
  const [schedEnabled, setSchedEnabled] = useState(true);
  const [schedError, setSchedError] = useState<string | null>(null);

  const [inspectArchive, setInspectArchive] =
    useState<BackupArchiveRecord | null>(null);
  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const [archiveError, setArchiveError] = useState<string | null>(null);

  const handleDownloadArchive = async (a: BackupArchiveRecord) => {
    setArchiveError(null);
    setDownloadingId(a.id);
    try {
      const blob = await api.downloadBackup(a.id);
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = a.file_name;
      document.body.appendChild(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
    } catch (err) {
      setArchiveError(
        err instanceof Error ? err.message : "Failed to download archive"
      );
    } finally {
      setDownloadingId(null);
    }
  };

  const effectiveConnId = connId || connections[0]?.id || "";
  const selectedConn = connections.find((c) => c.id === effectiveConnId);
  const singleSelectedDb =
    selectedDatabases.length === 1
      ? selectedDatabases[0]
      : manualDb.trim();

  const { data: schema } = useQuery({
    queryKey: ["schema", effectiveConnId, singleSelectedDb],
    queryFn: () =>
      api.getSchema(effectiveConnId, singleSelectedDb || undefined),
    enabled: Boolean(effectiveConnId),
  });

  const availableDatabases = schema?.available_databases ?? [];
  const hasSelectedDb =
    availableDatabases.length > 0
      ? selectedDatabases.length > 0
      : Boolean(manualDb.trim());
  const availableTables =
    selectedDatabases.length === 1 ||
    (availableDatabases.length === 0 && Boolean(manualDb.trim()))
      ? (schema?.namespaces ?? []).flatMap((ns) => ns.tables.map((t) => t.name))
      : [];
  const filteredTables = availableTables.filter((t) =>
    t.toLowerCase().includes(tableFilter.trim().toLowerCase())
  );

  const effectiveSchedConnId = schedConnId || connections[0]?.id || "";
  const singleSchedDb =
    schedDbs.length === 1
      ? schedDbs[0]
      : schedDbs.length === 0
      ? schedManualDb.trim()
      : "";
  const { data: schedSchema } = useQuery({
    queryKey: ["schema", effectiveSchedConnId, singleSchedDb],
    queryFn: () =>
      api.getSchema(effectiveSchedConnId, singleSchedDb || undefined),
    enabled: scheduleModalOpen && Boolean(effectiveSchedConnId),
  });
  const schedAvailableDbs = schedSchema?.available_databases ?? [];
  const schedAvailableTables =
    schedDbs.length <= 1
      ? (schedSchema?.namespaces ?? []).flatMap((ns) =>
          ns.tables.map((t) => t.name)
        )
      : [];

  const runBackupMutation = useMutation({
    mutationFn: async () => {
      const targetDbs =
        selectedDatabases.length > 0
          ? selectedDatabases
          : manualDb.trim()
          ? [manualDb.trim()]
          : [];
      if (targetDbs.length === 0) {
        throw new Error("Please select at least one database.");
      }
      const jobs = await Promise.all(
        targetDbs.map((db) =>
          api.startBackupJob({
            connection_id: effectiveConnId,
            database_name: db,
            format,
            mode,
            tables: targetDbs.length === 1 ? selectedTables : [],
          })
        )
      );
      return jobs;
    },
    onSuccess: (jobs) => {
      setBackupError(null);
      queryClient.invalidateQueries({ queryKey: ["jobs"] });
      if (jobs[0]) {
        navigate(`/jobs?id=${encodeURIComponent(jobs[0].id)}`);
      } else {
        navigate("/jobs");
      }
    },
    onError: (err: Error) => setBackupError(err.message),
  });

  const saveScheduleMutation = useMutation({
    mutationFn: async () => {
      const targetDbs =
        schedDbs.length > 0
          ? schedDbs
          : [schedManualDb.trim() || "default"];

      if (editingSchedule) {
        const payload: BackupSchedulePayload = {
          name: schedName.trim(),
          connection_id: schedConnId || connections[0]?.id || "",
          database_name: targetDbs[0] || "default",
          cron_expr: schedCron.trim(),
          retention_count: Math.max(1, Number(schedRetention) || 7),
          config_json: {
            format: schedFormat,
            mode: schedMode,
            ...(schedTables.length > 0 ? { tables: schedTables } : {}),
          },
          webhook_url: schedWebhookUrl.trim() || null,
          webhook_secret: schedWebhookSecret.trim() || null,
          enabled: schedEnabled,
        };
        return [await api.updateSchedule(editingSchedule.id, payload)];
      }

      return Promise.all(
        targetDbs.map((db) =>
          api.createSchedule({
            name:
              targetDbs.length > 1
                ? `${schedName.trim()} (${db})`
                : schedName.trim(),
            connection_id: schedConnId || connections[0]?.id || "",
            database_name: db,
            cron_expr: schedCron.trim(),
            retention_count: Math.max(1, Number(schedRetention) || 7),
            config_json: {
              format: schedFormat,
              mode: schedMode,
              ...(targetDbs.length === 1 && schedTables.length > 0
                ? { tables: schedTables }
                : {}),
            },
            webhook_url: schedWebhookUrl.trim() || null,
            webhook_secret: schedWebhookSecret.trim() || null,
            enabled: schedEnabled,
          })
        )
      );
    },
    onSuccess: () => {
      setSchedError(null);
      setScheduleModalOpen(false);
      queryClient.invalidateQueries({ queryKey: ["schedules"] });
    },
    onError: (err: Error) => setSchedError(err.message),
  });

  const deleteScheduleMutation = useMutation({
    mutationFn: api.deleteSchedule,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["schedules"] }),
  });

  const deleteArchiveMutation = useMutation({
    mutationFn: api.deleteBackup,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["backups"] }),
  });

  const openNewSchedule = () => {
    setEditingSchedule(null);
    setSchedName("");
    setSchedConnId(effectiveConnId || connections[0]?.id || "");
    const initialDb = singleSelectedDb || selectedConn?.database_name || "";
    setSchedDbs(initialDb ? [initialDb] : []);
    setSchedManualDb(initialDb);
    setSchedTables([]);
    setSchedCron("0 2 * * *");
    setSchedRetention(7);
    setSchedFormat("otdb_tar_gz");
    setSchedMode("full");
    setSchedWebhookUrl("");
    setSchedWebhookSecret("");
    setSchedEnabled(true);
    setSchedError(null);
    setScheduleModalOpen(true);
  };

  const openEditSchedule = (s: BackupScheduleRecord) => {
    setEditingSchedule(s);
    setSchedName(s.name);
    setSchedConnId(s.connection_id);
    setSchedDbs(s.database_name ? [s.database_name] : []);
    setSchedManualDb(s.database_name);
    setSchedTables(s.config_json?.tables ?? []);
    setSchedCron(s.cron_expr);
    setSchedRetention(s.retention_count);
    setSchedFormat(s.config_json?.format ?? "otdb_tar_gz");
    setSchedMode(s.config_json?.mode ?? "full");
    setSchedWebhookUrl(s.webhook_url ?? "");
    setSchedWebhookSecret("");
    setSchedEnabled(s.enabled);
    setSchedError(null);
    setScheduleModalOpen(true);
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Backup & Scheduled Retention"
        subtitle="Create .otdb.tar.gz or .sql.gz backups, configure cron schedules with retention pruning, and manage archives."
        icon={Archive}
        actions={
          <button
            type="button"
            onClick={openNewSchedule}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500"
          >
            <Plus className="h-3.5 w-3.5" /> New Schedule
          </button>
        }
      />

      <div className="min-h-0 flex-1 overflow-y-auto p-4 sm:p-6 space-y-6">
        {/* On-Demand Backup Card */}
        <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-4">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-semibold text-white">
              On-Demand Backup
            </h2>
            <span className="text-[11px] text-slate-400">
              Streams via Job Orchestrator with SHA-256 manifest
            </span>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-5">
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-400">
                Connection
              </label>
              <select
                value={effectiveConnId}
                onChange={(e) => {
                  setConnId(e.target.value);
                  setSelectedDatabases([]);
                  setManualDb("");
                  setSelectedTables([]);
                }}
                className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
              >
                {connections.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name} ({c.engine})
                  </option>
                ))}
              </select>
            </div>

            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-400">
                Databases (Multi-Select)
              </label>
              {availableDatabases.length > 0 ? (
                <button
                  type="button"
                  onClick={() => setShowDbPicker((v) => !v)}
                  className="flex w-full items-center justify-between rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-left text-xs text-slate-100 hover:border-slate-600"
                >
                  <span
                    className={`truncate ${
                      selectedDatabases.length === 0 ? "text-slate-400" : ""
                    }`}
                  >
                    {selectedDatabases.length === 0
                      ? "Select database(s)..."
                      : selectedDatabases.length === 1
                      ? selectedDatabases[0]
                      : `${formatInteger(selectedDatabases.length)} databases selected`}
                  </span>
                  <span className="ml-2 text-[10px] text-indigo-300">
                    {showDbPicker ? "Hide" : "Choose"}
                  </span>
                </button>
              ) : (
                <input
                  type="text"
                  value={manualDb}
                  onChange={(e) => {
                    setManualDb(e.target.value);
                    setSelectedTables([]);
                  }}
                  placeholder="Enter database name..."
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
                />
              )}
            </div>

            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-400">
                Backup Mode
              </label>
              <select
                value={mode}
                onChange={(e) => setMode(e.target.value as BackupMode)}
                className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
              >
                <option value="full">Full (Schema + Data)</option>
                <option value="schema_only">Schema Only</option>
                <option value="data_only">Data Only</option>
              </select>
            </div>

            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-400">
                Archive Format
              </label>
              <select
                value={format}
                onChange={(e) => setFormat(e.target.value as BackupFormat)}
                className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
              >
                <option value="otdb_tar_gz">.otdb.tar.gz (Structured Bundle)</option>
                <option value="sql_gz">.sql.gz (Logical SQL Dump)</option>
              </select>
            </div>

            <div className="flex items-end">
              <button
                type="button"
                disabled={
                  !effectiveConnId ||
                  !hasSelectedDb ||
                  runBackupMutation.isPending
                }
                onClick={() => runBackupMutation.mutate()}
                className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                {runBackupMutation.isPending ? "Starting..." : "Run Backup Now"}
              </button>
            </div>
          </div>

          {/* Multi-Database Checkbox Picker */}
          {showDbPicker && availableDatabases.length > 0 && (
            <div className="rounded-lg border border-slate-800/80 bg-slate-950/50 p-3 space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                <span className="font-medium text-slate-300">
                  Select Databases ({formatInteger(selectedDatabases.length)} of{" "}
                  {formatInteger(availableDatabases.length)})
                </span>
                <div className="flex items-center gap-3 text-[11px]">
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedDatabases([...availableDatabases]);
                      setSelectedTables([]);
                    }}
                    className="text-indigo-300 hover:text-indigo-200"
                  >
                    Select All
                  </button>
                  {selectedDatabases.length > 0 && (
                    <button
                      type="button"
                      onClick={() => {
                        setSelectedDatabases([]);
                        setSelectedTables([]);
                      }}
                      className="text-slate-400 hover:text-slate-200"
                    >
                      Clear
                    </button>
                  )}
                </div>
              </div>
              <div className="grid max-h-36 grid-cols-2 gap-1.5 overflow-y-auto sm:grid-cols-3 lg:grid-cols-4">
                {availableDatabases.map((db) => {
                  const checked = selectedDatabases.includes(db);
                  return (
                    <label
                      key={db}
                      className="flex cursor-pointer items-center gap-1.5 truncate rounded px-1.5 py-1 text-[11px] text-slate-300 hover:bg-slate-800/60"
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={(e) => {
                          setSelectedTables([]);
                          if (e.target.checked) {
                            setSelectedDatabases((prev) => [...prev, db]);
                          } else {
                            setSelectedDatabases((prev) =>
                              prev.filter((x) => x !== db)
                            );
                          }
                        }}
                      />
                      <span className="truncate font-mono">{db}</span>
                    </label>
                  );
                })}
              </div>
            </div>
          )}

          {/* Optional Table Selection */}
          <div className="rounded-lg border border-slate-800/80 bg-slate-950/50 p-3 space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-xs">
                <span className="font-medium text-slate-300">
                  Tables (Optional):
                </span>
                <span className="text-slate-400">
                  {!hasSelectedDb
                    ? "Select a database first"
                    : selectedDatabases.length > 1
                    ? "All tables (multi-database backup)"
                    : selectedTables.length === 0
                    ? `All tables (${formatInteger(availableTables.length)})`
                    : `${formatInteger(selectedTables.length)} of ${formatInteger(availableTables.length)} selected`}
                </span>
              </div>
              <div className="flex items-center gap-2">
                {selectedTables.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setSelectedTables([])}
                    className="text-[11px] text-slate-400 hover:text-slate-200"
                  >
                    Clear (All Tables)
                  </button>
                )}
                {hasSelectedDb && selectedDatabases.length <= 1 && (
                  <button
                    type="button"
                    onClick={() => setShowTablePicker((v) => !v)}
                    className="rounded border border-slate-700 bg-slate-900 px-2 py-1 text-[11px] text-slate-200 hover:bg-slate-800"
                  >
                    {showTablePicker ? "Hide Tables" : "Choose Tables"}
                  </button>
                )}
              </div>
            </div>

            {showTablePicker && (
              <div className="space-y-2 pt-1">
                <input
                  type="text"
                  value={tableFilter}
                  onChange={(e) => setTableFilter(e.target.value)}
                  placeholder="Filter tables..."
                  className="w-full max-w-xs rounded border border-slate-700 bg-slate-900 px-2.5 py-1 text-xs text-slate-100"
                />
                {filteredTables.length === 0 ? (
                  <div className="text-[11px] text-slate-500">
                    No tables found in this database.
                  </div>
                ) : (
                  <div className="grid max-h-40 grid-cols-2 gap-1.5 overflow-y-auto sm:grid-cols-3 lg:grid-cols-4">
                    {filteredTables.map((t) => {
                      const checked = selectedTables.includes(t);
                      return (
                        <label
                          key={t}
                          className="flex cursor-pointer items-center gap-1.5 truncate rounded px-1.5 py-1 text-[11px] text-slate-300 hover:bg-slate-800/60"
                        >
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={(e) => {
                              if (e.target.checked) {
                                setSelectedTables((prev) => [...prev, t]);
                              } else {
                                setSelectedTables((prev) =>
                                  prev.filter((x) => x !== t)
                                );
                              }
                            }}
                          />
                          <span className="truncate font-mono">{t}</span>
                        </label>
                      );
                    })}
                  </div>
                )}
              </div>
            )}
          </div>

          {backupError && (
            <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
              {backupError}
            </div>
          )}
        </section>

        {/* Cron Schedules */}
        <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-3">
          <div className="flex items-center gap-2">
            <CalendarClock className="h-4 w-4 text-indigo-400" />
            <h2 className="text-sm font-semibold text-white">
              Scheduled Backups & Retention ({formatInteger(schedules.length)})
            </h2>
          </div>

          {loadingSchedules ? (
            <div className="text-xs text-slate-400">Loading schedules...</div>
          ) : schedules.length === 0 ? (
            <div className="rounded-lg border border-dashed border-slate-800 p-6 text-center text-xs text-slate-500">
              No backup schedules configured yet. Click "New Schedule" to automate backups and retention.
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
              {schedules.map((s) => {
                const conn = connections.find((c) => c.id === s.connection_id);
                return (
                  <div
                    key={s.id}
                    className="flex flex-col justify-between gap-3 rounded-lg border border-slate-800 bg-slate-950/60 p-3"
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div>
                        <div className="flex items-center gap-2">
                          <span className="text-xs font-semibold text-white">
                            {s.name}
                          </span>
                          <span
                            className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
                              s.enabled
                                ? "bg-emerald-500/15 text-emerald-300"
                                : "bg-slate-800 text-slate-400"
                            }`}
                          >
                            {s.enabled ? "Enabled" : "Paused"}
                          </span>
                        </div>
                        <div className="mt-1 text-[11px] text-slate-400">
                          {conn?.name ?? s.connection_id.slice(0, 8)} /{" "}
                          <span className="font-mono text-slate-300">
                            {s.database_name}
                          </span>
                        </div>
                      </div>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => openEditSchedule(s)}
                          className="rounded px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                        >
                          Edit
                        </button>
                        <button
                          type="button"
                          onClick={() => deleteScheduleMutation.mutate(s.id)}
                          className="rounded p-1 text-slate-400 hover:bg-rose-500/15 hover:text-rose-300"
                          title="Delete schedule"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-400">
                      <span className="rounded bg-slate-900 px-2 py-0.5 font-mono text-indigo-300">
                        {s.cron_expr}
                      </span>
                      <span>Keep last {formatInteger(s.retention_count)}</span>
                      <span>
                        {s.config_json?.format ?? "otdb_tar_gz"} ·{" "}
                        {s.config_json?.mode ?? "full"}
                      </span>
                      {s.webhook_url && (
                        <span className="rounded bg-slate-900 px-1.5 py-0.5 text-slate-300">
                          Webhook {s.has_webhook_secret ? "(HMAC)" : ""}
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>

        {/* Archive Inventory */}
        <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-3">
          <h2 className="text-sm font-semibold text-white">
            Backup Archives ({formatInteger(archives.length)})
          </h2>

          {archiveError && (
            <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
              {archiveError}
            </div>
          )}

          {loadingArchives ? (
            <div className="text-xs text-slate-400">Loading archives...</div>
          ) : archives.length === 0 ? (
            <div className="rounded-lg border border-dashed border-slate-800 p-6 text-center text-xs text-slate-500">
              No backup archives found yet.
            </div>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-left text-xs">
                <thead>
                  <tr className="border-b border-slate-800 text-[11px] uppercase tracking-wider text-slate-400">
                    <th className="py-2 pr-3">File</th>
                    <th className="py-2 pr-3">Engine / DB</th>
                    <th className="py-2 pr-3">Format / Mode</th>
                    <th className="py-2 pr-3">Size</th>
                    <th className="py-2 pr-3">SHA-256</th>
                    <th className="py-2 pr-3">Created</th>
                    <th className="py-2 text-right">Actions</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-800/70">
                  {archives.map((a) => (
                    <tr key={a.id} className="hover:bg-slate-800/30">
                      <td className="py-2.5 pr-3 font-mono text-slate-200">
                        {a.file_name}
                      </td>
                      <td className="py-2.5 pr-3 text-slate-300">
                        {a.engine} · {a.database_name}
                      </td>
                      <td className="py-2.5 pr-3">
                        <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[11px] text-slate-300">
                          {a.format}
                        </span>{" "}
                        <span className="text-[11px] text-slate-400">
                          ({a.mode})
                        </span>
                      </td>
                      <td className="py-2.5 pr-3 font-mono text-slate-300">
                        {formatBytes(a.size_bytes)}
                      </td>
                      <td className="py-2.5 pr-3 font-mono text-[11px] text-slate-400">
                        {a.sha256_hex.slice(0, 12)}…
                      </td>
                      <td className="py-2.5 pr-3 text-[11px] text-slate-400">
                        {new Date(a.created_at).toLocaleString()}
                      </td>
                      <td className="py-2.5 text-right">
                        <div className="inline-flex items-center gap-1">
                          <button
                            type="button"
                            onClick={() => setInspectArchive(a)}
                            className="rounded p-1.5 text-slate-300 hover:bg-slate-800"
                            title="Inspect manifest"
                          >
                            <Eye className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            disabled={downloadingId === a.id}
                            onClick={() => void handleDownloadArchive(a)}
                            className="rounded p-1.5 text-slate-300 hover:bg-slate-800 disabled:opacity-50"
                            title="Download archive"
                          >
                            <Download className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              navigate(`/restore?archiveId=${encodeURIComponent(a.id)}`)
                            }
                            className="rounded p-1.5 text-indigo-300 hover:bg-indigo-500/15"
                            title="Restore archive"
                          >
                            <RotateCcw className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => deleteArchiveMutation.mutate(a.id)}
                            className="rounded p-1.5 text-slate-400 hover:bg-rose-500/15 hover:text-rose-300"
                            title="Delete archive"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
      </div>

      {/* Schedule Modal */}
      {scheduleModalOpen && (
        <ModalShell
          onClose={() => setScheduleModalOpen(false)}
          ariaLabel={editingSchedule ? "Edit Backup Schedule" : "New Backup Schedule"}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
        >
          <div className="w-full max-w-lg rounded-xl border border-slate-800 bg-slate-900 p-5 shadow-2xl space-y-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-white">
                {editingSchedule ? "Edit Backup Schedule" : "New Backup Schedule"}
              </h3>
              <button
                type="button"
                onClick={() => setScheduleModalOpen(false)}
                aria-label="Close modal"
                className="rounded p-1 text-slate-400 hover:bg-slate-800"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div className="sm:col-span-2">
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Schedule Name
                </label>
                <input
                  type="text"
                  value={schedName}
                  onChange={(e) => setSchedName(e.target.value)}
                  placeholder="Nightly Production Backup"
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100"
                />
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Connection
                </label>
                <select
                  value={schedConnId}
                  onChange={(e) => {
                    setSchedConnId(e.target.value);
                    setSchedDbs([]);
                    setSchedManualDb("");
                    setSchedTables([]);
                  }}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
                >
                  {connections.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name} ({c.engine})
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  {editingSchedule ? "Database" : "Databases (Multi-Select)"}
                </label>
                {schedAvailableDbs.length > 0 ? (
                  <div className="max-h-24 space-y-1 overflow-y-auto rounded-lg border border-slate-800 bg-slate-950 p-2">
                    {schedAvailableDbs.map((db) => (
                      <label
                        key={db}
                        className="flex cursor-pointer items-center gap-1.5 truncate text-[11px] text-slate-300"
                      >
                        <input
                          type={editingSchedule ? "radio" : "checkbox"}
                          name="sched-db"
                          checked={schedDbs.includes(db)}
                          onChange={(e) => {
                            setSchedTables([]);
                            if (editingSchedule) {
                              setSchedDbs([db]);
                            } else if (e.target.checked) {
                              setSchedDbs((prev) => [...prev, db]);
                            } else {
                              setSchedDbs((prev) =>
                                prev.filter((x) => x !== db)
                              );
                            }
                          }}
                        />
                        <span className="truncate font-mono">{db}</span>
                      </label>
                    ))}
                  </div>
                ) : (
                  <input
                    type="text"
                    value={schedManualDb}
                    onChange={(e) => {
                      setSchedManualDb(e.target.value);
                      setSchedTables([]);
                    }}
                    placeholder="app_db"
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100"
                  />
                )}
              </div>

              {schedAvailableTables.length > 0 && (
                <div className="sm:col-span-2">
                  <div className="mb-1 flex items-center justify-between text-[11px] font-medium text-slate-400">
                    <span>
                      Tables (Optional —{" "}
                      {schedTables.length === 0
                        ? "All Tables"
                        : `${formatInteger(schedTables.length)} selected`}
                      )
                    </span>
                    {schedTables.length > 0 && (
                      <button
                        type="button"
                        onClick={() => setSchedTables([])}
                        className="text-slate-400 hover:text-slate-200"
                      >
                        Clear
                      </button>
                    )}
                  </div>
                  <div className="grid max-h-28 grid-cols-2 gap-1 overflow-y-auto rounded-lg border border-slate-800 bg-slate-950 p-2 sm:grid-cols-3">
                    {schedAvailableTables.map((t) => (
                      <label
                        key={t}
                        className="flex cursor-pointer items-center gap-1.5 truncate text-[11px] text-slate-300"
                      >
                        <input
                          type="checkbox"
                          checked={schedTables.includes(t)}
                          onChange={(e) => {
                            if (e.target.checked) {
                              setSchedTables((prev) => [...prev, t]);
                            } else {
                              setSchedTables((prev) =>
                                prev.filter((x) => x !== t)
                              );
                            }
                          }}
                        />
                        <span className="truncate font-mono">{t}</span>
                      </label>
                    ))}
                  </div>
                </div>
              )}

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Cron Expression
                </label>
                <input
                  type="text"
                  value={schedCron}
                  onChange={(e) => setSchedCron(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100"
                />
                <div className="mt-1 flex flex-wrap gap-1">
                  {CRON_PRESETS.map((p) => (
                    <button
                      key={p.expr}
                      type="button"
                      onClick={() => setSchedCron(p.expr)}
                      className="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-300 hover:bg-slate-700"
                    >
                      {p.label}
                    </button>
                  ))}
                </div>
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Keep Last N Backups
                </label>
                <input
                  type="number"
                  min={1}
                  max={365}
                  value={schedRetention}
                  onChange={(e) => setSchedRetention(Number(e.target.value))}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100"
                />
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Mode
                </label>
                <select
                  value={schedMode}
                  onChange={(e) => setSchedMode(e.target.value as BackupMode)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
                >
                  <option value="full">Full</option>
                  <option value="schema_only">Schema Only</option>
                  <option value="data_only">Data Only</option>
                </select>
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Format
                </label>
                <select
                  value={schedFormat}
                  onChange={(e) => setSchedFormat(e.target.value as BackupFormat)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
                >
                  <option value="otdb_tar_gz">.otdb.tar.gz</option>
                  <option value="sql_gz">.sql.gz</option>
                </select>
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Webhook URL (Optional)
                </label>
                <input
                  type="url"
                  value={schedWebhookUrl}
                  onChange={(e) => setSchedWebhookUrl(e.target.value)}
                  placeholder="https://hooks.example.com/otdb"
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100"
                />
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Webhook Secret {editingSchedule?.has_webhook_secret ? "(saved — leave blank to keep)" : "(Optional)"}
                </label>
                <input
                  type="password"
                  value={schedWebhookSecret}
                  onChange={(e) => setSchedWebhookSecret(e.target.value)}
                  placeholder="HMAC-SHA256 signing secret"
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100"
                />
              </div>

              <label className="flex items-center gap-2 text-xs text-slate-300 sm:col-span-2">
                <input
                  type="checkbox"
                  checked={schedEnabled}
                  onChange={(e) => setSchedEnabled(e.target.checked)}
                />
                Schedule Enabled
              </label>
            </div>

            {schedError && (
              <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
                {schedError}
              </div>
            )}

            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setScheduleModalOpen(false)}
                className="rounded-lg border border-slate-700 px-3 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={!schedName.trim() || saveScheduleMutation.isPending}
                onClick={() => saveScheduleMutation.mutate()}
                className="rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                {saveScheduleMutation.isPending ? "Saving..." : "Save Schedule"}
              </button>
            </div>
          </div>
        </ModalShell>
      )}

      {/* Manifest Inspector Modal */}
      {inspectArchive && (
        <ModalShell
          onClose={() => setInspectArchive(null)}
          ariaLabel={`Manifest: ${inspectArchive.file_name}`}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
        >
          <div className="w-full max-w-2xl rounded-xl border border-slate-800 bg-slate-900 p-5 shadow-2xl space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-white">
                Manifest: {inspectArchive.file_name}
              </h3>
              <button
                type="button"
                onClick={() => setInspectArchive(null)}
                aria-label="Close modal"
                className="rounded p-1 text-slate-400 hover:bg-slate-800"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="max-h-96 overflow-y-auto rounded-lg border border-slate-800 bg-slate-950 p-3 font-mono text-[11px] text-slate-200">
              <pre>{JSON.stringify(inspectArchive.manifest, null, 2)}</pre>
            </div>
          </div>
        </ModalShell>
      )}
    </div>
  );
}
