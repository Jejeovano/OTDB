import { useMutation, useQuery } from "@tanstack/react-query";
import { AlertTriangle, Copy, Download, GitCompare, Search } from "lucide-react";
import { useState } from "react";
import { api } from "../../lib/apiClient";
import { formatNumber } from "../../lib/formatNumber";
import type { ConnectionPublic, DiffKind } from "../../types/api";

const DIFF_BADGE: Record<DiffKind, string> = {
  matched: "bg-emerald-500/15 text-emerald-300",
  modified: "bg-amber-500/15 text-amber-300",
  missing_in_target: "bg-sky-500/15 text-sky-300",
  extra_in_target: "bg-rose-500/15 text-rose-300",
};

export function SchemaDiffPanel({
  connections,
}: {
  connections: ConnectionPublic[];
}) {
  const [sourceId, setSourceId] = useState("");
  const [targetId, setTargetId] = useState("");
  const [sourceDatabase, setSourceDatabase] = useState("");
  const [targetDatabase, setTargetDatabase] = useState("");
  const [selectedTables, setSelectedTables] = useState<string[]>([]);
  const [tableFilter, setTableFilter] = useState("");
  const [copied, setCopied] = useState(false);

  const srcSchemaQuery = useQuery({
    queryKey: ["schema", sourceId, sourceDatabase],
    queryFn: () => api.getSchema(sourceId, sourceDatabase || null),
    enabled: Boolean(sourceId),
  });

  const dstSchemaQuery = useQuery({
    queryKey: ["schema", targetId, targetDatabase],
    queryFn: () => api.getSchema(targetId, targetDatabase || null),
    enabled: Boolean(targetId),
  });

  const availableTableNames = Array.from(
    new Set([
      ...(srcSchemaQuery.data?.namespaces.flatMap((ns) =>
        ns.tables.map((t) => t.name)
      ) ?? []),
      ...(dstSchemaQuery.data?.namespaces.flatMap((ns) =>
        ns.tables.map((t) => t.name)
      ) ?? []),
    ])
  ).sort();

  const diffMutation = useMutation({
    mutationFn: () =>
      api.computeSchemaDiff({
        source_connection_id: sourceId,
        target_connection_id: targetId,
        source_database: sourceDatabase || null,
        target_database: targetDatabase || null,
        tables: selectedTables,
      }),
  });

  const report = diffMutation.data;

  const copyScript = async () => {
    if (!report?.full_sync_script) return;
    await navigator.clipboard.writeText(report.full_sync_script);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };

  const downloadScript = () => {
    if (!report?.full_sync_script) return;
    const blob = new Blob([report.full_sync_script], { type: "text/sql" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "otdb_schema_sync.sql";
    a.click();
    URL.revokeObjectURL(url);
  };

  return (
    <div className="space-y-4">
      {/* Not Tested Yet Alert */}
      <div className="flex items-center gap-2.5 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200">
        <AlertTriangle className="h-4 w-4 shrink-0 text-amber-400" />
        <span>
          <strong className="font-semibold text-amber-300">Not Tested Yet:</strong>{" "}
          Schema Diff &amp; Sync has not been end-to-end tested against live databases yet. Please review the generated sync DDL before executing it on your target database.
        </span>
      </div>

      <div className="grid gap-4 md:grid-cols-2">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Source Schema
          </label>
          <select
            value={sourceId}
            onChange={(e) => {
              setSourceId(e.target.value);
              setSourceDatabase("");
              setSelectedTables([]);
            }}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white"
          >
            <option value="">Select source...</option>
            {connections.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.engine.toUpperCase()})
              </option>
            ))}
          </select>
          {srcSchemaQuery.data &&
            srcSchemaQuery.data.available_databases.length > 0 && (
              <div className="mt-3">
                <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                  Source Database
                </label>
                <select
                  value={sourceDatabase || srcSchemaQuery.data.database_name}
                  onChange={(e) => {
                    setSourceDatabase(e.target.value);
                    setSelectedTables([]);
                  }}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-white"
                >
                  {srcSchemaQuery.data.available_databases.map((db) => (
                    <option key={db} value={db}>
                      {db}
                    </option>
                  ))}
                </select>
              </div>
            )}
        </div>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Target Schema
          </label>
          <select
            value={targetId}
            onChange={(e) => {
              setTargetId(e.target.value);
              setTargetDatabase("");
              setSelectedTables([]);
            }}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white"
          >
            <option value="">Select target...</option>
            {connections.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.engine.toUpperCase()})
              </option>
            ))}
          </select>
          {dstSchemaQuery.data &&
            dstSchemaQuery.data.available_databases.length > 0 && (
              <div className="mt-3">
                <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                  Target Database
                </label>
                <select
                  value={targetDatabase || dstSchemaQuery.data.database_name}
                  onChange={(e) => {
                    setTargetDatabase(e.target.value);
                    setSelectedTables([]);
                  }}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-white"
                >
                  {dstSchemaQuery.data.available_databases.map((db) => (
                    <option key={db} value={db}>
                      {db}
                    </option>
                  ))}
                </select>
              </div>
            )}
        </div>
      </div>

      {/* Table Selector & Compare Trigger */}
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h3 className="text-sm font-semibold text-white">
              Tables to Compare
            </h3>
            <p className="text-xs text-slate-400">
              {selectedTables.length === 0
                ? `All ${formatNumber(availableTableNames.length)} tables will be compared`
                : `${formatNumber(selectedTables.length)} of ${formatNumber(availableTableNames.length)} tables selected`}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative">
              <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-500" />
              <input
                type="text"
                value={tableFilter}
                onChange={(e) => setTableFilter(e.target.value)}
                placeholder="Filter tables..."
                className="rounded-lg border border-slate-700 bg-slate-950 py-1.5 pr-3 pl-8 text-xs text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
              />
            </div>
            <button
              type="button"
              disabled={availableTableNames.length === 0}
              onClick={() => setSelectedTables(availableTableNames)}
              className="rounded-lg border border-slate-700 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-slate-800 disabled:opacity-40"
            >
              Select All
            </button>
            <button
              type="button"
              onClick={() => setSelectedTables([])}
              className="rounded-lg border border-slate-700 px-2.5 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
            >
              Clear
            </button>
            <button
              type="button"
              disabled={!sourceId || !targetId || diffMutation.isPending}
              onClick={() => diffMutation.mutate()}
              className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
            >
              <GitCompare className="h-3.5 w-3.5" />
              {diffMutation.isPending ? "Comparing..." : "Compare Schemas"}
            </button>
          </div>
        </div>

        {(srcSchemaQuery.isLoading || dstSchemaQuery.isLoading) && (
          <div className="mt-3 text-xs text-slate-400">
            Loading tables...
          </div>
        )}

        <div className="mt-3 flex max-h-48 flex-wrap gap-2 overflow-y-auto">
          {availableTableNames
            .filter((name) =>
              name.toLowerCase().includes(tableFilter.trim().toLowerCase())
            )
            .map((name) => {
              const checked = selectedTables.includes(name);
              return (
                <label
                  key={name}
                  className={`flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-1.5 font-mono text-xs ${
                    checked
                      ? "border-indigo-500/50 bg-indigo-950/30 text-white"
                      : "border-slate-800 bg-slate-950/60 text-slate-300"
                  }`}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={() =>
                      setSelectedTables((prev) =>
                        checked
                          ? prev.filter((x) => x !== name)
                          : [...prev, name]
                      )
                    }
                  />
                  {name}
                </label>
              );
            })}
        </div>
      </div>

      {diffMutation.error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-300">
          {diffMutation.error.message}
        </div>
      )}

      {report && (
        <div className="grid gap-4 lg:grid-cols-2">
          <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-900/60 p-4">
            <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
              Table & Column Differences ({formatNumber(report.tables.length)})
            </h3>
            <div className="max-h-[420px] space-y-2 overflow-y-auto pr-1">
              {report.tables.map((t) => (
                <div
                  key={t.table_name}
                  className="rounded-lg border border-slate-800 bg-slate-950/70 p-3"
                >
                  <div className="flex items-center justify-between">
                    <span className="font-mono text-xs font-semibold text-white">
                      {t.table_name}
                    </span>
                    <span
                      className={`rounded px-2 py-0.5 text-[10px] font-semibold uppercase ${DIFF_BADGE[t.kind]}`}
                    >
                      {t.kind.replace(/_/g, " ")}
                    </span>
                  </div>
                  {t.kind !== "matched" && (
                    <div className="mt-2 space-y-1 border-t border-slate-800/80 pt-2">
                      {t.column_diffs
                        .filter((c) => c.kind !== "matched")
                        .map((c) => (
                          <div
                            key={c.column_name}
                            className="flex items-center justify-between text-[11px]"
                          >
                            <span className="font-mono text-slate-300">
                              {c.column_name}
                            </span>
                            <span className="text-slate-400">
                              {c.details ?? c.kind}
                            </span>
                          </div>
                        ))}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </div>

          <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
            <div className="flex items-center justify-between">
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                Generated Sync DDL Script
              </h3>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={copyScript}
                  disabled={!report.full_sync_script}
                  className="inline-flex items-center gap-1 rounded border border-slate-700 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-800 disabled:opacity-40"
                >
                  <Copy className="h-3 w-3" />
                  {copied ? "Copied" : "Copy"}
                </button>
                <button
                  type="button"
                  onClick={downloadScript}
                  disabled={!report.full_sync_script}
                  className="inline-flex items-center gap-1 rounded border border-slate-700 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-800 disabled:opacity-40"
                >
                  <Download className="h-3 w-3" />
                  Download .sql
                </button>
              </div>
            </div>
            <pre className="mt-3 max-h-[420px] overflow-auto rounded-lg border border-slate-800 bg-slate-950 p-3 font-mono text-[11px] text-emerald-300">
              {report.full_sync_script ||
                (report.tables.some((t) => t.kind !== "matched")
                  ? "-- Differences detected (e.g., extra tables/columns in target or column type differences).\n-- OTDB does not auto-generate destructive DROP/ALTER TYPE statements."
                  : "-- Schemas are synchronized!")}
            </pre>
          </div>
        </div>
      )}
    </div>
  );
}
