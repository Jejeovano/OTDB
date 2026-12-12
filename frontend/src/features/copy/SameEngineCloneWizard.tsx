import { useMutation, useQuery } from "@tanstack/react-query";
import { ArrowUpDown, Lock, Play, Search } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "react-router";
import { api } from "../../lib/apiClient";
import { formatBytes, formatNumber } from "../../lib/formatNumber";
import type {
  ConnectionPublic,
  CopyConflictPolicy,
  CopyMode,
  EngineKind,
  NormalizedSchema,
  TransferOptions,
} from "../../types/api";

function DatabaseInfoBar({ schema }: { schema: NormalizedSchema }) {
  const tables = schema.namespaces.flatMap((ns) => ns.tables);
  const hasRows = tables.some((t) => t.row_count_estimate != null);
  const totalRows = tables.reduce(
    (sum, t) => sum + (t.row_count_estimate ?? 0),
    0
  );
  const hasSize = tables.some((t) => t.size_bytes != null);
  const totalSize = tables.reduce((sum, t) => sum + (t.size_bytes ?? 0), 0);

  return (
    <div className="mt-3 grid grid-cols-2 gap-x-3 gap-y-1.5 rounded-lg border border-slate-800/80 bg-slate-950/60 px-3 py-2 text-[11px] sm:grid-cols-3">
      <div className="min-w-0">
        <span className="text-slate-500">Version: </span>
        <span
          className="inline-block max-w-[140px] truncate align-bottom font-mono text-slate-200"
          title={schema.server_version}
        >
          {schema.server_version}
        </span>
      </div>
      <div className="min-w-0 truncate">
        <span className="text-slate-500">Charset: </span>
        <span className="font-mono text-slate-200">
          {schema.default_charset ?? "—"}
        </span>
      </div>
      <div className="min-w-0 truncate">
        <span className="text-slate-500">Collate: </span>
        <span
          className="font-mono text-slate-200"
          title={schema.default_collation ?? undefined}
        >
          {schema.default_collation ?? "—"}
        </span>
      </div>
      <div>
        <span className="text-slate-500">Tables: </span>
        <span className="font-mono tabular-nums text-slate-200">
          {formatNumber(tables.length)}
        </span>
      </div>
      <div>
        <span className="text-slate-500">Est. Rows: </span>
        <span
          className="font-mono tabular-nums text-slate-200"
          title="Approximate row count from database metadata statistics (not an exact COUNT(*))"
        >
          {hasRows ? `~${formatNumber(totalRows)}` : "—"}
        </span>
      </div>
      <div>
        <span className="text-slate-500">Size: </span>
        <span className="font-mono tabular-nums text-slate-200">
          {hasSize ? formatBytes(totalSize) : "—"}
        </span>
      </div>
    </div>
  );
}

function isCompatible(a: EngineKind, b: EngineKind): boolean {
  return (
    a === b ||
    (a === "mysql" && b === "mariadb") ||
    (a === "mariadb" && b === "mysql")
  );
}

