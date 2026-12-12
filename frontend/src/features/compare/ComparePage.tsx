import { useMutation, useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  ArrowLeftRight,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Columns3,
  Copy,
  Database,
  ExternalLink,
  GitCompare,
  Hash,
  KeyRound,
  Lock,
  Play,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { Fragment, useMemo, useState } from "react";
import { useNavigate } from "react-router";
import { PageHeader } from "../../components/layout/PageHeader";
import { ModalShell } from "../../components/ui/ModalShell";
import { api } from "../../lib/apiClient";
import { formatNumber } from "../../lib/formatNumber";
import type {
  CopyConflictPolicy,
  CopyMode,
  EngineKind,
  IndexDef,
  NormalizedColumn,
} from "../../types/api";
import {
  compareSchemas,
  type ColumnComparison,
  type CompareStatus,
  type TableComparison,
} from "./compareUtils";

type StatusFilter = "all" | "diff" | CompareStatus;

const STATUS_BADGE: Record<CompareStatus, { label: string; cls: string }> = {
  matched: {
    label: "Matched",
    cls: "bg-emerald-500/15 text-emerald-300 ring-1 ring-inset ring-emerald-500/30",
  },
  modified: {
    label: "Diff",
    cls: "bg-amber-500/15 text-amber-300 ring-1 ring-inset ring-amber-500/30",
  },
  missing_in_target: {
    label: "Missing in Target",
    cls: "bg-sky-500/15 text-sky-300 ring-1 ring-inset ring-sky-500/30",
  },
  extra_in_target: {
    label: "Extra in Target",
    cls: "bg-rose-500/15 text-rose-300 ring-1 ring-inset ring-rose-500/30",
  },
};

function formatColumnType(col: NormalizedColumn | null): string {
  if (!col) return "—";
  let t = col.native_type;
  if (col.is_unsigned && !t.toLowerCase().includes("unsigned")) {
    t += " unsigned";
  }
  return t;
}

function formatIndexBadges(indexes: IndexDef[]) {
  if (indexes.length === 0) {
    return <span className="text-slate-600">—</span>;
  }
  return (
    <div className="flex flex-wrap gap-1">
      {indexes.map((idx) => (
        <span
          key={idx.name}
          title={`${idx.name} (${idx.columns.join(", ")})${idx.index_type ? ` [${idx.index_type}]` : ""}`}
          className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium ${
            idx.is_primary
              ? "bg-amber-500/15 text-amber-300 ring-1 ring-inset ring-amber-500/30"
              : idx.is_unique
                ? "bg-indigo-500/15 text-indigo-300 ring-1 ring-inset ring-indigo-500/30"
                : "bg-slate-800 text-slate-300 ring-1 ring-inset ring-slate-700"
          }`}
        >
          {idx.is_primary ? "PK" : idx.is_unique ? "UQ" : "IDX"}: {idx.name}
        </span>
      ))}
    </div>
  );
}

function ColumnDetailRow({ col }: { col: ColumnComparison }) {
  const s = col.source;
  const d = col.target;
  const hasDiff = (field: ColumnComparison["diffs"][number]) =>
    col.diffs.includes(field);
  const badge = STATUS_BADGE[col.status];

  return (
    <tr className="border-t border-slate-800/70 text-xs hover:bg-slate-900/50">
      <td className="px-3 py-2 font-mono text-slate-200">
        <div className="flex items-center gap-2">
          <span className="text-[10px] text-slate-500">
            #{s?.ordinal_position ?? d?.ordinal_position ?? "—"}
          </span>
          <span className="font-medium text-white">{col.name}</span>
        </div>
      </td>
      <td className="px-3 py-2">
        <span
          className={`inline-flex whitespace-nowrap rounded-full px-2 py-0.5 text-[10px] font-medium ${badge.cls}`}
        >
          {badge.label}
        </span>
      </td>
      {/* Data Type */}
      <td
        className={`px-3 py-2 font-mono ${
          hasDiff("type") || hasDiff("length") || hasDiff("precision") || hasDiff("unsigned")
            ? "bg-amber-500/10 text-amber-200"
            : "text-slate-300"
        }`}
      >
        <div className="space-y-0.5">
          <div>
            <span className="mr-1 text-[10px] text-slate-500">S:</span>
            {formatColumnType(s)}
          </div>
          <div>
            <span className="mr-1 text-[10px] text-slate-500">T:</span>
            {formatColumnType(d)}
          </div>
        </div>
      </td>
      {/* Nullable */}
      <td
        className={`px-3 py-2 ${
          hasDiff("nullable") ? "bg-amber-500/10 text-amber-200" : "text-slate-300"
        }`}
      >
        <div className="space-y-0.5">
          <div>
            <span className="mr-1 text-[10px] text-slate-500">S:</span>
            {s ? (s.is_nullable ? "NULL" : "NOT NULL") : "—"}
          </div>
          <div>
            <span className="mr-1 text-[10px] text-slate-500">T:</span>
            {d ? (d.is_nullable ? "NULL" : "NOT NULL") : "—"}
          </div>
        </div>
      </td>
      {/* Auto Increment */}
      <td
        className={`px-3 py-2 ${
          hasDiff("auto_increment")
            ? "bg-amber-500/10 text-amber-200"
            : "text-slate-300"
        }`}
      >
        <div className="space-y-0.5">
          <div>
            <span className="mr-1 text-[10px] text-slate-500">S:</span>
            {s ? (
              s.is_auto_increment ? (
                <span className="rounded bg-indigo-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-indigo-300">
                  AI
                </span>
              ) : (
                "No"
              )
            ) : (
              "—"
            )}
          </div>
          <div>
            <span className="mr-1 text-[10px] text-slate-500">T:</span>
            {d ? (
              d.is_auto_increment ? (
                <span className="rounded bg-indigo-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-indigo-300">
                  AI
                </span>
              ) : (
                "No"
              )
            ) : (
              "—"
            )}
          </div>
        </div>
      </td>
      {/* Default */}
      <td
        className={`px-3 py-2 font-mono ${
          hasDiff("default") ? "bg-amber-500/10 text-amber-200" : "text-slate-300"
        }`}
      >
        <div className="max-w-[180px] space-y-0.5 truncate">
          <div title={s?.default_expr ?? undefined}>
            <span className="mr-1 text-[10px] text-slate-500">S:</span>
            {s ? (s.default_expr ?? "—") : "—"}
          </div>
          <div title={d?.default_expr ?? undefined}>
            <span className="mr-1 text-[10px] text-slate-500">T:</span>
            {d ? (d.default_expr ?? "—") : "—"}
          </div>
        </div>
      </td>
      {/* Charset / Collation */}
      <td
        className={`px-3 py-2 ${
          hasDiff("charset") || hasDiff("collation")
            ? "bg-amber-500/10 text-amber-200"
            : "text-slate-400"
        }`}
      >
        <div className="space-y-0.5 text-[11px]">
          <div>
            <span className="mr-1 text-[10px] text-slate-500">S:</span>
            {s ? [s.charset, s.collation].filter(Boolean).join(" / ") || "—" : "—"}
          </div>
          <div>
            <span className="mr-1 text-[10px] text-slate-500">T:</span>
            {d ? [d.charset, d.collation].filter(Boolean).join(" / ") || "—" : "—"}
          </div>
        </div>
      </td>
      {/* Indexes */}
      <td className="px-3 py-2">
        <div className="space-y-1">
          <div className="flex items-center gap-1">
            <span className="text-[10px] text-slate-500">S:</span>
            {formatIndexBadges(col.sourceIndexes)}
          </div>
          <div className="flex items-center gap-1">
            <span className="text-[10px] text-slate-500">T:</span>
            {formatIndexBadges(col.targetIndexes)}
          </div>
        </div>
      </td>
    </tr>
  );
}

function ExpandedTableDetails({ table }: { table: TableComparison }) {
  const [detailTab, setDetailTab] = useState<"columns" | "indexes">("columns");

  return (
    <div className="border-t border-slate-800 bg-slate-950/70 px-4 py-3">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setDetailTab("columns")}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-medium transition ${
              detailTab === "columns"
                ? "bg-indigo-600 text-white"
                : "bg-slate-800 text-slate-300 hover:text-white"
            }`}
          >
            <Columns3 className="h-3.5 w-3.5" />
            Columns ({formatNumber(table.columns.length)})
          </button>
          <button
            type="button"
            onClick={() => setDetailTab("indexes")}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-medium transition ${
              detailTab === "indexes"
                ? "bg-indigo-600 text-white"
                : "bg-slate-800 text-slate-300 hover:text-white"
            }`}
          >
            <KeyRound className="h-3.5 w-3.5" />
            Indexes ({formatNumber(table.indexes.length)})
          </button>
        </div>
        {table.diffReasons.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-amber-300">
            <span className="text-slate-400">Differences:</span>
            {table.diffReasons.map((reason) => (
              <span
                key={reason}
                className="rounded bg-amber-500/15 px-2 py-0.5 text-[10px] font-medium ring-1 ring-inset ring-amber-500/30"
              >
                {reason}
              </span>
            ))}
          </div>
        )}
      </div>

      {detailTab === "columns" ? (
        <div className="overflow-x-auto rounded-lg border border-slate-800 bg-slate-900/50">
          <table className="w-full text-left">
            <thead className="bg-slate-900 text-[10px] uppercase tracking-wider text-slate-400">
              <tr>
                <th className="px-3 py-2">Column</th>
                <th className="px-3 py-2">Status</th>
                <th className="px-3 py-2">Type</th>
                <th className="px-3 py-2">Nullable</th>
                <th className="px-3 py-2">Auto Inc</th>
                <th className="px-3 py-2">Default</th>
                <th className="px-3 py-2">Charset / Collation</th>
                <th className="px-3 py-2">Index Membership</th>
              </tr>
            </thead>
            <tbody>
              {table.columns.map((col) => (
                <ColumnDetailRow key={col.name} col={col} />
              ))}
              {table.columns.length === 0 && (
                <tr>
                  <td
                    colSpan={8}
                    className="px-3 py-4 text-center text-xs text-slate-500"
                  >
                    No columns found.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="overflow-x-auto rounded-lg border border-slate-800 bg-slate-900/50">
          <table className="w-full text-left text-xs">
            <thead className="bg-slate-900 text-[10px] uppercase tracking-wider text-slate-400">
              <tr>
                <th className="px-3 py-2">Index Name</th>
                <th className="px-3 py-2">Status</th>
                <th className="px-3 py-2">Source Definition</th>
                <th className="px-3 py-2">Target Definition</th>
                <th className="px-3 py-2">Notes</th>
              </tr>
            </thead>
            <tbody>
              {table.indexes.map((idx) => {
                const badge = STATUS_BADGE[idx.status];
                return (
                  <tr
                    key={idx.name}
                    className="border-t border-slate-800/70 hover:bg-slate-900/50"
                  >
                    <td className="px-3 py-2 font-mono font-medium text-white">
                      {idx.name}
                    </td>
                    <td className="px-3 py-2">
                      <span
                        className={`inline-flex whitespace-nowrap rounded-full px-2 py-0.5 text-[10px] font-medium ${badge.cls}`}
                      >
                        {badge.label}
                      </span>
                    </td>
                    <td className="px-3 py-2 font-mono text-slate-300">
                      {idx.source ? (
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span>({idx.source.columns.join(", ")})</span>
                          {idx.source.is_primary && (
                            <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-300">
                              PRIMARY
                            </span>
                          )}
                          {idx.source.is_unique && !idx.source.is_primary && (
                            <span className="rounded bg-indigo-500/15 px-1.5 py-0.5 text-[10px] text-indigo-300">
                              UNIQUE
                            </span>
                          )}
                          {idx.source.index_type && (
                            <span className="text-[10px] text-slate-500">
                              {idx.source.index_type}
                            </span>
                          )}
                        </div>
                      ) : (
                        <span className="text-slate-600">—</span>
                      )}
                    </td>
                    <td className="px-3 py-2 font-mono text-slate-300">
                      {idx.target ? (
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span>({idx.target.columns.join(", ")})</span>
                          {idx.target.is_primary && (
                            <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-300">
                              PRIMARY
                            </span>
                          )}
                          {idx.target.is_unique && !idx.target.is_primary && (
                            <span className="rounded bg-indigo-500/15 px-1.5 py-0.5 text-[10px] text-indigo-300">
                              UNIQUE
                            </span>
                          )}
                          {idx.target.index_type && (
                            <span className="text-[10px] text-slate-500">
                              {idx.target.index_type}
                            </span>
                          )}
                        </div>
                      ) : (
                        <span className="text-slate-600">—</span>
                      )}
                    </td>
                    <td className="px-3 py-2 text-[11px] text-amber-300">
                      {idx.diffs.length > 0 ? idx.diffs.join(", ") : "—"}
                    </td>
                  </tr>
                );
              })}
              {table.indexes.length === 0 && (
                <tr>
                  <td
                    colSpan={5}
                    className="px-3 py-4 text-center text-xs text-slate-500"
                  >
                    No indexes defined on this table.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

function isCompatibleEngine(a: EngineKind, b: EngineKind): boolean {
  return (
    a === b ||
    (a === "mysql" && b === "mariadb") ||
    (a === "mariadb" && b === "mysql")
  );
}

interface ManualTableCopyModalProps {
  table: TableComparison;
  sourceId: string;
  targetId: string;
  sourceLabel: string;
  targetLabel: string;
  sourceDatabase: string;
  targetDatabase: string;
  sameEngine: boolean;
  onClose: () => void;
  onRefreshCompare: () => void;
}

function ManualTableCopyModal({
  table,
  sourceId,
  targetId,
  sourceLabel,
  targetLabel,
  sourceDatabase,
  targetDatabase,
  sameEngine,
  onClose,
  onRefreshCompare,
}: ManualTableCopyModalProps) {
  const navigate = useNavigate();
  const [mode, setMode] = useState<CopyMode>("schema_and_data");
  const [conflictPolicy, setConflictPolicy] = useState<CopyConflictPolicy>(
    table.target ? "drop_and_recreate" : "fail_if_exists"
  );
  const [dropExisting, setDropExisting] = useState(Boolean(table.target));

  const copyMutation = useMutation({
    mutationFn: async () => {
      const transferOptions = {
        use_transaction: true,
        commit_every_rows: 10000,
        disable_foreign_keys: true,
        defer_constraints: true,
        transaction_check: false,
      };
      if (sameEngine) {
        return api.startCopyJob({
          source_connection_id: sourceId,
          target_connection_id: targetId,
          source_database: sourceDatabase || null,
          target_database: targetDatabase || null,
          mode,
          conflict_policy: conflictPolicy,
          tables: [table.tableName],
          batch_size: 10000,
          include_views: false,
          include_procedures: false,
          include_functions: false,
          include_triggers: false,
          include_events: false,
          transfer_options: transferOptions,
        });
      }
      return api.startMigrationJob({
        source_connection_id: sourceId,
        target_connection_id: targetId,
        source_database: sourceDatabase || null,
        target_database: targetDatabase || null,
        batch_size: 10000,
        drop_existing: dropExisting,
        transfer_options: transferOptions,
        tables: [
          {
            table_name: table.tableName,
            included_columns: [],
            column_renames: {},
            column_type_overrides: {},
            column_transforms: {},
            split_rules: [],
            merge_rules: [],
          },
        ],
      });
    },
  });

  const isDestructive = sameEngine
    ? conflictPolicy === "drop_and_recreate" ||
      conflictPolicy === "truncate_and_load"
    : dropExisting;

  return (
    <ModalShell
      onClose={onClose}
      ariaLabel="Copy Table Manually"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <div
        className="w-full max-w-md rounded-xl border border-slate-700 bg-slate-900 shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-3.5">
          <div className="flex items-center gap-2">
            <Copy className="h-4 w-4 text-indigo-400" />
            <h3 className="text-sm font-semibold text-white">
              Copy Table Manually
            </h3>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
            className="rounded-md p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 p-5 text-xs">
          <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-3 space-y-1.5">
            <div className="flex items-center justify-between">
              <span className="text-slate-400">Table</span>
              <span className="font-mono font-semibold text-white">
                {table.tableName}
              </span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-slate-400">Source</span>
              <span className="truncate max-w-[240px] font-mono text-slate-200">
                {sourceLabel}
              </span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-slate-400">Target</span>
              <span className="truncate max-w-[240px] font-mono text-slate-200">
                {targetLabel}
              </span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-slate-400">Source Est. Rows</span>
              <span className="font-mono text-slate-200">
                {table.sourceRowCount !== null
                  ? formatNumber(table.sourceRowCount)
                  : "—"}
              </span>
            </div>
          </div>

          {!copyMutation.isSuccess && (
            <>
              {sameEngine ? (
                <div className="grid gap-3 sm:grid-cols-2">
                  <div>
                    <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                      Copy Mode
                    </label>
                    <select
                      value={mode}
                      onChange={(e) => setMode(e.target.value as CopyMode)}
                      className="mt-1.5 w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
                    >
                      <option value="schema_and_data">Schema &amp; Data</option>
                      <option value="schema_only">Schema Only</option>
                      <option value="data_only">Data Only</option>
                    </select>
                  </div>
                  <div>
                    <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                      Conflict Policy
                    </label>
                    <select
                      value={conflictPolicy}
                      onChange={(e) =>
                        setConflictPolicy(e.target.value as CopyConflictPolicy)
                      }
                      className="mt-1.5 w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
                    >
                      <option value="drop_and_recreate">Drop &amp; Recreate</option>
                      <option value="truncate_and_load">Truncate &amp; Load</option>
                      <option value="fail_if_exists">Fail if Exists</option>
                    </select>
                  </div>
                </div>
              ) : (
                <div className="space-y-2">
                  <div className="rounded-lg border border-indigo-500/30 bg-indigo-500/10 px-3 py-2 text-[11px] text-indigo-200">
                    Cross-engine copy detected. This will launch a cross-engine
                    migration job for <span className="font-mono">{table.tableName}</span>.
                  </div>
                  <label className="flex items-center gap-2 text-slate-200">
                    <input
                      type="checkbox"
                      checked={dropExisting}
                      onChange={(e) => setDropExisting(e.target.checked)}
                      className="rounded border-slate-600 bg-slate-950 text-indigo-600"
                    />
                    <span>Drop existing target table before migrating</span>
                  </label>
                </div>
              )}

              {isDestructive && (
                <div className="flex items-start gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-200">
                  <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />
                  <span>
                    Warning: The selected policy will overwrite or drop existing
                    data in target table{" "}
                    <span className="font-mono font-semibold">{table.tableName}</span>.
                  </span>
                </div>
              )}
            </>
          )}

          {copyMutation.isError && (
            <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
              Failed to start copy job:{" "}
              {copyMutation.error instanceof Error
                ? copyMutation.error.message
                : "Unknown error"}
            </div>
          )}

          {copyMutation.isSuccess && (
            <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 p-3 text-emerald-200">
              <div className="flex items-center gap-2 font-semibold text-emerald-300">
                <CheckCircle2 className="h-4 w-4" />
                Copy job started
              </div>
              <div className="mt-1 font-mono text-[11px] text-emerald-200/90">
                Job ID: {copyMutation.data.id}
              </div>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-800 px-5 py-3">
          {copyMutation.isSuccess ? (
            <>
              <button
                type="button"
                onClick={() => {
                  onRefreshCompare();
                  onClose();
                }}
                className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
              >
                Close &amp; Refresh
              </button>
              <button
                type="button"
                onClick={() => navigate("/jobs")}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
              >
                <ExternalLink className="h-3.5 w-3.5" />
                View in Jobs &amp; History
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                onClick={onClose}
                disabled={copyMutation.isPending}
                className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-300 hover:text-white"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => copyMutation.mutate()}
                disabled={copyMutation.isPending}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                {copyMutation.isPending ? "Starting..." : "Start Copy"}
              </button>
            </>
          )}
        </div>
      </div>
    </ModalShell>
  );
}

export function ComparePage() {
  const [sourceId, setSourceId] = useState("");
  const [targetId, setTargetId] = useState("");
  const [sourceDatabase, setSourceDatabase] = useState("");
  const [targetDatabase, setTargetDatabase] = useState("");
  const [search, setSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [expandedKeys, setExpandedKeys] = useState<Set<string>>(new Set());
  const [copyTargetTable, setCopyTargetTable] = useState<TableComparison | null>(
    null
  );

  const connectionsQuery = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });
  const connections = connectionsQuery.data ?? [];
  const srcConn = connections.find((c) => c.id === sourceId);
  const dstConn = connections.find((c) => c.id === targetId);
  const sameEngine =
    srcConn && dstConn
      ? isCompatibleEngine(srcConn.engine, dstConn.engine)
      : true;

  const srcSchemaQuery = useQuery({
    queryKey: ["compare-schema", sourceId, sourceDatabase],
    queryFn: () => api.getSchema(sourceId, sourceDatabase || null),
    enabled: Boolean(sourceId),
  });

  const dstSchemaQuery = useQuery({
    queryKey: ["compare-schema", targetId, targetDatabase],
    queryFn: () => api.getSchema(targetId, targetDatabase || null),
    enabled: Boolean(targetId),
  });

  const comparison = useMemo(() => {
    if (!srcSchemaQuery.data || !dstSchemaQuery.data) return null;
    return compareSchemas(srcSchemaQuery.data, dstSchemaQuery.data);
  }, [srcSchemaQuery.data, dstSchemaQuery.data]);

  const filteredTables = useMemo(() => {
    if (!comparison) return [];
    const q = search.trim().toLowerCase();
    return comparison.tables.filter((t) => {
      if (q && !t.tableName.toLowerCase().includes(q) && !t.key.toLowerCase().includes(q)) {
        return false;
      }
      if (statusFilter === "diff") {
        return t.status !== "matched";
      }
      if (statusFilter !== "all") {
        return t.status === statusFilter;
      }
      return true;
    });
  }, [comparison, search, statusFilter]);

  const toggleExpand = (key: string) => {
    setExpandedKeys((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const expandAll = () => {
    setExpandedKeys(new Set(filteredTables.map((t) => t.key)));
  };

  const collapseAll = () => {
    setExpandedKeys(new Set());
  };

  const swapSides = () => {
    setSourceId(targetId);
    setTargetId(sourceId);
    setSourceDatabase(targetDatabase);
    setTargetDatabase(sourceDatabase);
    setExpandedKeys(new Set());
  };

  const refreshBoth = () => {
    if (sourceId) void srcSchemaQuery.refetch();
    if (targetId) void dstSchemaQuery.refetch();
  };

  const isLoading = srcSchemaQuery.isFetching || dstSchemaQuery.isFetching;

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={GitCompare}
        title="Database Compare"
        subtitle="Compare tables, column counts, row counts, auto-increment values, indexes, and detailed column definitions"
        actions={
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={swapSides}
              disabled={!sourceId && !targetId}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800/80 px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-800 disabled:opacity-40"
            >
              <ArrowLeftRight className="h-3.5 w-3.5" />
              Swap
            </button>
            <button
              type="button"
              onClick={refreshBoth}
              disabled={(!sourceId && !targetId) || isLoading}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white transition hover:bg-indigo-500 disabled:opacity-40"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${isLoading ? "animate-spin" : ""}`} />
              Refresh
            </button>
          </div>
        }
      />

      <div className="flex-1 space-y-5 overflow-y-auto p-6">
        {/* Source & Target Selectors */}
        <div className="grid gap-4 md:grid-cols-2">
          {/* Source Card */}
          <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
            <div className="flex items-center justify-between">
              <label className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                Source Database
              </label>
              {srcSchemaQuery.data && (
                <span className="rounded bg-slate-800 px-2 py-0.5 text-[10px] font-mono text-slate-300">
                  {srcSchemaQuery.data.engine.toUpperCase()} {srcSchemaQuery.data.server_version}
                </span>
              )}
            </div>
            <select
              value={sourceId}
              onChange={(e) => {
                setSourceId(e.target.value);
                setSourceDatabase("");
                setExpandedKeys(new Set());
              }}
              className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white"
            >
              <option value="">Select source connection...</option>
              {connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine.toUpperCase()})
                </option>
              ))}
            </select>
            {srcSchemaQuery.data && srcSchemaQuery.data.available_databases.length > 0 && (
              <div className="mt-3">
                <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                  Database
                </label>
                <select
                  value={sourceDatabase || srcSchemaQuery.data.database_name}
                  onChange={(e) => {
                    setSourceDatabase(e.target.value);
                    setExpandedKeys(new Set());
                  }}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-xs text-white"
                >
                  {srcSchemaQuery.data.available_databases.map((db) => (
                    <option key={db} value={db}>
                      {db}
                    </option>
                  ))}
                </select>
              </div>
            )}
            {srcSchemaQuery.isError && (
              <p className="mt-2 text-xs text-rose-400">
                Failed to load source schema:{" "}
                {srcSchemaQuery.error instanceof Error
                  ? srcSchemaQuery.error.message
                  : "Unknown error"}
              </p>
            )}
          </div>

          {/* Target Card */}
          <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
            <div className="flex items-center justify-between">
              <label className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                Target Database
              </label>
              {dstSchemaQuery.data && (
                <span className="rounded bg-slate-800 px-2 py-0.5 text-[10px] font-mono text-slate-300">
                  {dstSchemaQuery.data.engine.toUpperCase()} {dstSchemaQuery.data.server_version}
                </span>
              )}
            </div>
            <select
              value={targetId}
              onChange={(e) => {
                setTargetId(e.target.value);
                setTargetDatabase("");
                setExpandedKeys(new Set());
              }}
              className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white"
            >
              <option value="">Select target connection...</option>
              {connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine.toUpperCase()})
                </option>
              ))}
            </select>
            {dstSchemaQuery.data && dstSchemaQuery.data.available_databases.length > 0 && (
              <div className="mt-3">
                <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                  Database
                </label>
                <select
                  value={targetDatabase || dstSchemaQuery.data.database_name}
                  onChange={(e) => {
                    setTargetDatabase(e.target.value);
                    setExpandedKeys(new Set());
                  }}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-xs text-white"
                >
                  {dstSchemaQuery.data.available_databases.map((db) => (
                    <option key={db} value={db}>
                      {db}
                    </option>
                  ))}
                </select>
              </div>
            )}
            {dstSchemaQuery.isError && (
              <p className="mt-2 text-xs text-rose-400">
                Failed to load target schema:{" "}
                {dstSchemaQuery.error instanceof Error
                  ? dstSchemaQuery.error.message
                  : "Unknown error"}
              </p>
            )}
          </div>
        </div>

        {/* Empty / Loading State */}
        {!comparison && (
          <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-800 bg-slate-900/30 px-6 py-12 text-center">
            <Database className="h-8 w-8 text-slate-600" />
            <p className="mt-3 text-sm font-medium text-slate-300">
              {isLoading
                ? "Introspecting schemas..."
                : "Select both Source and Target databases to compare"}
            </p>
            <p className="mt-1 text-xs text-slate-500">
              View side-by-side table counts, column counts, row estimates, auto-increment values, indexes, and column specs.
            </p>
          </div>
        )}

        {/* Comparison Results */}
        {comparison && (
          <>
            {/* Summary KPI Cards */}
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3">
                <div className="text-[11px] text-slate-400">Tables (Src / Tgt)</div>
                <div className="mt-1 text-base font-semibold text-white">
                  {formatNumber(comparison.totalSourceTables)} /{" "}
                  {formatNumber(comparison.totalTargetTables)}
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3">
                <div className="text-[11px] text-slate-400">Est. Rows (Src / Tgt)</div>
                <div className="mt-1 text-base font-semibold text-white">
                  {formatNumber(comparison.totalSourceRows)} /{" "}
                  {formatNumber(comparison.totalTargetRows)}
                </div>
              </div>
              <div className="rounded-xl border border-emerald-500/20 bg-emerald-500/5 p-3">
                <div className="text-[11px] text-emerald-300/80">Matched</div>
                <div className="mt-1 text-base font-semibold text-emerald-300">
                  {formatNumber(comparison.matchedCount)}
                </div>
              </div>
              <div className="rounded-xl border border-amber-500/20 bg-amber-500/5 p-3">
                <div className="text-[11px] text-amber-300/80">Diff / Modified</div>
                <div className="mt-1 text-base font-semibold text-amber-300">
                  {formatNumber(comparison.modifiedCount)}
                </div>
              </div>
              <div className="rounded-xl border border-sky-500/20 bg-sky-500/5 p-3">
                <div className="text-[11px] text-sky-300/80">Missing in Target</div>
                <div className="mt-1 text-base font-semibold text-sky-300">
                  {formatNumber(comparison.missingInTargetCount)}
                </div>
              </div>
              <div className="rounded-xl border border-rose-500/20 bg-rose-500/5 p-3">
                <div className="text-[11px] text-rose-300/80">Extra in Target</div>
                <div className="mt-1 text-base font-semibold text-rose-300">
                  {formatNumber(comparison.extraInTargetCount)}
                </div>
              </div>
            </div>

            {/* Filter Toolbar */}
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-900/60 px-4 py-3">
              <div className="flex flex-wrap items-center gap-2">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-500" />
                  <input
                    type="text"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    placeholder="Filter tables..."
                    className="w-56 rounded-lg border border-slate-700 bg-slate-950 py-1.5 pl-8 pr-3 text-xs text-white placeholder:text-slate-500"
                  />
                </div>
                <div className="flex flex-wrap items-center gap-1">
                  {(
                    [
                      ["all", "All"],
                      ["diff", "Differences Only"],
                      ["matched", "Matched"],
                      ["missing_in_target", "Missing in Target"],
                      ["extra_in_target", "Extra in Target"],
                    ] as const
                  ).map(([val, label]) => (
                    <button
                      key={val}
                      type="button"
                      onClick={() => setStatusFilter(val)}
                      className={`rounded-lg px-2.5 py-1 text-xs font-medium transition ${
                        statusFilter === val
                          ? "bg-indigo-600 text-white"
                          : "bg-slate-800/70 text-slate-300 hover:text-white"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={expandAll}
                  className="rounded-lg border border-slate-700 bg-slate-800/70 px-2.5 py-1 text-xs text-slate-300 hover:text-white"
                >
                  Expand All
                </button>
                <button
                  type="button"
                  onClick={collapseAll}
                  className="rounded-lg border border-slate-700 bg-slate-800/70 px-2.5 py-1 text-xs text-slate-300 hover:text-white"
                >
                  Collapse All
                </button>
              </div>
            </div>

            {/* Table Comparison Matrix */}
            <div className="overflow-x-auto rounded-xl border border-slate-800 bg-slate-900/60">
              <table className="w-full text-left">
                <thead className="bg-slate-900 text-[11px] uppercase tracking-wider text-slate-400">
                  <tr>
                    <th className="px-4 py-3">Table</th>
                    <th className="px-4 py-3">Status</th>
                    <th className="px-4 py-3">Qty Columns (Src / Tgt)</th>
                    <th className="px-4 py-3">Qty Rows Est. (Src / Tgt)</th>
                    <th className="px-4 py-3">Auto Increment (Src / Tgt)</th>
                    <th className="px-4 py-3">Indexing Fields (Src / Tgt)</th>
                    <th className="px-4 py-3 text-right">Actions</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-800/80 text-xs">
                  {filteredTables.map((t) => {
                    const isExpanded = expandedKeys.has(t.key);
                    const badge = STATUS_BADGE[t.status];
                    const rowDelta =
                      t.sourceRowCount !== null && t.targetRowCount !== null
                        ? t.targetRowCount - t.sourceRowCount
                        : null;

                    return (
                      <Fragment key={t.key}>
                        <tr
                          onClick={() => toggleExpand(t.key)}
                          className="cursor-pointer transition hover:bg-slate-800/40"
                        >
                          <td className="px-4 py-3">
                            <div className="flex items-center gap-2">
                              {isExpanded ? (
                                <ChevronDown className="h-4 w-4 shrink-0 text-slate-400" />
                              ) : (
                                <ChevronRight className="h-4 w-4 shrink-0 text-slate-400" />
                              )}
                              <div>
                                <div className="font-mono font-semibold text-white">
                                  {t.tableName}
                                </div>
                                {(t.sourceSchema || t.targetSchema) && (
                                  <div className="text-[10px] text-slate-500">
                                    {t.sourceSchema ?? "—"} → {t.targetSchema ?? "—"}
                                  </div>
                                )}
                              </div>
                            </div>
                          </td>

                          <td className="px-4 py-3">
                            <div className="flex flex-col items-start gap-1">
                              <span
                                className={`inline-flex whitespace-nowrap rounded-full px-2 py-0.5 text-[10px] font-medium ${badge.cls}`}
                              >
                                {badge.label}
                              </span>
                              {t.diffReasons.length > 0 && t.status === "modified" && (
                                <span className="text-[10px] text-amber-300/80">
                                  {t.diffReasons.join(" · ")}
                                </span>
                              )}
                            </div>
                          </td>

                          {/* Qty Columns */}
                          <td
                            className={`px-4 py-3 font-mono ${
                              t.colCountDiff ? "text-amber-300" : "text-slate-200"
                            }`}
                          >
                            <div className="flex items-center gap-1.5">
                              <Columns3 className="h-3.5 w-3.5 text-slate-500" />
                              <span>
                                {t.sourceColCount !== null
                                  ? formatNumber(t.sourceColCount)
                                  : "—"}{" "}
                                /{" "}
                                {t.targetColCount !== null
                                  ? formatNumber(t.targetColCount)
                                  : "—"}
                              </span>
                            </div>
                          </td>

                          {/* Qty Rows */}
                          <td
                            className={`px-4 py-3 font-mono ${
                              t.rowCountDiff ? "text-amber-300" : "text-slate-200"
                            }`}
                          >
                            <div className="flex items-center gap-1.5">
                              <Hash className="h-3.5 w-3.5 text-slate-500" />
                              <span>
                                {t.sourceRowCount !== null
                                  ? formatNumber(t.sourceRowCount)
                                  : "—"}{" "}
                                /{" "}
                                {t.targetRowCount !== null
                                  ? formatNumber(t.targetRowCount)
                                  : "—"}
                              </span>
                              {rowDelta !== null && rowDelta !== 0 && (
                                <span className="text-[10px] text-amber-400">
                                  ({rowDelta > 0 ? `+${formatNumber(rowDelta)}` : formatNumber(rowDelta)})
                                </span>
                              )}
                            </div>
                          </td>

                          {/* Auto Increment */}
                          <td
                            className={`px-4 py-3 font-mono ${
                              t.autoIncrementDiff ? "text-amber-300" : "text-slate-300"
                            }`}
                          >
                            <div>
                              {t.sourceAutoIncrement !== null
                                ? formatNumber(t.sourceAutoIncrement)
                                : "—"}{" "}
                              /{" "}
                              {t.targetAutoIncrement !== null
                                ? formatNumber(t.targetAutoIncrement)
                                : "—"}
                            </div>
                            {(t.sourceAutoIncrementCols.length > 0 ||
                              t.targetAutoIncrementCols.length > 0) && (
                              <div className="text-[10px] text-slate-500">
                                AI col:{" "}
                                {t.sourceAutoIncrementCols.join(",") || "—"} /{" "}
                                {t.targetAutoIncrementCols.join(",") || "—"}
                              </div>
                            )}
                          </td>

                          {/* Indexing Fields */}
                          <td
                            className={`px-4 py-3 ${
                              t.indexDiff ? "text-amber-300" : "text-slate-300"
                            }`}
                          >
                            <div className="font-mono">
                              {t.sourceIndexCount !== null
                                ? formatNumber(t.sourceIndexCount)
                                : "—"}{" "}
                              /{" "}
                              {t.targetIndexCount !== null
                                ? formatNumber(t.targetIndexCount)
                                : "—"}
                            </div>
                            {t.indexes.length > 0 && (
                              <div className="mt-1 flex max-w-[260px] flex-wrap gap-1">
                                {t.indexes.slice(0, 3).map((idx) => (
                                  <span
                                    key={idx.name}
                                    className={`rounded px-1.5 py-0.5 text-[10px] ${
                                      idx.status === "matched"
                                        ? "bg-slate-800 text-slate-300"
                                        : "bg-amber-500/15 text-amber-300"
                                    }`}
                                  >
                                    {idx.name}
                                  </span>
                                ))}
                                {t.indexes.length > 3 && (
                                  <span className="text-[10px] text-slate-500">
                                    +{t.indexes.length - 3} more
                                  </span>
                                )}
                              </div>
                            )}
                          </td>

                          {/* Actions */}
                          <td
                            className="px-4 py-3 text-right"
                            onClick={(e) => e.stopPropagation()}
                          >
                            {t.source ? (
                              <button
                                type="button"
                                disabled={Boolean(dstConn?.is_read_only)}
                                title={
                                  dstConn?.is_read_only
                                    ? "Target connection is read-only"
                                    : `Copy ${t.tableName} to target`
                                }
                                onClick={() => setCopyTargetTable(t)}
                                className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/30 bg-indigo-500/15 px-2.5 py-1 text-[11px] font-medium text-indigo-200 transition hover:bg-indigo-600 hover:text-white disabled:cursor-not-allowed disabled:opacity-40"
                              >
                                {dstConn?.is_read_only ? (
                                  <Lock className="h-3 w-3" />
                                ) : (
                                  <Copy className="h-3 w-3" />
                                )}
                                Copy
                              </button>
                            ) : (
                              <span className="text-[11px] text-slate-600">—</span>
                            )}
                          </td>
                        </tr>
                        {isExpanded && (
                          <tr>
                            <td colSpan={7} className="p-0">
                              <ExpandedTableDetails table={t} />
                            </td>
                          </tr>
                        )}
                      </Fragment>
                    );
                  })}
                  {filteredTables.length === 0 && (
                    <tr>
                      <td
                        colSpan={7}
                        className="px-4 py-8 text-center text-xs text-slate-500"
                      >
                        No tables match the current filter.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </>
        )}
      </div>

      {copyTargetTable && (
        <ManualTableCopyModal
          table={copyTargetTable}
          sourceId={sourceId}
          targetId={targetId}
          sourceLabel={`${srcConn?.name ?? sourceId}${
            sourceDatabase || srcSchemaQuery.data?.database_name
              ? ` (${sourceDatabase || srcSchemaQuery.data?.database_name})`
              : ""
          }`}
          targetLabel={`${dstConn?.name ?? targetId}${
            targetDatabase || dstSchemaQuery.data?.database_name
              ? ` (${targetDatabase || dstSchemaQuery.data?.database_name})`
              : ""
          }`}
          sourceDatabase={
            sourceDatabase || srcSchemaQuery.data?.database_name || ""
          }
          targetDatabase={
            targetDatabase || dstSchemaQuery.data?.database_name || ""
          }
          sameEngine={sameEngine}
          onClose={() => setCopyTargetTable(null)}
          onRefreshCompare={refreshBoth}
        />
      )}
    </div>
  );
}
