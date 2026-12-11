import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  ChevronRight,
  Lock,
  Play,
  ShieldAlert,
  Wrench,
} from "lucide-react";
import { PageHeader } from "../../components/layout/PageHeader";
import { ApiError, api } from "../../lib/apiClient";
import type { ConnectionPublic, ExplainNode, ExplainResponse } from "../../types/api";
import { OptimizationActionsModal } from "./OptimizationActionsModal";

function ExplainTreeNode({ node, depth = 0 }: { node: ExplainNode; depth?: number }) {
  return (
    <div className={depth > 0 ? "ml-5 border-l border-slate-800 pl-3" : ""}>
      <div className="my-1.5 rounded-lg border border-slate-800 bg-slate-950/70 px-3 py-2 text-xs">
        <div className="flex flex-wrap items-center gap-2">
          <ChevronRight className="h-3.5 w-3.5 text-indigo-400" />
          <span className="font-semibold text-white">{node.operation}</span>
          {node.relation && (
            <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[11px] text-indigo-300">
              {node.relation}
            </span>
          )}
          {node.total_cost != null && (
            <span className="text-[11px] text-slate-400">
              Cost: {node.startup_cost ?? 0}..{node.total_cost}
            </span>
          )}
          {node.plan_rows != null && (
            <span className="text-[11px] text-slate-400">Est. Rows: {node.plan_rows}</span>
          )}
          {node.actual_time_ms != null && (
            <span className="text-[11px] text-emerald-400">
              Actual: {node.actual_time_ms.toFixed(2)} ms
            </span>
          )}
          {node.actual_rows != null && (
            <span className="text-[11px] text-emerald-300">
              Actual Rows: {node.actual_rows}
            </span>
          )}
        </div>
        {node.detail && (
          <div className="mt-1 font-mono text-[11px] text-slate-400">{node.detail}</div>
        )}
      </div>
      {node.children.map((child, idx) => (
        <ExplainTreeNode key={`${child.operation}-${idx}`} node={child} depth={depth + 1} />
      ))}
    </div>
  );
}