export function SameEngineCloneWizard({
  connections,
}: {
  connections: ConnectionPublic[];
}) {
  const navigate = useNavigate();
  const [sourceId, setSourceId] = useState("");
  const [targetId, setTargetId] = useState("");
  const [sourceDatabase, setSourceDatabase] = useState("");
  const [targetDatabase, setTargetDatabase] = useState("");
  const [mode, setMode] = useState<CopyMode>("schema_and_data");
  const [conflictPolicy, setConflictPolicy] =
    useState<CopyConflictPolicy>("drop_and_recreate");
  const [batchSize, setBatchSize] = useState(10000);
  const [selectedTables, setSelectedTables] = useState<string[]>([]);
  const [txCheckTables, setTxCheckTables] = useState<string[]>([]);
  const [tableFilter, setTableFilter] = useState("");
  const [sortKey, setSortKey] = useState<"name" | "rows" | "size" | "collation">("name");
  const [sortDir, setSortDir] = useState<"asc" | "desc">("asc");
  const [includeViews, setIncludeViews] = useState(false);
  const [includeProcedures, setIncludeProcedures] = useState(false);
  const [includeFunctions, setIncludeFunctions] = useState(false);
  const [includeTriggers, setIncludeTriggers] = useState(false);
  const [includeEvents, setIncludeEvents] = useState(false);
  const [transferOptions, setTransferOptions] = useState<TransferOptions>({
    use_transaction: true,
    commit_every_rows: 10000,
    disable_foreign_keys: true,
    defer_constraints: true,
    transaction_check: false,
  });

  const srcConn = connections.find((c) => c.id === sourceId);
  const dstConn = connections.find((c) => c.id === targetId);
  const compatible =
    srcConn && dstConn ? isCompatible(srcConn.engine, dstConn.engine) : true;

  const schemaQuery = useQuery({
    queryKey: ["schema", sourceId, sourceDatabase],
    queryFn: () => api.getSchema(sourceId, sourceDatabase || null),
    enabled: Boolean(sourceId),
  });

  const targetSchemaQuery = useQuery({
    queryKey: ["schema", targetId, targetDatabase],
    queryFn: () => api.getSchema(targetId, targetDatabase || null),
    enabled: Boolean(targetId),
  });

  useEffect(() => {
    const data = schemaQuery.data;
    const first = data?.available_databases[0];
    if (
      !sourceDatabase &&
      data &&
      first &&
      !data.available_databases.includes(data.database_name)
    ) {
      setSourceDatabase(first);
    }
  }, [sourceDatabase, schemaQuery.data]);

  useEffect(() => {
    const data = targetSchemaQuery.data;
    const first = data?.available_databases[0];
    if (
      !targetDatabase &&
      data &&
      first &&
      !data.available_databases.includes(data.database_name)
    ) {
      setTargetDatabase(first);
    }
  }, [targetDatabase, targetSchemaQuery.data]);

  const effectiveSourceDatabase =
    sourceDatabase ||
    (schemaQuery.data?.available_databases.includes(
      schemaQuery.data.database_name
    )
      ? schemaQuery.data.database_name
      : schemaQuery.data?.available_databases[0] ?? "");

  const effectiveTargetDatabase =
    targetDatabase ||
    (targetSchemaQuery.data?.available_databases.includes(
      targetSchemaQuery.data.database_name
    )
      ? targetSchemaQuery.data.database_name
      : targetSchemaQuery.data?.available_databases[0] ?? "");

  const allTables = useMemo(
    () => schemaQuery.data?.namespaces.flatMap((ns) => ns.tables) ?? [],
    [schemaQuery.data]
  );
  const hasMultipleNamespaces =
    (schemaQuery.data?.namespaces.length ?? 0) > 1;

  const filteredTables = useMemo(() => {
    const q = tableFilter.trim().toLowerCase();
    const list = q
      ? allTables.filter(
          (t) =>
            t.name.toLowerCase().includes(q) ||
            (hasMultipleNamespaces && t.schema.toLowerCase().includes(q))
        )
      : [...allTables];

    list.sort((a, b) => {
      let cmp = 0;
      if (sortKey === "name") {
        cmp = a.name.localeCompare(b.name);
      } else if (sortKey === "rows") {
        cmp = (a.row_count_estimate ?? -1) - (b.row_count_estimate ?? -1);
      } else if (sortKey === "size") {
        cmp = (a.size_bytes ?? -1) - (b.size_bytes ?? -1);
      } else if (sortKey === "collation") {
        cmp = (a.collation ?? "").localeCompare(b.collation ?? "");
      }
      return sortDir === "asc" ? cmp : -cmp;
    });
    return list;
  }, [allTables, hasMultipleNamespaces, sortDir, sortKey, tableFilter]);

  const toggleSort = (key: "name" | "rows" | "size" | "collation") => {
    if (sortKey === key) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(key);
      setSortDir(key === "rows" || key === "size" ? "desc" : "asc");
    }
  };

  const toggleTableSelection = (tableName: string) => {
    setSelectedTables((prev) =>
      prev.includes(tableName)
        ? prev.filter((x) => x !== tableName)
        : [...prev, tableName]
    );
  };

  const allFilteredSelected =
    filteredTables.length > 0 &&
    filteredTables.every((t) => selectedTables.includes(t.name));

  const toggleSelectAllFiltered = () => {
    const filteredNames = filteredTables.map((t) => t.name);
    if (allFilteredSelected) {
      setSelectedTables((prev) => prev.filter((n) => !filteredNames.includes(n)));
    } else {
      setSelectedTables((prev) => Array.from(new Set([...prev, ...filteredNames])));
    }
  };
  const viewCount =
    schemaQuery.data?.namespaces.reduce(
      (sum, ns) => sum + (ns.views?.length ?? 0),
      0
    ) ?? 0;
  const procCount =
    schemaQuery.data?.namespaces.reduce(
      (sum, ns) =>
        sum +
        (ns.routines?.filter((r) => r.routine_type === "procedure").length ?? 0),
      0
    ) ?? 0;
  const funcCount =
    schemaQuery.data?.namespaces.reduce(
      (sum, ns) =>
        sum +
        (ns.routines?.filter((r) => r.routine_type !== "procedure").length ?? 0),
      0
    ) ?? 0;
  const triggerCount =
    schemaQuery.data?.namespaces.reduce(
      (sum, ns) => sum + (ns.triggers?.length ?? 0),
      0
    ) ?? 0;
  const eventCount =
    schemaQuery.data?.namespaces.reduce(
      (sum, ns) => sum + (ns.events?.length ?? 0),
      0
    ) ?? 0;

  const startMutation = useMutation({
    mutationFn: () =>
      api.startCopyJob({
        source_connection_id: sourceId,
        target_connection_id: targetId,
        source_database: effectiveSourceDatabase || null,
        target_database: effectiveTargetDatabase || null,
        mode,
        conflict_policy: conflictPolicy,
        tables: selectedTables,
        transaction_check_tables: txCheckTables,
        batch_size: batchSize,
        include_views: includeViews,
        include_procedures: includeProcedures,
        include_functions: includeFunctions,
        include_triggers: includeTriggers,
        include_events: includeEvents,
        transfer_options: transferOptions,
      }),
    onSuccess: (job) => {
      navigate(`/jobs?id=${encodeURIComponent(job.id)}`);
    },
  });

  const canStart =
    Boolean(sourceId) &&
    Boolean(targetId) &&
    compatible &&
    !dstConn?.is_read_only &&
    !startMutation.isPending;

  return (
    <div className="space-y-4">
      <div className="grid gap-4 md:grid-cols-2">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Source Connection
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
          {schemaQuery.data && schemaQuery.data.available_databases.length > 0 && (
            <div className="mt-3">
              <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                Source Database
              </label>
              <select
                value={effectiveSourceDatabase}
                onChange={(e) => {
                  setSourceDatabase(e.target.value);
                  setSelectedTables([]);
                }}
                className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-white"
              >
                {schemaQuery.data.available_databases.map((db) => (
                  <option key={db} value={db}>
                    {db}
                  </option>
                ))}
              </select>
            </div>
          )}
          {schemaQuery.data && <DatabaseInfoBar schema={schemaQuery.data} />}
        </div>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Target Connection (Same / Compatible Engine)
          </label>
          <select
            value={targetId}
            onChange={(e) => {
              setTargetId(e.target.value);
              setTargetDatabase("");
            }}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white"
          >
            <option value="">Select target...</option>
            {connections.map((c) => (
              <option key={c.id} value={c.id} disabled={c.is_read_only}>
                {c.name} ({c.engine.toUpperCase()})
                {c.is_read_only ? " [READ-ONLY]" : ""}
              </option>
            ))}
          </select>
          {targetSchemaQuery.data &&
            targetSchemaQuery.data.available_databases.length > 0 && (
              <div className="mt-3">
                <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                  Target Database
                </label>
                <select
                  value={effectiveTargetDatabase}
                  onChange={(e) => setTargetDatabase(e.target.value)}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-white"
                >
                  {targetSchemaQuery.data.available_databases.map((db) => (
                    <option key={db} value={db}>
                      {db}
                    </option>
                  ))}
                </select>
              </div>
            )}
          {targetSchemaQuery.data && (
            <DatabaseInfoBar schema={targetSchemaQuery.data} />
          )}
          {dstConn?.is_read_only && (
            <div className="mt-2 flex items-center gap-1.5 text-xs text-amber-400">
              <Lock className="h-3.5 w-3.5" /> Read-only target blocked.
            </div>
          )}
          {!compatible && srcConn && dstConn && (
            <div className="mt-2 text-xs text-rose-400">
              Engine mismatch ({srcConn.engine} → {dstConn.engine}). Use Migrate for cross-engine transfers.
            </div>
          )}
        </div>
      </div>

      <div className="grid gap-4 md:grid-cols-3">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Copy Mode
          </label>
          <select
            value={mode}
            onChange={(e) => setMode(e.target.value as CopyMode)}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white"
          >
            <option value="schema_and_data">Schema & Data</option>
            <option value="schema_only">Schema Only (DDL)</option>
            <option value="data_only">Data Only</option>
          </select>
        </div>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Existing Table Policy
          </label>
          <select
            value={conflictPolicy}
            onChange={(e) =>
              setConflictPolicy(e.target.value as CopyConflictPolicy)
            }
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white"
          >
            <option value="drop_and_recreate">Drop & Recreate</option>
            <option value="truncate_and_load">Truncate & Load</option>
            <option value="fail_if_exists">Fail if Exists</option>
          </select>
        </div>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Batch Size
          </label>
          <input
            type="number"
            min={100}
            max={50000}
            step={500}
            value={batchSize}
            onChange={(e) => setBatchSize(Number(e.target.value) || 10000)}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-white"
          />
        </div>
      </div>

      {/* Transaction & FK Options */}
      <div className="flex flex-wrap items-center gap-5 rounded-xl border border-slate-800 bg-slate-900/60 p-4 text-xs text-slate-200">
        <div className="flex items-center gap-2">
          <span className="text-slate-400">Commit every X rows (0 = per table):</span>
          <input
            type="number"
            min={0}
            max={500000}
            step={1000}
            value={transferOptions.commit_every_rows ?? 0}
            onChange={(e) => {
              const val = Number(e.target.value);
              setTransferOptions({
                ...transferOptions,
                commit_every_rows: val > 0 ? val : null,
              });
            }}
            className="w-28 rounded border border-slate-700 bg-slate-950 px-2 py-1 font-mono text-xs text-white"
          />
        </div>

        <label className="flex cursor-pointer items-center gap-2">
          <input
            type="checkbox"
            checked={transferOptions.disable_foreign_keys}
            onChange={(e) =>
              setTransferOptions({
                ...transferOptions,
                disable_foreign_keys: e.target.checked,
              })
            }
          />
          Disable Foreign Keys
        </label>

        <label className="flex cursor-pointer items-center gap-2">
          <input
            type="checkbox"
            checked={transferOptions.use_transaction}
            onChange={(e) =>
              setTransferOptions({
                ...transferOptions,
                use_transaction: e.target.checked,
              })
            }
          />
          Use Transactions
        </label>

        <label className="flex cursor-pointer items-center gap-2 text-indigo-300">
          <input
            type="checkbox"
            checked={transferOptions.transaction_check}
            onChange={(e) =>
              setTransferOptions({
                ...transferOptions,
                transaction_check: e.target.checked,
              })
            }
          />
          Force Transaction Check on all tables (Upsert)
        </label>

        {mode !== "data_only" && (
          <div className="flex flex-wrap items-center gap-5 border-t border-slate-800/80 pt-3 w-full">
            <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Schema Objects:
            </span>
            <label className="flex cursor-pointer items-center gap-2">
              <input
                type="checkbox"
                checked={includeViews}
                onChange={(e) => setIncludeViews(e.target.checked)}
              />
              Views ({formatNumber(viewCount)})
            </label>
            <label className="flex cursor-pointer items-center gap-2">
              <input
                type="checkbox"
                checked={includeProcedures}
                onChange={(e) => setIncludeProcedures(e.target.checked)}
              />
              Stored Procs ({formatNumber(procCount)})
            </label>
            <label className="flex cursor-pointer items-center gap-2">
              <input
                type="checkbox"
                checked={includeFunctions}
                onChange={(e) => setIncludeFunctions(e.target.checked)}
              />
              Functions ({formatNumber(funcCount)})
            </label>
            <label className="flex cursor-pointer items-center gap-2">
              <input
                type="checkbox"
                checked={includeTriggers}
                onChange={(e) => setIncludeTriggers(e.target.checked)}
              />
              Triggers ({formatNumber(triggerCount)})
            </label>
            <label className="flex cursor-pointer items-center gap-2">
              <input
                type="checkbox"
                checked={includeEvents}
                onChange={(e) => setIncludeEvents(e.target.checked)}
              />
              Events ({formatNumber(eventCount)})
            </label>
          </div>
        )}
      </div>

      {/* Table Picker */}
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h3 className="text-sm font-semibold text-white">
              Tables to Clone
            </h3>
            <p className="text-xs text-slate-400">
              {selectedTables.length === 0
                ? `All ${formatNumber(allTables.length)} tables will be cloned`
                : `${formatNumber(selectedTables.length)} of ${formatNumber(allTables.length)} tables selected`}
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
              disabled={allTables.length === 0}
              onClick={() => setSelectedTables(allTables.map((t) => t.name))}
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
              disabled={!canStart}
              onClick={() => startMutation.mutate()}
              className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
            >
              <Play className="h-3.5 w-3.5" />
              {startMutation.isPending ? "Starting Clone..." : "Start Clone Job"}
            </button>
          </div>
        </div>

        {schemaQuery.isLoading && (
          <div className="mt-3 text-xs text-slate-400">
            Introspecting source tables...
          </div>
        )}

        {schemaQuery.error && (
          <div className="mt-3 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-300">
            Failed to load source schema: {schemaQuery.error.message}
          </div>
        )}

        {!schemaQuery.isLoading && sourceId && allTables.length === 0 && (
          <div className="mt-3 text-xs text-slate-500">
            No tables found in source database.
          </div>
        )}

        {startMutation.error && (
          <div className="mt-3 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-300">
            {startMutation.error.message}
          </div>
        )}

        {allTables.length > 0 && (
          <div className="mt-3 max-h-96 overflow-auto rounded-lg border border-slate-800 bg-slate-950/50">
            <table className="w-full border-collapse text-left text-xs">
              <thead className="sticky top-0 z-10 border-b border-slate-800 bg-slate-900 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                <tr>
                  <th className="w-10 px-3 py-2.5">
                    <input
                      type="checkbox"
                      checked={allFilteredSelected}
                      onChange={toggleSelectAllFiltered}
                      title="Select / deselect all visible tables"
                      className="cursor-pointer"
                    />
                  </th>
                  <th className="px-3 py-2.5">
                    <button
                      type="button"
                      onClick={() => toggleSort("name")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Table
                      <ArrowUpDown className="h-3 w-3 opacity-60" />
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">
                    <button
                      type="button"
                      onClick={() => toggleSort("rows")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Rows
                      <ArrowUpDown className="h-3 w-3 opacity-60" />
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">
                    <button
                      type="button"
                      onClick={() => toggleSort("size")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Size
                      <ArrowUpDown className="h-3 w-3 opacity-60" />
                    </button>
                  </th>
                  <th className="px-3 py-2.5">
                    <button
                      type="button"
                      onClick={() => toggleSort("collation")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Collate
                      <ArrowUpDown className="h-3 w-3 opacity-60" />
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">Tx Check</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-800/70">
                {filteredTables.length === 0 ? (
                  <tr>
                    <td
                      colSpan={6}
                      className="px-3 py-6 text-center text-xs text-slate-500"
                    >
                      No tables match "{tableFilter}".
                    </td>
                  </tr>
                ) : (
                  filteredTables.map((t) => {
                    const checked = selectedTables.includes(t.name);
                    const txChecked = txCheckTables.includes(t.name);
                    return (
                      <tr
                        key={`${t.schema}.${t.name}`}
                        onClick={() => toggleTableSelection(t.name)}
                        className={`cursor-pointer transition-colors ${
                          checked
                            ? "bg-indigo-950/35 text-white hover:bg-indigo-950/50"
                            : "text-slate-300 hover:bg-slate-900/70"
                        }`}
                      >
                        <td
                          className="px-3 py-2"
                          onClick={(e) => e.stopPropagation()}
                        >
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={() => toggleTableSelection(t.name)}
                            className="cursor-pointer"
                          />
                        </td>
                        <td className="px-3 py-2 font-mono">
                          {hasMultipleNamespaces && (
                            <span className="mr-1 text-slate-500">
                              {t.schema}.
                            </span>
                          )}
                          <span>{t.name}</span>
                        </td>
                        <td className="px-3 py-2 text-right font-mono tabular-nums text-slate-300">
                          {t.row_count_estimate != null
                            ? formatNumber(t.row_count_estimate)
                            : "—"}
                        </td>
                        <td className="px-3 py-2 text-right font-mono tabular-nums text-slate-300">
                          {formatBytes(t.size_bytes)}
                        </td>
                        <td className="px-3 py-2 font-mono text-slate-400">
                          {t.collation ?? "—"}
                        </td>
                        <td
                          className="px-3 py-2 text-right"
                          onClick={(e) => e.stopPropagation()}
                        >
                          <button
                            type="button"
                            onClick={() =>
                              setTxCheckTables((prev) =>
                                txChecked
                                  ? prev.filter((x) => x !== t.name)
                                  : [...prev, t.name]
                              )
                            }
                            title="Enable per-table Transaction Check (Upsert & delta sync on resume)"
                            className={`rounded px-2 py-0.5 font-sans text-[10px] font-medium transition ${
                              txChecked || transferOptions.transaction_check
                                ? "bg-indigo-600/40 text-indigo-200 ring-1 ring-indigo-500/60"
                                : "bg-slate-800 text-slate-400 hover:text-slate-200"
                            }`}
                          >
                            Tx Check
                          </button>
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
