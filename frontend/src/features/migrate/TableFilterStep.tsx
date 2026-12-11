import { Lock, Search } from "lucide-react";
import { useState } from "react";
import { formatNumber } from "../../lib/formatNumber";
import type {
  ConnectionPublic,
  NormalizedSchema,
  TableMigrationSpec,
} from "../../types/api";

interface TableFilterStepProps {
  connections: ConnectionPublic[];
  sourceId: string;
  targetId: string;
  sourceDatabase: string;
  targetDatabase: string;
  onChangeSource: (id: string) => void;
  onChangeTarget: (id: string) => void;
  onChangeSourceDatabase: (db: string) => void;
  onChangeTargetDatabase: (db: string) => void;
  sourceSchema: NormalizedSchema | undefined;
  targetSchema: NormalizedSchema | undefined;
  schemaLoading: boolean;
  schemaError: string | null;
  selectedTables: Record<string, TableMigrationSpec>;
  onChangeSelectedTables: (next: Record<string, TableMigrationSpec>) => void;
}

export function TableFilterStep({
  connections,
  sourceId,
  targetId,
  sourceDatabase,
  targetDatabase,
  onChangeSource,
  onChangeTarget,
  onChangeSourceDatabase,
  onChangeTargetDatabase,
  sourceSchema,
  targetSchema,
  schemaLoading,
  schemaError,
  selectedTables,
  onChangeSelectedTables,
}: TableFilterStepProps) {
  const [filterText, setFilterText] = useState("");
  const [expandedTable, setExpandedTable] = useState<string | null>(null);

  const allTables =
    sourceSchema?.namespaces.flatMap((ns) => ns.tables) ?? [];
  const targetTableNames =
    targetSchema?.namespaces.flatMap((ns) => ns.tables.map((t) => t.name)) ?? [];
  const filteredTables = allTables.filter((t) =>
    t.name.toLowerCase().includes(filterText.trim().toLowerCase())
  );

  const targetConn = connections.find((c) => c.id === targetId);

  const toggleTable = (tableName: string, allColumns: string[]) => {
    const next = { ...selectedTables };
    if (next[tableName]) {
      delete next[tableName];
    } else {
      next[tableName] = {
        table_name: tableName,
        target_table_name: tableName,
        included_columns: allColumns,
        where_clause: "",
        id_min: null,
        id_max: null,
        transaction_check: false,
        column_renames: {},
        column_type_overrides: {},
        column_transforms: {},
        split_rules: [],
        merge_rules: [],
      };
    }
    onChangeSelectedTables(next);
  };

  const selectAll = () => {
    const next: Record<string, TableMigrationSpec> = {};
    for (const t of filteredTables) {
      next[t.name] = selectedTables[t.name] ?? {
        table_name: t.name,
        target_table_name: t.name,
        included_columns: t.columns.map((c) => c.name),
        where_clause: "",
        id_min: null,
        id_max: null,
        transaction_check: false,
        column_renames: {},
        column_type_overrides: {},
        column_transforms: {},
        split_rules: [],
        merge_rules: [],
      };
    }
    onChangeSelectedTables(next);
  };

  const clearAll = () => {
    onChangeSelectedTables({});
  };

  const updateSpec = (tableName: string, patch: Partial<TableMigrationSpec>) => {
    const cur = selectedTables[tableName];
    if (!cur) return;
    onChangeSelectedTables({
      ...selectedTables,
      [tableName]: { ...cur, ...patch },
    });
  };

  return (
    <div className="space-y-4">
      {/* Source & Target Connection Pickers */}
      <div className="grid gap-4 md:grid-cols-2">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Source Connection
          </label>
          <select
            value={sourceId}
            onChange={(e) => onChangeSource(e.target.value)}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
          >
            <option value="">Select source database...</option>
            {connections.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.engine.toUpperCase()})
              </option>
            ))}
          </select>
          {sourceSchema && sourceSchema.available_databases.length > 0 && (
            <div className="mt-3">
              <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                Source Database
              </label>
              <select
                value={sourceDatabase || sourceSchema.database_name}
                onChange={(e) => onChangeSourceDatabase(e.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
              >
                {sourceSchema.available_databases.map((db) => (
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
            Target Connection
          </label>
          <select
            value={targetId}
            onChange={(e) => onChangeTarget(e.target.value)}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
          >
            <option value="">Select writable target database...</option>
            {connections.map((c) => (
              <option key={c.id} value={c.id} disabled={c.is_read_only}>
                {c.name} ({c.engine.toUpperCase()})
                {c.is_read_only ? " [READ-ONLY]" : ""}
              </option>
            ))}
          </select>
          {targetSchema && targetSchema.available_databases.length > 0 && (
            <div className="mt-3">
              <label className="block text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                Target Database
              </label>
              <select
                value={targetDatabase || targetSchema.database_name}
                onChange={(e) => onChangeTargetDatabase(e.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
              >
                {targetSchema.available_databases.map((db) => (
                  <option key={db} value={db}>
                    {db}
                  </option>
                ))}
              </select>
            </div>
          )}
          {targetConn?.is_read_only && (
            <div className="mt-2 flex items-center gap-1.5 text-xs text-amber-400">
              <Lock className="h-3.5 w-3.5" />
              Read-only connections cannot be used as migration targets.
            </div>
          )}
        </div>
      </div>

      {/* Table Selection Matrix */}
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h3 className="text-sm font-semibold text-white">
              Tables, Columns & Row Filters
            </h3>
            <p className="text-xs text-slate-400">
              {formatNumber(Object.keys(selectedTables).length)} of {formatNumber(allTables.length)} tables selected
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative">
              <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-500" />
              <input
                type="text"
                value={filterText}
                onChange={(e) => setFilterText(e.target.value)}
                placeholder="Filter tables..."
                className="rounded-lg border border-slate-700 bg-slate-950 py-1.5 pr-3 pl-8 text-xs text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
              />
            </div>
            <button
              type="button"
              onClick={selectAll}
              disabled={filteredTables.length === 0}
              className="rounded-lg border border-slate-700 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-slate-800 disabled:opacity-40"
            >
              Select All
            </button>
            <button
              type="button"
              onClick={clearAll}
              className="rounded-lg border border-slate-700 px-2.5 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
            >
              Clear
            </button>
          </div>
        </div>

        {schemaLoading && (
          <div className="mt-4 text-xs text-slate-400">
            Introspecting source schema...
          </div>
        )}

        {schemaError && (
          <div className="mt-4 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-300">
            Failed to load source schema: {schemaError}
          </div>
        )}

        {!schemaLoading && sourceId && filteredTables.length === 0 && (
          <div className="mt-4 text-xs text-slate-500">
            No tables found matching filter.
          </div>
        )}

        <div className="mt-3 max-h-[380px] space-y-2 overflow-y-auto pr-1">
          {targetTableNames.length > 0 && (
            <datalist id="target-table-options">
              {targetTableNames.map((tn) => (
                <option key={tn} value={tn} />
              ))}
            </datalist>
          )}
          {filteredTables.map((t) => {
            const spec = selectedTables[t.name];
            const isSelected = Boolean(spec);
            const isExpanded = expandedTable === t.name;
            const colNames = t.columns.map((c) => c.name);
            const autoIncCol = t.columns.find((c) => c.is_auto_increment);

            return (
              <div
                key={t.name}
                className={`rounded-lg border p-3 transition ${
                  isSelected
                    ? "border-indigo-500/40 bg-indigo-950/20"
                    : "border-slate-800 bg-slate-950/60"
                }`}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <label className="flex cursor-pointer items-center gap-2.5">
                    <input
                      type="checkbox"
                      checked={isSelected}
                      onChange={() => toggleTable(t.name, colNames)}
                      className="h-4 w-4 rounded border-slate-600 bg-slate-900 text-indigo-600"
                    />
                    <span className="font-mono text-xs font-semibold text-white">
                      {t.name}
                    </span>
                    <span className="text-[11px] text-slate-400">
                      ({formatNumber(t.columns.length)} cols
                      {t.row_count_estimate != null
                        ? `, ~${formatNumber(t.row_count_estimate)} rows`
                        : ""}
                      )
                    </span>
                    {!t.primary_key?.columns.length && (
                      <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-300">
                        Keyless
                      </span>
                    )}
                  </label>

                  {isSelected && spec && (
                    <div className="flex items-center gap-2.5">
                      <button
                        type="button"
                        onClick={() =>
                          updateSpec(t.name, {
                            transaction_check: !spec.transaction_check,
                          })
                        }
                        title="Enable per-table Transaction Check (Upsert & delta sync on resume)"
                        className={`rounded px-2 py-0.5 text-[11px] font-medium transition ${
                          spec.transaction_check
                            ? "bg-indigo-600/35 text-indigo-200 ring-1 ring-indigo-500/60"
                            : "border border-slate-700 bg-slate-900 text-slate-400 hover:text-slate-200"
                        }`}
                      >
                        Tx Check{spec.transaction_check ? ": ON" : ""}
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          setExpandedTable(isExpanded ? null : t.name)
                        }
                        className="text-xs text-indigo-400 hover:text-indigo-300"
                      >
                        {isExpanded ? "Hide Filters" : "Filters"}
                      </button>
                    </div>
                  )}
                </div>

                {isSelected && isExpanded && spec && (
                  <div className="mt-3 space-y-3 border-t border-slate-800 pt-3">
                    <div className="grid gap-3 md:grid-cols-3">
                      <div>
                        <label className="block text-[11px] text-slate-400">
                          Target Table Name
                        </label>
                        <input
                          type="text"
                          list={targetTableNames.length > 0 ? "target-table-options" : undefined}
                          value={spec.target_table_name ?? t.name}
                          onChange={(e) =>
                            updateSpec(t.name, {
                              target_table_name: e.target.value,
                            })
                          }
                          className="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-xs text-white"
                        />
                      </div>
                      <div>
                        <label className="block text-[11px] text-slate-400">
                          Optional WHERE Filter (AST Validated)
                        </label>
                        <input
                          type="text"
                          value={spec.where_clause ?? ""}
                          onChange={(e) =>
                            updateSpec(t.name, { where_clause: e.target.value })
                          }
                          placeholder="e.g. created_at >= '2025-01-01'"
                          className="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-xs text-white placeholder-slate-600"
                        />
                      </div>
                      <div>
                        <label className="block text-[11px] text-slate-400">
                          Updated-At Column (for Transaction Check)
                        </label>
                        <input
                          type="text"
                          value={spec.updated_at_column ?? ""}
                          onChange={(e) =>
                            updateSpec(t.name, {
                              updated_at_column: e.target.value,
                            })
                          }
                          placeholder="e.g. updated_at"
                          className="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-xs text-white placeholder-slate-600"
                        />
                      </div>
                    </div>

                    <label className="flex cursor-pointer items-center gap-2 text-xs text-indigo-300">
                      <input
                        type="checkbox"
                        checked={Boolean(spec.transaction_check)}
                        onChange={(e) =>
                          updateSpec(t.name, {
                            transaction_check: e.target.checked,
                          })
                        }
                        className="h-3.5 w-3.5 rounded border-slate-600 bg-slate-900 text-indigo-600"
                      />
                      Transaction Check (Upsert & sync updated rows on resume for this table)
                    </label>

                    {autoIncCol && (
                      <div className="grid gap-3 rounded-lg border border-slate-800/80 bg-slate-900/50 p-2.5 md:grid-cols-2">
                        <div>
                          <label className="block text-[11px] text-slate-400">
                            Optional Min ID (<span className="font-mono text-indigo-300">{autoIncCol.name} &gt;=</span>)
                          </label>
                          <input
                            type="number"
                            value={spec.id_min ?? ""}
                            onChange={(e) =>
                              updateSpec(t.name, {
                                id_min: e.target.value === "" ? null : Number(e.target.value),
                              })
                            }
                            placeholder="No minimum"
                            className="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-xs text-white placeholder-slate-600"
                          />
                        </div>
                        <div>
                          <label className="block text-[11px] text-slate-400">
                            Optional Max ID (<span className="font-mono text-indigo-300">{autoIncCol.name} &lt;=</span>)
                          </label>
                          <input
                            type="number"
                            value={spec.id_max ?? ""}
                            onChange={(e) =>
                              updateSpec(t.name, {
                                id_max: e.target.value === "" ? null : Number(e.target.value),
                              })
                            }
                            placeholder="No maximum"
                            className="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-xs text-white placeholder-slate-600"
                          />
                        </div>
                      </div>
                    )}

                    <div>
                      <div className="mb-1.5 text-[11px] text-slate-400">
                        Included Columns ({formatNumber(spec.included_columns.length)}/{formatNumber(colNames.length)})
                      </div>
                      <div className="flex flex-wrap gap-2">
                        {t.columns.map((col) => {
                          const checked = spec.included_columns.includes(col.name);
                          return (
                            <label
                              key={col.name}
                              className="flex cursor-pointer items-center gap-1.5 rounded border border-slate-800 bg-slate-900 px-2 py-1 text-[11px] text-slate-200"
                            >
                              <input
                                type="checkbox"
                                checked={checked}
                                onChange={() => {
                                  const nextCols = checked
                                    ? spec.included_columns.filter((c) => c !== col.name)
                                    : [...spec.included_columns, col.name];
                                  updateSpec(t.name, { included_columns: nextCols });
                                }}
                              />
                              <span className="font-mono">{col.name}</span>
                            </label>
                          );
                        })}
                      </div>
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
