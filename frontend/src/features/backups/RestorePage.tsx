import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  FileArchive,
  Lock,
  Play,
  RotateCcw,
  Upload,
} from "lucide-react";
import { useEffect, useState } from "react";
import { useNavigate, useSearchParams } from "react-router";
import { PageHeader } from "../../components/layout/PageHeader";
import { api } from "../../lib/apiClient";
import { formatBytes, formatInteger } from "../../lib/formatNumber";
import type { BackupMode } from "../../types/api";

export function RestorePage() {
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const queryClient = useQueryClient();

  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const { data: archives = [] } = useQuery({
    queryKey: ["backups"],
    queryFn: api.listBackups,
  });

  const [selectedArchiveId, setSelectedArchiveId] = useState(
    searchParams.get("archiveId") ?? ""
  );
  const [targetConnId, setTargetConnId] = useState("");
  const [selectedTargetDbs, setSelectedTargetDbs] = useState<string[]>([]);
  const [targetDb, setTargetDb] = useState("");
  const [createDb, setCreateDb] = useState(false);
  const [selectedTables, setSelectedTables] = useState<string[]>([]);
  const [modeOverride, setModeOverride] = useState<"" | BackupMode>("");
  const [uploadError, setUploadError] = useState<string | null>(null);
  const [restoreError, setRestoreError] = useState<string | null>(null);

  useEffect(() => {
    if (!selectedArchiveId && archives[0]?.id) {
      setSelectedArchiveId(archives[0].id);
    }
  }, [archives, selectedArchiveId]);

  const effectiveTargetId = targetConnId || connections[0]?.id || "";
  const targetConn = connections.find((c) => c.id === effectiveTargetId);
  const selectedArchive = archives.find((a) => a.id === selectedArchiveId);

  const { data: targetSchema } = useQuery({
    queryKey: ["schema", effectiveTargetId],
    queryFn: () => api.getSchema(effectiveTargetId),
    enabled: Boolean(effectiveTargetId),
  });
  const targetDatabases = targetSchema?.available_databases ?? [];
  const hasTargetDb =
    !createDb && targetDatabases.length > 0
      ? selectedTargetDbs.length > 0
      : Boolean(targetDb.trim());

  const { data: liveManifest } = useQuery({
    queryKey: ["backup-manifest", selectedArchiveId],
    queryFn: () => api.getBackupManifest(selectedArchiveId),
    enabled: Boolean(selectedArchiveId),
  });

  const manifest = liveManifest ?? selectedArchive?.manifest;
  const archiveDbName =
    manifest?.database_name && manifest.database_name !== "uploaded"
      ? manifest.database_name
      : "";
  const isTargetDbReadOnly = createDb && Boolean(archiveDbName);

  useEffect(() => {
    if (createDb && archiveDbName) {
      setTargetDb(archiveDbName);
    }
  }, [createDb, archiveDbName]);

  const uploadMutation = useMutation({
    mutationFn: api.uploadBackup,
    onSuccess: (rec) => {
      setUploadError(null);
      queryClient.invalidateQueries({ queryKey: ["backups"] });
      setSelectedArchiveId(rec.id);
      setSelectedTables([]);
    },
    onError: (err: Error) => setUploadError(err.message),
  });

  const restoreMutation = useMutation({
    mutationFn: async () => {
      const dbs =
        !createDb && targetDatabases.length > 0
          ? selectedTargetDbs
          : targetDb.trim()
          ? [targetDb.trim()]
          : [];
      if (dbs.length === 0) {
        throw new Error("Please select at least one target database.");
      }
      return Promise.all(
        dbs.map((db) =>
          api.startRestoreJob({
            archive_id: selectedArchiveId,
            target_connection_id: effectiveTargetId,
            target_database: db,
            create_database: createDb,
            mode: modeOverride || null,
            tables: selectedTables,
          })
        )
      );
    },
    onSuccess: (jobs) => {
      setRestoreError(null);
      queryClient.invalidateQueries({ queryKey: ["jobs"] });
      if (jobs[0]) {
        navigate(`/jobs?id=${encodeURIComponent(jobs[0].id)}`);
      } else {
        navigate("/jobs");
      }
    },
    onError: (err: Error) => setRestoreError(err.message),
  });

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        title="Archive Inspection & Restore"
        subtitle="Upload or select a .otdb.tar.gz / .sql.gz archive, inspect its manifest, and restore safely to a writable target."
        icon={RotateCcw}
      />

      <div className="min-h-0 flex-1 overflow-y-auto p-4 sm:p-6 space-y-6">
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
          {/* Archive Selection & Upload */}
          <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-4">
            <h2 className="text-sm font-semibold text-white">
              1. Select or Upload Archive
            </h2>

            <label className="flex cursor-pointer flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-slate-700 bg-slate-950/60 p-5 text-center hover:border-indigo-500/60">
              <Upload className="h-5 w-5 text-indigo-400" />
              <span className="text-xs font-medium text-slate-200">
                {uploadMutation.isPending
                  ? "Uploading & validating archive..."
                  : "Click to upload .otdb.tar.gz or .sql.gz"}
              </span>
              <input
                type="file"
                accept=".gz,.tar.gz"
                className="hidden"
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (file) uploadMutation.mutate(file);
                }}
              />
            </label>

            {uploadError && (
              <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
                {uploadError}
              </div>
            )}

            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-400">
                Stored Archives
              </label>
              <select
                value={selectedArchiveId}
                onChange={(e) => {
                  setSelectedArchiveId(e.target.value);
                  setSelectedTables([]);
                }}
                className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
              >
                <option value="">-- Select an archive --</option>
                {archives.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.file_name} ({formatBytes(a.size_bytes)} · {a.engine})
                  </option>
                ))}
              </select>
            </div>
          </section>

          {/* Target Configuration */}
          <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-4">
            <h2 className="text-sm font-semibold text-white">
              2. Target Connection & Restore Options
            </h2>

            <div className="space-y-3">
              <div>
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Target Connection
                </label>
                <select
                  value={effectiveTargetId}
                  onChange={(e) => {
                    setTargetConnId(e.target.value);
                    setSelectedTargetDbs([]);
                    setTargetDb("");
                  }}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
                >
                  {connections.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name} ({c.engine})
                      {c.is_read_only ? " [READ-ONLY]" : ""}
                    </option>
                  ))}
                </select>
              </div>

              {targetConn?.is_read_only && (
                <div className="flex items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-300">
                  <Lock className="h-4 w-4 shrink-0" />
                  <span>
                    Target connection is flagged <strong>Read-Only</strong>.
                    Restore jobs are blocked on Read-Only connections.
                  </span>
                </div>
              )}

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <div className="mb-1 flex items-center justify-between text-[11px] font-medium text-slate-400">
                    <span>
                      {createDb
                        ? "New Target Database Name"
                        : `Target Databases (${
                            selectedTargetDbs.length === 0
                              ? "None selected"
                              : `${formatInteger(selectedTargetDbs.length)} selected`
                          })`}
                    </span>
                    {!createDb && selectedTargetDbs.length > 0 && (
                      <button
                        type="button"
                        onClick={() => setSelectedTargetDbs([])}
                        className="text-slate-400 hover:text-slate-200"
                      >
                        Clear
                      </button>
                    )}
                  </div>
                  {!createDb && targetDatabases.length > 0 ? (
                    <div className="max-h-28 space-y-1 overflow-y-auto rounded-lg border border-slate-800 bg-slate-950 p-2">
                      {targetDatabases.map((db) => (
                        <label
                          key={db}
                          className="flex cursor-pointer items-center gap-1.5 truncate text-[11px] text-slate-300"
                        >
                          <input
                            type="checkbox"
                            checked={selectedTargetDbs.includes(db)}
                            onChange={(e) => {
                              if (e.target.checked) {
                                setSelectedTargetDbs((prev) => [...prev, db]);
                              } else {
                                setSelectedTargetDbs((prev) =>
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
                      value={targetDb}
                      readOnly={isTargetDbReadOnly}
                      onChange={(e) => {
                        if (!isTargetDbReadOnly) setTargetDb(e.target.value);
                      }}
                      placeholder={
                        createDb
                          ? "new_database_name"
                          : "Enter target database name..."
                      }
                      className={`w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100 ${
                        isTargetDbReadOnly ? "cursor-not-allowed opacity-75" : ""
                      }`}
                    />
                  )}
                </div>

                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-400">
                    Restore Mode Override
                  </label>
                  <select
                    value={modeOverride}
                    onChange={(e) =>
                      setModeOverride(e.target.value as "" | BackupMode)
                    }
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
                  >
                    <option value="">Use Archive Default</option>
                    <option value="full">Full (Schema + Data)</option>
                    <option value="schema_only">Schema Only</option>
                    <option value="data_only">Data Only</option>
                  </select>
                </div>
              </div>

              <label className="flex items-center gap-2 text-xs text-slate-300">
                <input
                  type="checkbox"
                  checked={createDb}
                  onChange={(e) => setCreateDb(e.target.checked)}
                />
                Create target database if it does not exist
              </label>

              {restoreError && (
                <div className="flex items-center gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
                  <AlertTriangle className="h-4 w-4 shrink-0" />
                  <span>{restoreError}</span>
                </div>
              )}

              <button
                type="button"
                disabled={
                  !selectedArchiveId ||
                  !effectiveTargetId ||
                  !hasTargetDb ||
                  Boolean(targetConn?.is_read_only) ||
                  restoreMutation.isPending
                }
                onClick={() => restoreMutation.mutate()}
                className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                {restoreMutation.isPending
                  ? "Starting Restore..."
                  : "Start Restore Job"}
              </button>
            </div>
          </section>
        </div>

        {/* Pre-flight Manifest Inspector */}
        {manifest && (
          <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <FileArchive className="h-4 w-4 text-indigo-400" />
                <h2 className="text-sm font-semibold text-white">
                  Pre-Flight Manifest Inspector
                </h2>
              </div>
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-400">
                <span className="rounded bg-slate-800 px-2 py-0.5 font-mono text-slate-200">
                  {manifest.engine}
                </span>
                <span>DB: {manifest.database_name}</span>
                <span>Mode: {manifest.mode}</span>
                <span>
                  Tables: {formatInteger(manifest.tables?.length ?? 0)}
                  {selectedTables.length > 0
                    ? ` (${formatInteger(selectedTables.length)} selected)`
                    : " (All)"}
                </span>
                {selectedTables.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setSelectedTables([])}
                    className="text-indigo-300 hover:text-indigo-200"
                  >
                    Clear (All Tables)
                  </button>
                )}
              </div>
            </div>

            {manifest.tables && manifest.tables.length > 0 ? (
              <div className="overflow-x-auto">
                <table className="w-full text-left text-xs">
                  <thead>
                    <tr className="border-b border-slate-800 text-[11px] uppercase tracking-wider text-slate-400">
                      <th className="w-8 py-2 pr-2">
                        <input
                          type="checkbox"
                          title="Select/deselect all tables"
                          checked={
                            manifest.tables.length > 0 &&
                            selectedTables.length === manifest.tables.length
                          }
                          onChange={(e) => {
                            if (e.target.checked) {
                              setSelectedTables(
                                manifest.tables.map((t) => t.name)
                              );
                            } else {
                              setSelectedTables([]);
                            }
                          }}
                        />
                      </th>
                      <th className="py-2 pr-3">Table</th>
                      <th className="py-2 pr-3">Columns</th>
                      <th className="py-2 pr-3">Rows</th>
                      <th className="py-2 pr-3">Data Chunk</th>
                      <th className="py-2">SHA-256</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-800/70">
                    {manifest.tables.map((t) => {
                      const checked = selectedTables.includes(t.name);
                      return (
                        <tr key={`${t.schema ?? "default"}.${t.name}`}>
                          <td className="py-2 pr-2">
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={(e) => {
                                if (e.target.checked) {
                                  setSelectedTables((prev) => [...prev, t.name]);
                                } else {
                                  setSelectedTables((prev) =>
                                    prev.filter((x) => x !== t.name)
                                  );
                                }
                              }}
                            />
                          </td>
                          <td className="py-2 pr-3 font-mono text-slate-200">
                            {t.schema ? `${t.schema}.` : ""}
                            {t.name}
                          </td>
                        <td className="py-2 pr-3 text-slate-400">
                          {formatInteger(t.columns.length)}
                        </td>
                        <td className="py-2 pr-3 font-mono text-slate-300">
                          {formatInteger(t.row_count)}
                        </td>
                        <td className="py-2 pr-3 font-mono text-[11px] text-slate-400">
                          {t.data_file ?? "—"}
                        </td>
                        <td className="py-2 font-mono text-[11px] text-slate-500">
                          {t.data_sha256 ? `${t.data_sha256.slice(0, 12)}…` : "—"}
                        </td>
                      </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            ) : (
              <div className="text-xs text-slate-400">
                Logical SQL archive — statements will be executed directly against the target connection.
              </div>
            )}
          </section>
        )}
      </div>
    </div>
  );
}
