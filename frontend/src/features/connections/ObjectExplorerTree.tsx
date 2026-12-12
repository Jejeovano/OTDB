import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Columns3,
  Eraser,
  FolderTree,
  FolderX,
  Hash,
  KeyRound,
  Link2,
  ListOrdered,
  Pencil,
  Plus,
  Search,
  Table2,
  Trash2,
} from "lucide-react";
import type { NormalizedSchema, NormalizedTable } from "../../types/api";
import { formatBytes, formatNumber } from "../../lib/formatNumber";
import type { DatabaseActionKind } from "./DatabaseActionModal";
import type { TableActionKind } from "./TableActionModal";

interface Props {
  schema: NormalizedSchema | undefined;
  isLoading: boolean;
  error: Error | null;
  isReadOnly?: boolean;
  onSelectDatabase?: (db: string) => void;
  onCreateDatabase?: () => void;
  onDatabaseAction?: (action: DatabaseActionKind, databaseName: string) => void;
  onTableAction?: (
    action: TableActionKind,
    schemaName: string,
    table: NormalizedTable
  ) => void;
}

function summarizeTables(tables: NormalizedTable[]) {
  const hasRows = tables.some((t) => t.row_count_estimate != null);
  const totalRows = tables.reduce(
    (sum, t) => sum + (t.row_count_estimate ?? 0),
    0
  );
  const hasSize = tables.some((t) => t.size_bytes != null);
  const totalSize = tables.reduce((sum, t) => sum + (t.size_bytes ?? 0), 0);
  return { hasRows, totalRows, hasSize, totalSize };
}

