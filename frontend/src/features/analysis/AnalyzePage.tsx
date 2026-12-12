import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  Activity,
  AlertCircle,
  BarChart3,
  Clock,
  Info,
  Play,
  Trash2,
  Wrench,
} from "lucide-react";
import { PageHeader } from "../../components/layout/PageHeader";
import { api } from "../../lib/apiClient";
import { formatBytes, formatInteger } from "../../lib/formatNumber";
import type { AnalysisReport, ConnectionPublic } from "../../types/api";
import { OptimizationActionsModal } from "./OptimizationActionsModal";

export function AnalyzePage() {
  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const [selectedConnId, setSelectedConnId] = useState<string>("");
  const [selectedDatabase, setSelectedDatabase] = useState<string>("");
  const [sampleDataCheck, setSampleDataCheck] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [activeReport, setActiveReport] = useState<AnalysisReport | null>(null);
  const [modalAction, setModalAction] = useState<{
    title: string;
    sql: string;
    lockRisk: string;
  } | null>(null);

  useEffect(() => {
    if (!selectedConnId && connections.length > 0 && connections[0]) {
      setSelectedConnId(connections[0].id);
    }
  }, [connections, selectedConnId]);

  const selectedConn: ConnectionPublic | undefined = connections.find(
    (c) => c.id === selectedConnId
  );

  const schemaQuery = useQuery({
    queryKey: ["schema", selectedConnId],
    queryFn: () => api.getSchema(selectedConnId),
    enabled: Boolean(selectedConnId),
  });

  const availableDatabases = schemaQuery.data?.available_databases ?? [];

  useEffect(() => {
    if (!schemaQuery.data) return;
    const defaultDb =
      schemaQuery.data.database_name || schemaQuery.data.available_databases[0] || "";
    if (!selectedDatabase && defaultDb) {
      setSelectedDatabase(defaultDb);
    }
  }, [schemaQuery.data, selectedDatabase]);

  const {
    data: history = [],
    refetch: refetchHistory,
  } = useQuery({
    queryKey: ["analysis-reports", selectedConnId],
    queryFn: () => api.listAnalysisReports(selectedConnId, 20),
    enabled: Boolean(selectedConnId),
  });

  const handleRunAnalysis = async () => {
    if (!selectedConnId) return;
    setRunning(true);
    setError(null);
    try {
      const report = await api.analyzeConnection(selectedConnId, {
        database_name: selectedDatabase || undefined,
        include_sample_data_check: sampleDataCheck,
      });
      setActiveReport(report);
      void refetchHistory();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Analysis failed");
    } finally {
      setRunning(false);
    }
  };

  const handleLoadReport = async (reportId: string) => {
    if (!selectedConnId) return;
    setError(null);
    try {
      const report = await api.getAnalysisReport(selectedConnId, reportId);
      setActiveReport(report);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load report");
    }
  };

  const handleDeleteReport = async (reportId: string) => {
    if (!selectedConnId) return;
    try {
      await api.deleteAnalysisReport(selectedConnId, reportId);
      if (activeReport?.id === reportId) {
        setActiveReport(null);
      }
      void refetchHistory();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to delete report");
    }
  };

  const scoreColor = (score: number) => {
    if (score >= 85) return "text-emerald-400";
    if (score >= 60) return "text-amber-400";
    return "text-rose-400";
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={BarChart3}
        title="Database Health, Storage & Bloat Analysis"
        subtitle="Inspect table/index sizes, dead-tuple fragmentation, stale statistics, and historical health snapshots"
        actions={
          <>
            <select
              value={selectedConnId}
              onChange={(e) => {
                setSelectedConnId(e.target.value);
                setSelectedDatabase("");
                setActiveReport(null);
              }}
              className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
              {connections.length === 0 && <option value="">No connections</option>}
              {connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine})
                </option>
              ))}
            </select>

            <select
              value={selectedDatabase}
              onChange={(e) => {
                setSelectedDatabase(e.target.value);
                setActiveReport(null);
              }}
              disabled={!selectedConnId || schemaQuery.isLoading}
              aria-label="Target database"
              className="min-w-[160px] rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none disabled:opacity-50"
            >
              {schemaQuery.isLoading ? (
                <option value="">Loading databases...</option>
              ) : availableDatabases.length > 0 ? (
                availableDatabases.map((db) => (
                  <option key={db} value={db}>
                    {db}
                  </option>
                ))
              ) : schemaQuery.data?.database_name ? (
                <option value={schemaQuery.data.database_name}>
                  {schemaQuery.data.database_name}
                </option>
              ) : (
                <option value="">Select database</option>
              )}
            </select>

            <label className="flex items-center gap-1.5 text-xs text-slate-300">
              <input
                type="checkbox"
                checked={sampleDataCheck}
                onChange={(e) => setSampleDataCheck(e.target.checked)}
                className="rounded border-slate-700 bg-slate-900 text-indigo-500"
              />
              Sample duplicate rows
            </label>

            <button
              type="button"
              disabled={!selectedConnId || running}
              onClick={handleRunAnalysis}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {running ? "Analyzing..." : "Run Analysis"}
            </button>
          </>
        }
      />

      <div className="flex-1 overflow-y-auto p-4 md:p-6">

      {error && (
        <div className="mb-4 flex items-center gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
          <AlertCircle className="h-4 w-4 shrink-0 text-rose-400" />
          <span>{error}</span>
        </div>
      )}

      {activeReport ? (
        <div className="space-y-5">
          {/* Health Scorecard */}
          <div className="grid grid-cols-2 gap-3 md:grid-cols-5">
            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-[11px] font-medium uppercase tracking-wider text-slate-400">
                Overall Health
              </div>
              <div className={`mt-1 text-2xl font-bold ${scoreColor(activeReport.health_score)}`}>
                {activeReport.health_score}
                <span className="text-xs font-normal text-slate-500"> / 100</span>
              </div>
              <div className="mt-1 text-[11px] text-slate-400">
                {activeReport.database_name} ({activeReport.engine})
              </div>
            </div>

            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-[11px] font-medium uppercase tracking-wider text-slate-400">
                Index / Storage / Schema
              </div>
              <div className="mt-1.5 flex items-baseline gap-2 text-sm font-semibold text-slate-100">
                <span className={scoreColor(activeReport.summary.index_health_score)}>
                  {activeReport.summary.index_health_score}
                </span>
                <span className="text-slate-600">/</span>
                <span className={scoreColor(activeReport.summary.storage_health_score)}>
                  {activeReport.summary.storage_health_score}
                </span>
                <span className="text-slate-600">/</span>
                <span className={scoreColor(activeReport.summary.schema_health_score)}>
                  {activeReport.summary.schema_health_score}
                </span>
              </div>
              <div className="mt-1 text-[11px] text-slate-400">
                {formatInteger(activeReport.summary.total_tables)}{" "}
                {activeReport.summary.total_tables === 1 ? "table" : "tables"} ·{" "}
                {formatInteger(activeReport.summary.total_indexes)}{" "}
                {activeReport.summary.total_indexes === 1 ? "index" : "indexes"}
              </div>
            </div>

            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-[11px] font-medium uppercase tracking-wider text-slate-400">
                Data Footprint
              </div>
              <div className="mt-1 text-lg font-semibold text-white">
                {formatBytes(activeReport.summary.total_data_bytes)}
              </div>
              <div className="mt-1 text-[11px] text-slate-400">
                Indexes: {formatBytes(activeReport.summary.total_index_bytes)}
              </div>
            </div>

            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-[11px] font-medium uppercase tracking-wider text-slate-400">
                Findings
              </div>
              <div className="mt-1.5 flex items-center gap-2 text-xs font-semibold">
                <span className="rounded bg-rose-500/15 px-1.5 py-0.5 text-rose-300">
                  {activeReport.summary.critical_count} Crit
                </span>
                <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-amber-300">
                  {activeReport.summary.warning_count} Warn
                </span>
                <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-sky-300">
                  {activeReport.summary.info_count} Info
                </span>
              </div>
              <div className="mt-1 text-[11px] text-slate-400">
                See Redundancy tab for index details
              </div>
            </div>

            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="text-[11px] font-medium uppercase tracking-wider text-slate-400">
                Snapshot Time
              </div>
              <div className="mt-1.5 flex items-center gap-1.5 text-xs font-medium text-slate-200">
                <Clock className="h-3.5 w-3.5 text-slate-400" />
                {new Date(activeReport.created_at).toLocaleString()}
              </div>
            </div>
          </div>

          {/* Capability Notices */}
          {activeReport.summary.capability_notices.length > 0 && (
            <div className="rounded-xl border border-slate-800 bg-slate-900/40 p-3.5">
              <div className="mb-2 flex items-center gap-1.5 text-xs font-semibold text-slate-300">
                <Info className="h-3.5 w-3.5 text-indigo-400" />
                Telemetry Capabilities
              </div>
              <div className="grid gap-1.5 md:grid-cols-2">
                {activeReport.summary.capability_notices.map((n) => (
                  <div
                    key={n.capability}
                    className={`flex items-center gap-2 rounded-md border px-2.5 py-1.5 text-[11px] ${
                      n.available
                        ? "border-emerald-500/20 bg-emerald-500/5 text-emerald-300"
                        : "border-amber-500/20 bg-amber-500/5 text-amber-300"
                    }`}
                  >
                    <span className="font-mono font-semibold">{n.capability}:</span>
                    <span className="text-slate-300">{n.message}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Storage & Bloat Table */}
          <div className="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/50">
            <div className="flex items-center justify-between border-b border-slate-800 px-4 py-3">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                Table Storage, Bloat & Scan Telemetry
              </h2>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full text-left text-xs">
                <thead className="border-b border-slate-800 bg-slate-950/60 text-[11px] uppercase text-slate-400">
                  <tr>
                    <th className="px-4 py-2.5">Table</th>
                    <th className="px-3 py-2.5 text-right">Rows (Est)</th>
                    <th className="px-3 py-2.5 text-right">Data Size</th>
                    <th className="px-3 py-2.5 text-right">Index Size</th>
                    <th className="px-3 py-2.5 text-right">Bloat %</th>
                    <th className="px-3 py-2.5 text-right">Seq / Idx Scans</th>
                    <th className="px-3 py-2.5">Last Analyzed</th>
                    <th className="px-3 py-2.5 text-right">Score</th>
                    <th className="px-3 py-2.5 text-right">Action</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-800/70">
                  {activeReport.summary.table_metrics.map((m) => (
                    <tr key={`${m.schema}.${m.table}`} className="hover:bg-slate-800/30">
                      <td className="px-4 py-2 font-mono text-slate-200">
                        {m.schema ? `${m.schema}.${m.table}` : m.table}
                      </td>
                      <td className="px-3 py-2 text-right text-slate-300">
                        {m.row_count_estimate != null
                          ? formatInteger(m.row_count_estimate)
                          : "—"}
                      </td>
                      <td className="px-3 py-2 text-right text-slate-300">
                        {m.data_bytes != null ? formatBytes(m.data_bytes) : "—"}
                      </td>
                      <td className="px-3 py-2 text-right text-slate-300">
                        {m.index_bytes != null ? formatBytes(m.index_bytes) : "—"}
                      </td>
                      <td className="px-3 py-2 text-right">
                        {m.bloat_pct != null ? (
                          <span
                            className={
                              m.bloat_pct >= 20 ? "font-semibold text-amber-400" : "text-slate-300"
                            }
                          >
                            {m.bloat_pct.toFixed(1)}%
                          </span>
                        ) : (
                          "—"
                        )}
                      </td>
                      <td className="px-3 py-2 text-right text-slate-400">
                        {m.seq_scans != null || m.idx_scans != null
                          ? `${formatInteger(m.seq_scans ?? 0)} / ${formatInteger(m.idx_scans ?? 0)}`
                          : "—"}
                      </td>
                      <td className="px-3 py-2 text-slate-400">
                        {m.last_analyzed_at ?? "Never / Unknown"}
                      </td>
                      <td className={`px-3 py-2 text-right font-semibold ${scoreColor(m.health_score)}`}>
                        {m.health_score}
                      </td>
                      <td className="px-3 py-2 text-right">
                        <button
                          type="button"
                          onClick={() => {
                            const tbl = m.schema && activeReport.engine !== "sqlite"
                              ? `${m.schema}.${m.table}`
                              : m.table;
                            const sql =
                              activeReport.engine === "postgres"
                                ? `ANALYZE ${tbl};`
                                : activeReport.engine === "sqlite"
                                  ? `ANALYZE ${m.table};`
                                  : `ANALYZE TABLE ${tbl};`;
                            setModalAction({
                              title: `Analyze Table '${m.table}'`,
                              sql,
                              lockRisk: "none",
                            });
                          }}
                          className="inline-flex items-center gap-1 rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-300 hover:border-indigo-500/50 hover:text-white"
                        >
                          <Wrench className="h-3 w-3" /> Analyze
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      ) : (
        <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-800 bg-slate-900/30 py-12 text-center">
          <Activity className="h-8 w-8 text-slate-600" />
          <p className="mt-2 text-sm font-medium text-slate-300">
            Select a connection and click &ldquo;Run Analysis&rdquo;
          </p>
          <p className="mt-1 max-w-md text-xs text-slate-500">
            OTDB will introspect schema, collect engine storage/bloat telemetry, and store a snapshot in analysis history.
          </p>
        </div>
      )}

      {/* Historical Reports */}
      <div className="mt-6 rounded-xl border border-slate-800 bg-slate-900/40 p-4">
        <h2 className="mb-3 text-xs font-semibold uppercase tracking-wider text-slate-300">
          Saved Analysis Snapshots
        </h2>
        {history.length === 0 ? (
          <p className="text-xs text-slate-500">No saved snapshots for this connection yet.</p>
        ) : (
          <div className="space-y-2">
            {history.map((item) => (
              <div
                key={item.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-800 bg-slate-950/60 px-3 py-2 text-xs"
              >
                <div className="flex items-center gap-3">
                  <span className={`font-bold ${scoreColor(item.health_score)}`}>
                    {item.health_score}/100
                  </span>
                  <span className="font-medium text-slate-200">
                    {item.database_name ?? "default"}
                  </span>
                  <span className="text-slate-400">
                    {formatInteger(item.findings_count)}{" "}
                    {item.findings_count === 1 ? "finding" : "findings"}
                  </span>
                  <span className="text-slate-500">
                    {new Date(item.created_at).toLocaleString()}
                  </span>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => handleLoadReport(item.id)}
                    className="rounded border border-slate-700 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-800"
                  >
                    View
                  </button>
                  <button
                    type="button"
                    onClick={() => handleDeleteReport(item.id)}
                    className="rounded border border-slate-800 p-1 text-slate-400 hover:border-rose-500/40 hover:text-rose-300"
                    title="Delete snapshot"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {modalAction && selectedConn && (
        <OptimizationActionsModal
          open={Boolean(modalAction)}
          onClose={() => setModalAction(null)}
          connectionId={selectedConn.id}
          connectionName={selectedConn.name}
          databaseName={selectedDatabase || undefined}
          engine={selectedConn.engine}
          isReadOnly={selectedConn.is_read_only}
          title={modalAction.title}
          sql={modalAction.sql}
          lockRisk={modalAction.lockRisk}
          onExecuted={() => void handleRunAnalysis()}
        />
      )}
      </div>
    </div>
  );
}