export function OptimizePage() {
  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const [selectedConnId, setSelectedConnId] = useState<string>("");
  const [selectedDatabase, setSelectedDatabase] = useState<string>("");
  const [selectedTable, setSelectedTable] = useState<string>("");
  const [sql, setSql] = useState<string>("SELECT * FROM users LIMIT 50;");
  const [analyzeMode, setAnalyzeMode] = useState(false);
  const [running, setRunning] = useState(false);
  const [needsConfirm, setNeedsConfirm] = useState(false);
  const [confirmMessage, setConfirmMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [explainResult, setExplainResult] = useState<ExplainResponse | null>(null);
  const [showRaw, setShowRaw] = useState(false);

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
  const availableTables = (schemaQuery.data?.namespaces ?? []).flatMap((ns) =>
    ns.tables.map((t) => ({
      label: ns.name && selectedConn?.engine === "postgres" ? `${ns.name}.${t.name}` : t.name,
      value: ns.name && selectedConn?.engine === "postgres" ? `${ns.name}.${t.name}` : t.name,
    }))
  );

  useEffect(() => {
    if (!schemaQuery.data) return;
    const defaultDb =
      schemaQuery.data.database_name || schemaQuery.data.available_databases[0] || "";
    if (!selectedDatabase && defaultDb) {
      setSelectedDatabase(defaultDb);
    }
  }, [schemaQuery.data, selectedDatabase]);

  useEffect(() => {
    if (availableTables.length === 0) {
      setSelectedTable("");
      return;
    }
    if (!availableTables.some((t) => t.value === selectedTable)) {
      setSelectedTable(availableTables[0]?.value ?? "");
    }
  }, [availableTables, selectedTable]);

  const runExplain = async (confirmDestructive: boolean) => {
    if (!selectedConnId || !sql.trim()) return;
    setRunning(true);
    setError(null);
    try {
      const res = await api.explainQuery({
        connection_id: selectedConnId,
        database_name: selectedDatabase || undefined,
        sql,
        analyze: analyzeMode,
        confirm_destructive: confirmDestructive,
      });
      setNeedsConfirm(false);
      setConfirmMessage(null);
      setExplainResult(res);
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        setNeedsConfirm(true);
        setConfirmMessage(err.message);
      } else {
        setError(err instanceof Error ? err.message : "EXPLAIN failed");
      }
    } finally {
      setRunning(false);
    }
  };

  const targetTableSql = selectedTable || "table_name";

  const quickActions = selectedConn
    ? selectedConn.engine === "postgres"
      ? [
          {
            title: "Update Planner Stats (ANALYZE)",
            sql: selectedTable ? `ANALYZE ${targetTableSql};` : "ANALYZE;",
            lockRisk: "none",
          },
          {
            title: "Reclaim Dead Tuples (VACUUM ANALYZE)",
            sql: selectedTable ? `VACUUM ANALYZE ${targetTableSql};` : "VACUUM ANALYZE;",
            lockRisk: "low",
          },
          {
            title: "Full Table Rewrite (VACUUM FULL — Blocking)",
            sql: selectedTable ? `VACUUM FULL ${targetTableSql};` : "VACUUM FULL;",
            lockRisk: "high",
          },
        ]
      : selectedConn.engine === "sqlite"
        ? [
            {
              title: "Update Planner Stats (ANALYZE)",
              sql: selectedTable ? `ANALYZE ${targetTableSql};` : "ANALYZE;",
              lockRisk: "none",
            },
            { title: "Run PRAGMA optimize", sql: "PRAGMA optimize;", lockRisk: "none" },
            { title: "Compact Database File (VACUUM)", sql: "VACUUM;", lockRisk: "high" },
          ]
        : [
            {
              title: "Update Table Stats (ANALYZE TABLE)",
              sql: `ANALYZE TABLE ${targetTableSql};`,
              lockRisk: "none",
            },
            {
              title: "Rebuild & Defragment (OPTIMIZE TABLE)",
              sql: `OPTIMIZE TABLE ${targetTableSql};`,
              lockRisk: "high",
            },
          ]
    : [];

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={Wrench}
        title="Query EXPLAIN & Optimization Advisor"
        subtitle="Inspect multi-dialect execution plans (with automatic ROLLBACK on DML) and run lock-aware maintenance"
        actions={
          <>
            <select
              value={selectedConnId}
              onChange={(e) => {
                setSelectedConnId(e.target.value);
                setSelectedDatabase("");
                setExplainResult(null);
              }}
              className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
              {connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine})
                </option>
              ))}
            </select>

            <select
              value={selectedDatabase}
              onChange={(e) => setSelectedDatabase(e.target.value)}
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

            {selectedConn?.is_read_only && (
              <span className="inline-flex items-center gap-1 rounded-full border border-amber-500/40 bg-amber-500/10 px-2.5 py-1 text-[11px] font-medium text-amber-300">
                <Lock className="h-3 w-3" /> Read-Only
              </span>
            )}
          </>
        }
      />

      <div className="flex-1 space-y-5 overflow-y-auto p-4 md:p-6">
        {/* Not Tested Yet Alert */}
        <div className="flex items-center gap-2.5 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200">
          <AlertTriangle className="h-4 w-4 shrink-0 text-amber-400" />
          <span>
            <strong className="font-semibold text-amber-300">Not Tested Yet:</strong>{" "}
            Query EXPLAIN &amp; Optimization actions have not been end-to-end tested against live databases yet. Please review the generated SQL and lock-risk warnings before executing on your target database.
          </span>
        </div>

        <div className="grid gap-5 lg:grid-cols-3">
        {/* EXPLAIN Plan Viewer */}
        <div className="space-y-4 lg:col-span-2">
          <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
            <div className="mb-2 flex items-center justify-between">
              <span className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                Explain Plan Analyzer
              </span>
              <label className="flex items-center gap-1.5 text-xs text-slate-300">
                <input
                  type="checkbox"
                  checked={analyzeMode}
                  onChange={(e) => {
                    setAnalyzeMode(e.target.checked);
                    setNeedsConfirm(false);
                  }}
                  className="rounded border-slate-700 bg-slate-900 text-indigo-500"
                />
                EXPLAIN ANALYZE (executes inside ROLLBACK)
              </label>
            </div>

            <textarea
              value={sql}
              onChange={(e) => {
                setSql(e.target.value);
                setNeedsConfirm(false);
              }}
              rows={5}
              spellCheck={false}
              className="w-full rounded-lg border border-slate-700 bg-slate-950 p-3 font-mono text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
              placeholder="Paste a SELECT / UPDATE / DELETE query to inspect its execution plan..."
            />

            <div className="mt-3 flex flex-wrap items-center justify-between gap-2">
              <span className="text-[11px] text-slate-400">
                {selectedConn ? `Dialect: ${selectedConn.engine.toUpperCase()}` : ""}
              </span>
              {needsConfirm ? (
                <button
                  type="button"
                  disabled={running}
                  onClick={() => runExplain(true)}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-amber-500"
                >
                  <ShieldAlert className="h-3.5 w-3.5" />
                  Confirm EXPLAIN ANALYZE (ROLLBACK)
                </button>
              ) : (
                <button
                  type="button"
                  disabled={!selectedConnId || running || !sql.trim()}
                  onClick={() => runExplain(false)}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
                >
                  <Play className="h-3.5 w-3.5" />
                  {running ? "Running..." : "Run EXPLAIN"}
                </button>
              )}
            </div>

            {needsConfirm && confirmMessage && (
              <div className="mt-3 rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-200">
                {confirmMessage}
              </div>
            )}

            {error && (
              <div className="mt-3 flex items-center gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
                <AlertTriangle className="h-4 w-4 shrink-0 text-rose-400" />
                <span>{error}</span>
              </div>
            )}
          </div>

          {explainResult && (
            <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
              <div className="mb-3 flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 pb-2.5">
                <div className="text-xs font-semibold text-white">
                  Execution Plan{" "}
                  {explainResult.rolled_back && (
                    <span className="ml-2 rounded bg-emerald-500/15 px-2 py-0.5 text-[10px] text-emerald-300">
                      ROLLED BACK
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => setShowRaw((v) => !v)}
                  className="rounded border border-slate-700 px-2.5 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                >
                  {showRaw ? "Tree View" : "Raw Output"}
                </button>
              </div>

              {explainResult.warnings.length > 0 && (
                <div className="mb-3 space-y-1.5 rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-200">
                  {explainResult.warnings.map((w) => (
                    <div key={w} className="flex items-start gap-2">
                      <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />
                      <span>{w}</span>
                    </div>
                  ))}
                </div>
              )}

              {showRaw ? (
                <pre className="max-h-96 overflow-auto rounded-lg bg-slate-950 p-3 font-mono text-[11px] text-slate-200">
                  {explainResult.raw_output}
                </pre>
              ) : (
                <div>
                  {explainResult.nodes.map((n, idx) => (
                    <ExplainTreeNode key={`${n.operation}-${idx}`} node={n} />
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Maintenance & Remediation Panel */}
        <div className="space-y-4">
          <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
            <h2 className="mb-1 text-xs font-semibold uppercase tracking-wider text-slate-300">
              Maintenance &amp; Optimization Actions
            </h2>
            <p className="mb-3 text-[11px] text-slate-400">
              Select a table to run statistics updates or defragmentation. High-lock actions require a confirmation step.
            </p>
            {availableTables.length > 0 && (
              <div className="mb-3">
                <label className="mb-1 block text-[11px] font-medium text-slate-400">
                  Target Table
                </label>
                <select
                  value={selectedTable}
                  onChange={(e) => setSelectedTable(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
                >
                  {availableTables.map((t) => (
                    <option key={t.value} value={t.value}>
                      {t.label}
                    </option>
                  ))}
                </select>
              </div>
            )}
            <div className="space-y-2.5">
              {quickActions.map((act) => (
                <button
                  key={act.title}
                  type="button"
                  onClick={() => setModalAction(act)}
                  className="flex w-full items-center justify-between rounded-lg border border-slate-800 bg-slate-950/70 px-3 py-2.5 text-left text-xs transition-colors hover:border-indigo-500/40 hover:bg-slate-900"
                >
                  <div>
                    <div className="font-medium text-slate-200">{act.title}</div>
                    <div className="mt-0.5 font-mono text-[11px] text-slate-400">
                      {act.sql.replace(/\n/g, " ")}
                    </div>
                  </div>
                  <span
                    className={`ml-2 shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold uppercase ${
                      act.lockRisk === "high"
                        ? "bg-rose-500/15 text-rose-300"
                        : act.lockRisk === "low"
                          ? "bg-amber-500/15 text-amber-300"
                          : "bg-emerald-500/15 text-emerald-300"
                    }`}
                  >
                    {act.lockRisk}
                  </span>
                </button>
              ))}
            </div>
          </div>
        </div>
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
        />
      )}
      </div>
    </div>
  );
}