export function ObjectExplorerTree({
  schema,
  isLoading,
  error,
  isReadOnly = false,
  onSelectDatabase,
  onCreateDatabase,
  onDatabaseAction,
  onTableAction,
}: Props) {
  const [filter, setFilter] = useState("");
  const [expandedSchemas, setExpandedSchemas] = useState<Record<string, boolean>>({});
  const [expandedTables, setExpandedTables] = useState<Record<string, boolean>>({});

  if (isLoading) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-slate-400">
        Introspecting database catalog...
      </div>
    );
  }

  if (error) {
    return (
      <div className="m-6 rounded-lg border border-rose-500/40 bg-rose-950/40 p-4 text-xs text-rose-200">
        <div className="font-semibold">Schema Introspection Failed</div>
        <div className="mt-1">{error.message}</div>
      </div>
    );
  }

  if (!schema) {
    return (
      <div className="flex h-full flex-col items-center justify-center p-8 text-center text-slate-500">
        <FolderTree className="mb-3 h-10 w-10 text-slate-700" />
        <p className="text-sm font-medium text-slate-300">Object Explorer</p>
        <p className="mt-1 max-w-xs text-xs">
          Select a connection and click Inspect Schema to browse tables, columns,
          keys, indexes, and sequences.
        </p>
      </div>
    );
  }

  const normalizedFilter = filter.trim().toLowerCase();
  const allTables = schema.namespaces.flatMap((ns) => ns.tables);
  const { hasRows, totalRows, hasSize, totalSize } = summarizeTables(allTables);

  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 px-5 py-3">
        <div>
          <div className="flex items-center gap-2 text-sm font-semibold text-white">
            <span>{schema.database_name}</span>
            <span className="rounded bg-slate-800 px-2 py-0.5 text-[11px] font-mono text-indigo-300">
              {schema.engine}
            </span>
          </div>
          <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-slate-400">
            <span className="truncate">{schema.server_version}</span>
            {schema.default_charset && <span>• {schema.default_charset}</span>}
            {schema.default_collation && (
              <span>• {schema.default_collation}</span>
            )}
            <span>
              • {formatNumber(allTables.length)} table{allTables.length === 1 ? "" : "s"}
            </span>
            <span>
              • {hasRows ? `${formatNumber(totalRows)} row${totalRows === 1 ? "" : "s"}` : "— rows"}
            </span>
            <span>• {hasSize ? formatBytes(totalSize) : "—"}</span>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {!isReadOnly && onDatabaseAction && (
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => onDatabaseAction("truncate", schema.database_name)}
                title="Truncate all tables in this database (keep structure)"
                className="flex items-center gap-1 rounded-md border border-amber-500/40 bg-amber-950/30 px-2.5 py-1 text-[11px] font-medium text-amber-200 hover:bg-amber-900/40"
              >
                <Eraser className="h-3 w-3" />
                Truncate DB
              </button>
              <button
                type="button"
                onClick={() => onDatabaseAction("empty", schema.database_name)}
                title="Drop all tables and objects in this database (keep database)"
                className="flex items-center gap-1 rounded-md border border-rose-500/40 bg-rose-950/30 px-2.5 py-1 text-[11px] font-medium text-rose-200 hover:bg-rose-900/40"
              >
                <FolderX className="h-3 w-3" />
                Empty DB
              </button>
              <button
                type="button"
                disabled={schema.engine === "sqlite"}
                onClick={() => onDatabaseAction("drop", schema.database_name)}
                title={
                  schema.engine === "sqlite"
                    ? "SQLite uses file-based databases"
                    : "Drop this entire database"
                }
                className="flex items-center gap-1 rounded-md border border-rose-500/50 bg-rose-950/50 px-2.5 py-1 text-[11px] font-medium text-rose-200 hover:bg-rose-900/60 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <Trash2 className="h-3 w-3" />
                Drop DB
              </button>
            </div>
          )}
          <div className="relative w-48 sm:w-56">
            <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-500" />
            <input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Filter tables..."
              className="w-full rounded-md border border-slate-800 bg-slate-950 py-1.5 pl-8 pr-3 text-xs text-white placeholder:text-slate-600 focus:border-indigo-500 focus:outline-none"
            />
          </div>
        </div>
      </div>

      {schema.available_databases && schema.available_databases.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 border-b border-slate-800 bg-slate-900/40 px-5 py-2.5">
          <span className="mr-1 text-[11px] font-medium text-slate-400">
            Databases ({formatNumber(schema.available_databases.length)}):
          </span>
          {schema.available_databases.map((db) => {
            const active = db === schema.database_name;
            return (
              <button
                key={db}
                type="button"
                onClick={() => onSelectDatabase?.(db)}
                className={[
                  "rounded-md px-2.5 py-1 font-mono text-[11px] transition-colors",
                  active
                    ? "bg-indigo-600 font-semibold text-white"
                    : "border border-slate-800 bg-slate-950 text-slate-300 hover:border-slate-700 hover:bg-slate-800",
                ].join(" ")}
              >
                {db}
              </button>
            );
          })}
          {onCreateDatabase && (
            <button
              type="button"
              onClick={onCreateDatabase}
              className="flex items-center gap-1 rounded-md border border-dashed border-indigo-500/50 bg-indigo-950/30 px-2.5 py-1 text-[11px] font-medium text-indigo-300 hover:bg-indigo-900/40"
            >
              <Plus className="h-3 w-3" />
              New Database
            </button>
          )}
        </div>
      )}

      <div className="flex-1 space-y-2 overflow-y-auto p-4 font-mono text-xs">
        {schema.namespaces.map((ns) => {
          const filteredTables = ns.tables.filter((t) =>
            t.name.toLowerCase().includes(normalizedFilter)
          );
          const nsSummary = summarizeTables(filteredTables);
          const isOpen = expandedSchemas[ns.name] ?? true;

          return (
            <div key={ns.name} className="rounded-lg border border-slate-800/80 bg-slate-900/40">
              <button
                type="button"
                onClick={() =>
                  setExpandedSchemas((prev) => ({ ...prev, [ns.name]: !isOpen }))
                }
                className="flex w-full items-center justify-between px-3 py-2 text-left text-slate-200 hover:bg-slate-800/50"
              >
                <span className="flex items-center gap-2 font-semibold">
                  {isOpen ? (
                    <ChevronDown className="h-3.5 w-3.5 text-slate-400" />
                  ) : (
                    <ChevronRight className="h-3.5 w-3.5 text-slate-400" />
                  )}
                  {ns.name}
                </span>
                <span className="text-[11px] text-slate-500">
                  {formatNumber(filteredTables.length)} tables • {formatNumber(ns.sequences.length)} seqs
                  {nsSummary.hasRows ? ` • ${formatNumber(nsSummary.totalRows)} rows` : ""}
                  {nsSummary.hasSize ? ` • ${formatBytes(nsSummary.totalSize)}` : ""}
                </span>
              </button>

              {isOpen && (
                <div className="space-y-1 border-t border-slate-800/70 p-2">
                  {filteredTables.map((table) => (
                    <TableNode
                      key={`${ns.name}.${table.name}`}
                      table={table}
                      expanded={Boolean(expandedTables[`${ns.name}.${table.name}`])}
                      onToggle={() =>
                        setExpandedTables((prev) => ({
                          ...prev,
                          [`${ns.name}.${table.name}`]: !prev[`${ns.name}.${table.name}`],
                        }))
                      }
                      onAction={
                        !isReadOnly && onTableAction
                          ? (action) => onTableAction(action, ns.name, table)
                          : undefined
                      }
                    />
                  ))}

                  {ns.sequences.length > 0 && (
                    <div className="mt-2 border-t border-slate-800/60 pt-2">
                      <div className="mb-1 flex items-center gap-1.5 px-2 text-[11px] text-slate-400">
                        <ListOrdered className="h-3 w-3" />
                        Sequences ({formatNumber(ns.sequences.length)})
                      </div>
                      {ns.sequences.map((seq) => (
                        <div
                          key={seq.name}
                          className="flex items-center justify-between rounded px-4 py-1 text-[11px] text-slate-300 hover:bg-slate-800/40"
                        >
                          <span>{seq.name}</span>
                          <span className="text-slate-500">
                            {seq.current_value !== null ? `val=${formatNumber(seq.current_value)}` : seq.data_type}
                          </span>
                        </div>
                      ))}
                    </div>
                  )}

                  {(ns.views?.length ?? 0) > 0 && (
                    <SchemaObjectFolder
                      title="Views"
                      items={ns.views!.map((v) => v.name)}
                    />
                  )}
                  {(ns.routines?.filter((r) => r.routine_type === "procedure").length ?? 0) > 0 && (
                    <SchemaObjectFolder
                      title="Stored Procs"
                      items={ns.routines!
                        .filter((r) => r.routine_type === "procedure")
                        .map((r) => r.name)}
                    />
                  )}
                  {(ns.routines?.filter((r) => r.routine_type !== "procedure").length ?? 0) > 0 && (
                    <SchemaObjectFolder
                      title="Functions"
                      items={ns.routines!
                        .filter((r) => r.routine_type !== "procedure")
                        .map((r) => r.name)}
                    />
                  )}
                  {(ns.triggers?.length ?? 0) > 0 && (
                    <SchemaObjectFolder
                      title="Triggers"
                      items={ns.triggers!.map((tr) => `${tr.name} (${tr.table_name})`)}
                    />
                  )}
                  {(ns.events?.length ?? 0) > 0 && (
                    <SchemaObjectFolder
                      title="Events"
                      items={ns.events!.map((ev) => ev.name)}
                    />
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function SchemaObjectFolder({ title, items }: { title: string; items: string[] }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="mt-2 border-t border-slate-800/60 pt-2">
      <button
        type="button"
        onClick={() => setOpen((p) => !p)}
        className="mb-1 flex w-full items-center gap-1.5 px-2 text-left text-[11px] text-slate-400 hover:text-slate-200"
      >
        {open ? <ChevronDown className="h-3 w-3" /> : <ChevronRight className="h-3 w-3" />}
        <span>
          {title} ({formatNumber(items.length)})
        </span>
      </button>
      {open &&
        items.map((name) => (
          <div
            key={name}
            className="truncate rounded px-5 py-1 text-[11px] text-slate-300 hover:bg-slate-800/40"
          >
            {name}
          </div>
        ))}
    </div>
  );
}

function TableNode({
  table,
  expanded,
  onToggle,
  onAction,
}: {
  table: NormalizedTable;
  expanded: boolean;
  onToggle: () => void;
  onAction?: (action: TableActionKind) => void;
}) {
  const pkSet = new Set(table.primary_key?.columns ?? []);
  const hasAutoIncrement = table.columns.some((c) => c.is_auto_increment);

  return (
    <div className="rounded border border-transparent hover:border-slate-800">
      <div className="flex items-center justify-between gap-2 rounded px-2 py-1.5 hover:bg-slate-800/50">
        <button
          type="button"
          onClick={onToggle}
          className="flex min-w-0 flex-1 items-center justify-between gap-2 text-left"
        >
          <span className="flex min-w-0 items-center gap-2 text-slate-200">
            {expanded ? (
              <ChevronDown className="h-3.5 w-3.5 shrink-0 text-slate-500" />
            ) : (
              <ChevronRight className="h-3.5 w-3.5 shrink-0 text-slate-500" />
            )}
            <Table2 className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
            <span className="truncate">{table.name}</span>
          </span>
          <span className="shrink-0 text-[11px] text-slate-500">
            {formatNumber(table.columns.length)} cols
            {table.row_count_estimate !== null ? ` • ~${formatNumber(table.row_count_estimate)} rows` : ""}
            {table.size_bytes !== null && table.size_bytes !== undefined
              ? ` • ${formatBytes(table.size_bytes)}`
              : ""}
            {table.auto_increment_value !== null && table.auto_increment_value !== undefined
              ? ` • next AI=${formatNumber(table.auto_increment_value)}`
              : ""}
          </span>
        </button>

        {onAction && (
          <div className="flex shrink-0 items-center gap-0.5 border-l border-slate-800 pl-2">
            {hasAutoIncrement && (
              <button
                type="button"
                title="Set Auto-Increment"
                onClick={() => onAction("auto_increment")}
                className="rounded p-1 text-slate-400 hover:bg-slate-700/70 hover:text-indigo-300"
              >
                <Hash className="h-3 w-3" />
              </button>
            )}
            <button
              type="button"
              title="Rename Table"
              onClick={() => onAction("rename")}
              className="rounded p-1 text-slate-400 hover:bg-slate-700/70 hover:text-slate-100"
            >
              <Pencil className="h-3 w-3" />
            </button>
            <button
              type="button"
              title="Truncate Table"
              onClick={() => onAction("truncate")}
              className="rounded p-1 text-slate-400 hover:bg-amber-950/60 hover:text-amber-300"
            >
              <Eraser className="h-3 w-3" />
            </button>
            <button
              type="button"
              title="Drop Table"
              onClick={() => onAction("drop")}
              className="rounded p-1 text-slate-400 hover:bg-rose-950/60 hover:text-rose-300"
            >
              <Trash2 className="h-3 w-3" />
            </button>
          </div>
        )}
      </div>

      {expanded && (
        <div className="ml-6 space-y-2 border-l border-slate-800 py-1.5 pl-3">
          <div>
            <div className="mb-1 flex items-center gap-1 text-[10px] uppercase tracking-wider text-slate-500">
              <Columns3 className="h-3 w-3" />
              Columns
            </div>
            {table.columns.map((col) => {
              const isPk = pkSet.has(col.name);
              return (
                <div
                  key={col.name}
                  className="flex items-center justify-between rounded px-1.5 py-0.5 hover:bg-slate-800/40"
                >
                  <span className="flex items-center gap-1.5 text-slate-300">
                    {isPk && <KeyRound className="h-3 w-3 text-amber-400" />}
                    <span>{col.name}</span>
                    {!col.is_nullable && (
                      <span className="text-[10px] text-rose-400">*</span>
                    )}
                  </span>
                  <span className="text-[11px] text-slate-400">
                    {col.native_type}
                    {col.is_auto_increment ? " AUTO" : ""}
                  </span>
                </div>
              );
            })}
          </div>

          {table.foreign_keys.length > 0 && (
            <div>
              <div className="mb-1 flex items-center gap-1 text-[10px] uppercase tracking-wider text-slate-500">
                <Link2 className="h-3 w-3" />
                Foreign Keys
              </div>
              {table.foreign_keys.map((fk) => (
                <div key={fk.name} className="px-1.5 py-0.5 text-[11px] text-emerald-300/90">
                  {fk.columns.join(", ")} → {fk.referenced_table}(
                  {fk.referenced_columns.join(", ")})
                </div>
              ))}
            </div>
          )}

          {table.indexes.length > 0 && (
            <div>
              <div className="mb-1 text-[10px] uppercase tracking-wider text-slate-500">
                Indexes
              </div>
              {table.indexes.map((idx) => (
                <div key={idx.name} className="px-1.5 py-0.5 text-[11px] text-slate-400">
                  {idx.name} ({idx.columns.join(", ")})
                  {idx.is_unique ? " [UNIQUE]" : ""}
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
