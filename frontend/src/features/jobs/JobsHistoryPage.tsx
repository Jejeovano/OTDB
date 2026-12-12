import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  AlertTriangle,
  Check,
  Clock,
  Copy,
  Download,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  Square,
} from "lucide-react";
import { useEffect, useState } from "react";
import { useSearchParams } from "react-router";
import { PageHeader } from "../../components/layout/PageHeader";
import { useJobEvents } from "../../hooks/useJobEvents";
import { api } from "../../lib/apiClient";
import { formatDuration } from "../../lib/formatDuration";
import { formatInteger, formatNumber } from "../../lib/formatNumber";
import type {
  CheckpointStatus,
  FailedJobItem,
  JobRecord,
  JobStatus,
  RecheckReport,
} from "../../types/api";

function getJobDurationMs(
  job: Pick<JobRecord, "summary" | "started_at" | "finished_at" | "created_at">,
  nowMs?: number
): number | null {
  const summaryMs = job.summary?.duration_ms;
  if (typeof summaryMs === "number" && Number.isFinite(summaryMs) && summaryMs >= 0) {
    return summaryMs;
  }
  const startStr = job.started_at ?? job.created_at;
  const startMs = Date.parse(startStr);
  if (!Number.isFinite(startMs)) return null;
  if (job.finished_at) {
    const endMs = Date.parse(job.finished_at);
    if (Number.isFinite(endMs) && endMs >= startMs) {
      return endMs - startMs;
    }
  }
  if (nowMs != null && job.started_at) {
    return Math.max(0, nowMs - startMs);
  }
  return null;
}

function formatJobEndpoint(
  name?: string | null,
  database?: string | null,
  fallbackId?: string | null
): string {
  const label = name ?? (fallbackId ? fallbackId.slice(0, 8) : "Unknown");
  return database ? `${label} (${database})` : label;
}

function formatJobRoute(job: JobRecord): { source: string; target: string } {
  if (job.job_type === "backup") {
    return {
      source: formatJobEndpoint(
        job.source_connection_name,
        job.source_database,
        job.source_connection_id
      ),
      target: "Backup Archive",
    };
  }
  if (job.job_type === "restore") {
    return {
      source: "Backup Archive",
      target: formatJobEndpoint(
        job.target_connection_name,
        job.target_database,
        job.target_connection_id
      ),
    };
  }
  return {
    source: formatJobEndpoint(
      job.source_connection_name,
      job.source_database,
      job.source_connection_id
    ),
    target: formatJobEndpoint(
      job.target_connection_name,
      job.target_database,
      job.target_connection_id
    ),
  };
}

function formatTableCount(count?: number | null): string | null {
  if (typeof count !== "number" || !Number.isFinite(count)) return null;
  return `${formatInteger(count)} ${count === 1 ? "table" : "tables"}`;
}

const CHECKPOINT_SORT_ORDER: Record<CheckpointStatus, number> = {
  copying: 0,
  verifying: 0,
  failed: 1,
  pending: 2,
  completed: 3,
};

const STATUS_BADGE: Record<JobStatus, string> = {
  queued: "bg-slate-700 text-slate-200",
  running: "bg-indigo-500/20 text-indigo-300",
  paused_error: "bg-amber-500/20 text-amber-300",
  completed: "bg-emerald-500/20 text-emerald-300",
  failed: "bg-rose-500/20 text-rose-300",
  cancelled: "bg-slate-700 text-slate-400",
};

export function JobsHistoryPage() {
  const [searchParams, setSearchParams] = useSearchParams();
  const queryClient = useQueryClient();
  const [selectedId, setSelectedId] = useState<string | null>(
    searchParams.get("id") ?? searchParams.get("jobId")
  );

  useEffect(() => {
    const paramId = searchParams.get("id") ?? searchParams.get("jobId");
    if (paramId && paramId !== selectedId) {
      setSelectedId(paramId);
    }
  }, [searchParams, selectedId]);

  const jobsQuery = useQuery({
    queryKey: ["jobs"],
    queryFn: () => api.listJobs(50),
    refetchInterval: 4000,
  });

  const detailQuery = useQuery({
    queryKey: ["job-detail", selectedId],
    queryFn: () => api.getJobDetail(selectedId!),
    enabled: Boolean(selectedId),
    refetchInterval: 3000,
  });

  const sse = useJobEvents(selectedId);

  const resumeMutation = useMutation({
    mutationFn: (id: string) => api.resumeJob(id),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["jobs"] });
      void queryClient.invalidateQueries({ queryKey: ["job-detail", selectedId] });
    },
  });

  const retryMutation = useMutation({
    mutationFn: (id: string) => api.retryJob(id),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["jobs"] });
      void queryClient.invalidateQueries({ queryKey: ["job-detail", selectedId] });
    },
  });

  const pauseMutation = useMutation({
    mutationFn: (id: string) => api.pauseJob(id),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["jobs"] });
      void queryClient.invalidateQueries({ queryKey: ["job-detail", selectedId] });
    },
  });

  const cancelMutation = useMutation({
    mutationFn: (id: string) => api.cancelJob(id),
    onSuccess: (updatedJob) => {
      queryClient.setQueryData(
        ["job-detail", selectedId],
        (prev: Awaited<ReturnType<typeof api.getJobDetail>> | undefined) =>
          prev ? { ...prev, job: updatedJob } : prev
      );
      void queryClient.invalidateQueries({ queryKey: ["jobs"] });
      void queryClient.invalidateQueries({ queryKey: ["job-detail", selectedId] });
    },
  });

  const recheckMutation = useMutation({
    mutationFn: ({
      jobId,
      level,
    }: {
      jobId: string;
      level: "count" | "checksum";
    }) => api.startRecheckJob({ migration_job_id: jobId, level }),
    onSuccess: (newJob) => {
      void queryClient.invalidateQueries({ queryKey: ["jobs"] });
      setSelectedId(newJob.id);
      setSearchParams({ id: newJob.id });
    },
  });

  const jobs = jobsQuery.data ?? [];
  const activeJob = detailQuery.data?.job;
  const effectiveStatus =
    (sse.connected ? sse.status : null) ?? activeJob?.status ?? sse.status;
  const effectiveError = sse.errorMessage ?? activeJob?.error_message;
  const hasError = Boolean(effectiveError);
  const checkpoints = detailQuery.data?.checkpoints ?? [];
  const logs = sse.logs.length > 0 ? sse.logs : detailQuery.data?.logs ?? [];

  const [nowMs, setNowMs] = useState(() => Date.now());
  const isRunning = effectiveStatus === "running";
  useEffect(() => {
    if (!isRunning) return;
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [isRunning]);

  const activeDurationMs = activeJob
    ? getJobDurationMs(activeJob, isRunning ? nowMs : undefined)
    : null;

  const [copiedQueryIdx, setCopiedQueryIdx] = useState<number | null>(null);
  const rawFailedItems = activeJob?.summary?.failed_items;
  const failedItems: FailedJobItem[] = Array.isArray(rawFailedItems)
    ? (rawFailedItems as FailedJobItem[])
    : [];
  const showFailedItems =
    (effectiveStatus === "completed" ||
      effectiveStatus === "failed" ||
      effectiveStatus === "cancelled") &&
    failedItems.length > 0;

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={Activity}
        title="Jobs & History"
        subtitle="Real-time SSE telemetry, per-table checkpoint progress, and resumable job control"
      />

      <div className="grid flex-1 overflow-hidden lg:grid-cols-[320px_1fr]">
        {/* Left Job List */}
        <div className="overflow-y-auto border-r border-slate-800 bg-slate-900/40 p-3 space-y-2">
          <div className="flex items-center justify-between px-1 pb-1">
            <span className="text-xs font-semibold uppercase tracking-wider text-slate-400">
              Recent Jobs ({formatNumber(jobs.length)})
            </span>
            <button
              type="button"
              onClick={() => void jobsQuery.refetch()}
              aria-label="Refresh jobs"
              title="Refresh jobs"
              className="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
            >
              <RefreshCw className="h-3.5 w-3.5" />
            </button>
          </div>

          {jobs.map((j) => {
            const route = formatJobRoute(j);
            const tableLabel = formatTableCount(j.table_count);
            return (
              <button
                key={j.id}
                type="button"
                onClick={() => {
                  setSelectedId(j.id);
                  setSearchParams({ id: j.id });
                }}
                className={`w-full rounded-lg border p-3 text-left transition ${
                  selectedId === j.id
                    ? "border-indigo-500/60 bg-indigo-950/30"
                    : "border-slate-800 bg-slate-950/60 hover:border-slate-700"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-semibold uppercase text-white">
                    {j.job_type}
                  </span>
                  <span
                    className={`rounded px-2 py-0.5 text-[10px] font-semibold uppercase ${STATUS_BADGE[j.status]}`}
                  >
                    {j.status.replace("_", " ")}
                  </span>
                </div>
                <div className="mt-1.5 flex min-w-0 items-center gap-1 text-xs text-slate-200">
                  <span className="truncate font-medium" title={route.source}>
                    {route.source}
                  </span>
                  <span className="shrink-0 text-slate-500">→</span>
                  <span className="truncate font-medium" title={route.target}>
                    {route.target}
                  </span>
                </div>
                <div className="mt-1 flex items-center justify-between gap-2 text-[11px] text-slate-400">
                  <span>{tableLabel ?? "—"}</span>
                  <span className="font-mono text-slate-500" title={j.id}>
                    {j.id.slice(0, 8)}…
                  </span>
                </div>
                <div className="mt-1 flex items-center justify-between gap-2 text-[10px] text-slate-500">
                  <span>{new Date(j.created_at).toLocaleString()}</span>
                  {(() => {
                    const dur = getJobDurationMs(
                      j,
                      j.status === "running" ? nowMs : undefined
                    );
                    return dur != null ? (
                      <span className="font-mono text-slate-400">
                        {formatDuration(dur)}
                      </span>
                    ) : null;
                  })()}
                </div>
              </button>
            );
          })}
        </div>

        {/* Right Live Detail */}
        <div className="flex flex-col overflow-y-auto p-6 space-y-4">
          {!selectedId ? (
            <div className="flex h-full items-center justify-center text-center text-sm text-slate-500">
              Select a job from the list to inspect checkpoints and live SSE logs.
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-900/60 p-4">
                <div>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-sm font-semibold text-white">
                      {selectedId}
                    </span>
                    {effectiveStatus && (
                      <span
                        className={`rounded px-2 py-0.5 text-[10px] font-semibold uppercase ${STATUS_BADGE[effectiveStatus]}`}
                      >
                        {effectiveStatus.replace("_", " ")}
                      </span>
                    )}
                    <span
                      className={`text-[11px] ${
                        sse.connected ? "text-emerald-400" : "text-slate-500"
                      }`}
                    >
                      {sse.connected ? "● SSE Live" : "○ SSE Idle"}
                    </span>
                    {activeDurationMs != null && (
                      <span className="inline-flex items-center gap-1 rounded bg-slate-800 px-2 py-0.5 font-mono text-[11px] text-slate-300">
                        <Clock className="h-3 w-3 text-slate-400" />
                        {formatDuration(activeDurationMs)}
                      </span>
                    )}
                  </div>
                  {(sse.errorMessage || activeJob?.error_message) && (
                    <div className="mt-1 text-xs text-amber-300">
                      {sse.errorMessage || activeJob?.error_message}
                    </div>
                  )}
                  {cancelMutation.isError && (
                    <div className="mt-1 text-xs text-rose-400">
                      Cancel failed:{" "}
                      {cancelMutation.error instanceof Error
                        ? cancelMutation.error.message
                        : "Unknown error"}
                    </div>
                  )}
                </div>

                <div className="flex items-center gap-2">
                  {(effectiveStatus === "running" ||
                    effectiveStatus === "queued") && (
                    <button
                      type="button"
                      onClick={() => pauseMutation.mutate(selectedId)}
                      disabled={pauseMutation.isPending}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-amber-500 disabled:opacity-50"
                    >
                      <Pause className="h-3.5 w-3.5" /> Pause
                    </button>
                  )}
                  {(effectiveStatus === "failed" ||
                    (effectiveStatus === "paused_error" && hasError)) && (
                    <button
                      type="button"
                      onClick={() => retryMutation.mutate(selectedId)}
                      disabled={retryMutation.isPending}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
                    >
                      <RotateCcw className="h-3.5 w-3.5" /> Retry
                    </button>
                  )}
                  {(effectiveStatus === "running" ||
                    effectiveStatus === "queued" ||
                    effectiveStatus === "paused_error" ||
                    effectiveStatus === "failed") && (
                    <button
                      type="button"
                      onClick={() => cancelMutation.mutate(selectedId)}
                      disabled={cancelMutation.isPending}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
                    >
                      <Square className="h-3.5 w-3.5" /> Cancel
                    </button>
                  )}
                  {(effectiveStatus === "cancelled" ||
                    (effectiveStatus === "paused_error" && !hasError)) && (
                    <button
                      type="button"
                      onClick={() => resumeMutation.mutate(selectedId)}
                      disabled={resumeMutation.isPending}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
                    >
                      <Play className="h-3.5 w-3.5" /> Resume
                    </button>
                  )}
                  {effectiveStatus === "completed" &&
                    activeJob &&
                    (activeJob.job_type === "migration" ||
                      activeJob.job_type === "copy") && (
                      <>
                        <button
                          type="button"
                          onClick={() =>
                            recheckMutation.mutate({
                              jobId: selectedId,
                              level: "count",
                            })
                          }
                          disabled={recheckMutation.isPending}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
                        >
                          <RefreshCw className="h-3.5 w-3.5" /> Recheck L1 (Count)
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            recheckMutation.mutate({
                              jobId: selectedId,
                              level: "checksum",
                            })
                          }
                          disabled={recheckMutation.isPending}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
                        >
                          <Check className="h-3.5 w-3.5" /> Recheck L2 (BLAKE3)
                        </button>
                      </>
                    )}
                  {effectiveStatus === "completed" &&
                    activeJob?.job_type === "backup" &&
                    typeof activeJob.summary?.id === "string" && (
                      <button
                        type="button"
                        onClick={async () => {
                          const archiveId = String(activeJob.summary?.id);
                          const fileName =
                            typeof activeJob.summary?.file_name === "string"
                              ? activeJob.summary.file_name
                              : `otdb_backup_${archiveId.slice(0, 8)}.tar.gz`;
                          const blob = await api.downloadBackup(archiveId);
                          const url = URL.createObjectURL(blob);
                          const link = document.createElement("a");
                          link.href = url;
                          link.download = fileName;
                          document.body.appendChild(link);
                          link.click();
                          link.remove();
                          URL.revokeObjectURL(url);
                        }}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500"
                      >
                        <Download className="h-3.5 w-3.5" /> Download Archive
                      </button>
                    )}
                </div>
              </div>

              {/* Per-Table Checkpoints */}
              {(() => {
                const resolvedCheckpoints = [...checkpoints]
                  .map((cp) => {
                    const live = sse.progressByTable[cp.table_name];
                    const rowsDone = live?.rows_processed ?? cp.rows_processed;
                    const totalEst =
                      live?.rows_total_estimate ?? cp.rows_total_estimate;
                    const status =
                      cp.status === "completed"
                        ? "completed"
                        : live?.status ?? cp.status;
                    return { cp, live, rowsDone, totalEst, status };
                  })
                  .sort(
                    (a, b) =>
                      CHECKPOINT_SORT_ORDER[a.status] -
                      CHECKPOINT_SORT_ORDER[b.status]
                  );

                const completedCount = resolvedCheckpoints.filter(
                  (x) => x.status === "completed"
                ).length;
                const failedCount = resolvedCheckpoints.filter(
                  (x) => x.status === "failed"
                ).length;
                const activeCount = resolvedCheckpoints.filter(
                  (x) => x.status === "copying" || x.status === "verifying"
                ).length;
                const pendingCount = resolvedCheckpoints.filter(
                  (x) => x.status === "pending"
                ).length;
                const totalRowsCopied = resolvedCheckpoints.reduce(
                  (sum, x) => sum + x.rowsDone,
                  0
                );
                const totalRowsEst = resolvedCheckpoints.reduce(
                  (sum, x) => sum + (x.totalEst ?? 0),
                  0
                );
                const hasRowEst = resolvedCheckpoints.some(
                  (x) => x.totalEst != null
                );

                return (
                  <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                        Table Checkpoints ({formatNumber(checkpoints.length)})
                      </h3>
                      <div className="flex flex-wrap items-center gap-2 text-[11px] font-medium">
                        <span className="rounded bg-emerald-500/15 px-2 py-0.5 text-emerald-300">
                          Copied: {formatNumber(completedCount)}
                        </span>
                        <span
                          className={`rounded px-2 py-0.5 ${
                            failedCount > 0
                              ? "bg-rose-500/20 text-rose-300"
                              : "bg-slate-800 text-slate-400"
                          }`}
                        >
                          Failed: {formatNumber(failedCount)}
                        </span>
                        {activeCount > 0 && (
                          <span className="rounded bg-indigo-500/20 px-2 py-0.5 text-indigo-300">
                            Active: {formatNumber(activeCount)}
                          </span>
                        )}
                        {pendingCount > 0 && (
                          <span className="rounded bg-slate-800 px-2 py-0.5 text-slate-300">
                            Pending: {formatNumber(pendingCount)}
                          </span>
                        )}
                        <span className="rounded bg-slate-800/80 px-2 py-0.5 font-mono text-slate-300">
                          Rows: {formatNumber(totalRowsCopied)}
                          {hasRowEst ? ` / ${formatNumber(totalRowsEst)}` : ""}
                        </span>
                      </div>
                    </div>
                    <div className="space-y-2.5">
                      {resolvedCheckpoints.map(
                        ({ cp, live, rowsDone, totalEst, status }) => {
                          const pct =
                            status === "completed"
                              ? 100
                              : totalEst && totalEst > 0
                                ? Math.min(
                                    99,
                                    Math.round((rowsDone / totalEst) * 100)
                                  )
                                : 0;

                          return (
                            <div
                              key={cp.table_name}
                              className="rounded-lg border border-slate-800 bg-slate-950/60 p-3"
                            >
                              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                <span className="font-mono font-semibold text-white">
                                  {cp.table_name}
                                </span>
                                <div className="flex items-center gap-3 text-[11px] text-slate-400">
                                  <span>
                                    {formatNumber(rowsDone)}
                                    {totalEst != null
                                      ? ` / ${formatNumber(totalEst)}`
                                      : ""}{" "}
                                    rows
                                  </span>
                                  {live && live.rows_per_sec > 0 && (
                                    <span>
                                      {formatInteger(live.rows_per_sec)} rows/s
                                    </span>
                                  )}
                                  {live?.eta_seconds != null &&
                                    live.eta_seconds > 0 && (
                                      <span>
                                        ETA {formatNumber(live.eta_seconds)}s
                                      </span>
                                    )}
                                  <span className="uppercase text-indigo-300">
                                    {status}
                                  </span>
                                </div>
                              </div>
                              <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                                <div
                                  className={`h-full transition-all ${
                                    status === "completed"
                                      ? "bg-emerald-500"
                                      : "bg-indigo-500"
                                  }`}
                                  style={{ width: `${pct}%` }}
                                />
                              </div>
                            </div>
                          );
                        }
                      )}
                    </div>
                  </div>
                );
              })()}

              {/* Level-1 / Level-2 Recheck Diff Report */}
              {activeJob?.job_type === "recheck" &&
                activeJob.summary &&
                Array.isArray((activeJob.summary as unknown as RecheckReport).tables) && (() => {
                  const report = activeJob.summary as unknown as RecheckReport;
                  return (
                    <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4 space-y-3">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                          Data Recheck Report ({report.level === "checksum" ? "Level 2 · BLAKE3" : "Level 1 · COUNT(*)"})
                        </h3>
                        <span
                          className={`rounded px-2 py-0.5 text-[11px] font-semibold ${
                            report.all_passed
                              ? "bg-emerald-500/20 text-emerald-300"
                              : "bg-rose-500/20 text-rose-300"
                          }`}
                        >
                          {report.all_passed
                            ? `All ${formatNumber(report.tables_checked)} tables verified`
                            : `${formatNumber(report.tables_failed)} of ${formatNumber(report.tables_checked)} tables mismatched`}
                        </span>
                      </div>

                      <div className="space-y-2">
                        {report.tables.map((t) => (
                          <div
                            key={t.source_table}
                            className="rounded-lg border border-slate-800 bg-slate-950/60 p-3 space-y-2"
                          >
                            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                              <span className="font-mono font-semibold text-white">
                                {t.source_table} → {t.target_table}
                              </span>
                              <div className="flex flex-wrap items-center gap-2 text-[11px]">
                                <span className="font-mono text-slate-300">
                                  src: {formatNumber(t.source_count)} / dst: {formatNumber(t.target_count)}
                                </span>
                                <span
                                  className={`rounded px-1.5 py-0.5 font-medium ${
                                    t.passed
                                      ? "bg-emerald-500/15 text-emerald-300"
                                      : "bg-rose-500/20 text-rose-300"
                                  }`}
                                >
                                  {t.passed ? "PASSED" : "MISMATCH"}
                                </span>
                              </div>
                            </div>
                            {t.note && (
                              <div className="text-[11px] text-amber-300">{t.note}</div>
                            )}
                            {t.sample_diffs.length > 0 && (
                              <div className="space-y-1.5 pt-1">
                                <div className="text-[11px] font-medium text-rose-300">
                                  Mismatched PKs ({formatNumber(t.mismatched_rows_total)} total, showing {formatNumber(t.sample_diffs.length)}):
                                </div>
                                {t.sample_diffs.slice(0, 20).map((d, idx) => (
                                  <div
                                    key={idx}
                                    className="rounded border border-rose-500/20 bg-slate-900 p-2 font-mono text-[11px] text-slate-300"
                                  >
                                    <div>
                                      <span className="text-rose-300">{d.reason}</span> · PK:{" "}
                                      {JSON.stringify(d.pk)}
                                    </div>
                                    {d.column_diffs.length > 0 && (
                                      <div className="mt-1 text-[10px] text-slate-400">
                                        {d.column_diffs
                                          .map(
                                            (cd) =>
                                              `${cd.column}: ${JSON.stringify(cd.source_value)} ≠ ${JSON.stringify(cd.target_value)}`
                                          )
                                          .join(" | ")}
                                      </div>
                                    )}
                                  </div>
                                ))}
                              </div>
                            )}
                          </div>
                        ))}
                      </div>
                    </div>
                  );
                })()}

              {/* Failed & Skipped Items (shown after process completion) */}
              {showFailedItems && (
                <div className="rounded-xl border border-rose-500/40 bg-rose-950/20 p-4 space-y-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h3 className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-rose-300">
                      <AlertTriangle className="h-4 w-4" />
                      Failed &amp; Skipped Items ({formatNumber(failedItems.length)})
                    </h3>
                    <span className="text-[11px] text-rose-300/80">
                      Auto-retried 3 times before skipping
                    </span>
                  </div>
                  <div className="space-y-3">
                    {failedItems.map((item, idx) => (
                      <div
                        key={`${item.phase}-${item.target}-${idx}`}
                        className="rounded-lg border border-rose-500/30 bg-slate-950/80 p-3 space-y-2"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                          <div className="flex items-center gap-2">
                            <span className="font-mono font-semibold text-white">
                              {item.target}
                            </span>
                            <span className="rounded bg-rose-500/20 px-2 py-0.5 text-[10px] font-semibold uppercase text-rose-300">
                              {item.phase}
                            </span>
                            <span className="text-[11px] text-slate-400">
                              Attempts: {formatNumber(item.attempts)}
                            </span>
                          </div>
                          <button
                            type="button"
                            onClick={() => {
                              void navigator.clipboard.writeText(item.raw_query);
                              setCopiedQueryIdx(idx);
                              window.setTimeout(() => {
                                setCopiedQueryIdx((curr) =>
                                  curr === idx ? null : curr
                                );
                              }, 1500);
                            }}
                            className="inline-flex items-center gap-1 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-[11px] font-medium text-slate-200 hover:bg-slate-800"
                          >
                            {copiedQueryIdx === idx ? (
                              <>
                                <Check className="h-3 w-3 text-emerald-400" />
                                Copied
                              </>
                            ) : (
                              <>
                                <Copy className="h-3 w-3" />
                                Copy Query
                              </>
                            )}
                          </button>
                        </div>
                        <div className="text-xs text-rose-300">{item.error}</div>
                        <pre className="max-h-48 overflow-auto rounded border border-slate-800 bg-slate-900/90 p-2.5 font-mono text-[11px] text-slate-200 whitespace-pre-wrap break-all">
                          {item.raw_query}
                        </pre>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* Streaming Log Console */}
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                  Execution Logs ({formatNumber(logs.length)})
                </h3>
                <div className="mt-2 max-h-72 space-y-1 overflow-y-auto rounded-lg border border-slate-800 bg-slate-950 p-3 font-mono text-[11px]">
                  {logs.map((l) => (
                    <div key={l.id} className="flex gap-2">
                      <span className="shrink-0 text-slate-500">
                        {new Date(l.created_at).toLocaleTimeString()}
                      </span>
                      <span
                        className={`shrink-0 uppercase ${
                          l.level === "error"
                            ? "text-rose-400"
                            : l.level === "warn"
                              ? "text-amber-400"
                              : "text-emerald-400"
                        }`}
                      >
                        [{l.phase}]
                      </span>
                      {l.table_name && (
                        <span className="shrink-0 text-indigo-300">
                          {l.table_name}:
                        </span>
                      )}
                      <span className="text-slate-200">{l.message}</span>
                    </div>
                  ))}
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
