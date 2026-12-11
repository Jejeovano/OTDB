import { useState } from "react";
import { AlertTriangle, Hash, Pencil, X } from "lucide-react";
import type { EngineKind, NormalizedTable } from "../../types/api";

export type TableActionKind = "truncate" | "drop" | "rename" | "auto_increment";

interface Props {
  action: TableActionKind;
  engine: EngineKind;
  schemaName: string;
  table: NormalizedTable;
  onClose: () => void;
  onConfirm: (params: {
    newName?: string;
    column?: string;
    nextValue?: number;
  }) => Promise<void>;
}

export function TableActionModal({
  action,
  engine,
  schemaName,
  table,
  onClose,
  onConfirm,
}: Props) {
  const autoIncColumns = table.columns.filter((c) => c.is_auto_increment);
  const [newName, setNewName] = useState(table.name);
  const [selectedColumn, setSelectedColumn] = useState(
    autoIncColumns[0]?.name ?? table.primary_key?.columns[0] ?? ""
  );
  const [nextValue, setNextValue] = useState(
    String(table.auto_increment_value ?? 1)
  );
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isDestructive = action === "truncate" || action === "drop";

  const title =
    action === "truncate"
      ? "Truncate Table"
      : action === "drop"
        ? "Drop Table"
        : action === "rename"
          ? "Rename Table"
          : "Set Auto-Increment";

  const sqlPreview = (() => {
    const qualified =
      engine === "sqlite"
        ? `"${table.name}"`
        : engine === "postgres"
          ? `"${schemaName}"."${table.name}"`
          : `\`${schemaName}\`.\`${table.name}\``;

    if (action === "truncate") {
      if (engine === "sqlite") return `DELETE FROM ${qualified};`;
      if (engine === "postgres") return `TRUNCATE TABLE ${qualified} CASCADE;`;
      return `TRUNCATE TABLE ${qualified};`;
    }
    if (action === "drop") {
      return engine === "postgres"
        ? `DROP TABLE IF EXISTS ${qualified} CASCADE;`
        : `DROP TABLE IF EXISTS ${qualified};`;
    }
    if (action === "rename") {
      const target = newName.trim() || "<new_name>";
      return `ALTER TABLE ${qualified} RENAME TO ${target};`;
    }
    const val = Number.parseInt(nextValue, 10) || 1;
    if (engine === "postgres") {
      return `SELECT setval(pg_get_serial_sequence('${schemaName}.${table.name}', '${selectedColumn || "<column>"}'), ${val}, false);`;
    }
    if (engine === "sqlite") {
      return `UPDATE sqlite_sequence SET seq = ${Math.max(0, val - 1)} WHERE name = '${table.name}';`;
    }
    return `ALTER TABLE ${qualified} AUTO_INCREMENT = ${val};`;
  })();

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);

    if (action === "rename") {
      const trimmed = newName.trim();
      if (!trimmed) {
        setError("New table name is required.");
        return;
      }
      if (trimmed.length > 64) {
        setError("Table name must be 64 characters or fewer.");
        return;
      }
      if (trimmed === table.name) {
        setError("New table name must be different from the current name.");
        return;
      }
    }

    if (action === "auto_increment") {
      const parsed = Number.parseInt(nextValue, 10);
      if (!Number.isFinite(parsed) || parsed < 1) {
        setError("Next auto-increment value must be an integer >= 1.");
        return;
      }
      if (engine === "postgres" && !selectedColumn.trim()) {
        setError("Column name is required to update a PostgreSQL sequence.");
        return;
      }
    }

    setSubmitting(true);
    try {
      await onConfirm({
        newName: action === "rename" ? newName.trim() : undefined,
        column: action === "auto_increment" ? selectedColumn.trim() || undefined : undefined,
        nextValue:
          action === "auto_increment" ? Number.parseInt(nextValue, 10) : undefined,
      });
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Table action failed.");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div
        className={[
          "w-full max-w-md rounded-xl border bg-slate-950 shadow-2xl",
          isDestructive ? "border-rose-500/40" : "border-slate-800",
        ].join(" ")}
      >
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            {isDestructive ? (
              <AlertTriangle className="h-5 w-5 text-rose-400" />
            ) : action === "rename" ? (
              <Pencil className="h-4 w-4 text-indigo-400" />
            ) : (
              <Hash className="h-4 w-4 text-indigo-400" />
            )}
            <div>
              <h3 className="text-sm font-semibold text-white">{title}</h3>
              <p className="font-mono text-[11px] text-slate-400">
                {schemaName}.{table.name} ({engine})
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
            aria-label="Close modal"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-4 p-5 text-xs">
          {action === "truncate" && (
            <p className="text-slate-300">
              Deletes all rows in <span className="font-mono text-white">{table.name}</span>{" "}
              while keeping its columns and indexes.
            </p>
          )}

          {action === "drop" && (
            <p className="text-slate-300">
              Permanently deletes <span className="font-mono text-white">{table.name}</span>{" "}
              and all of its rows. This cannot be undone.
            </p>
          )}

          {action === "rename" && (
            <div>
              <label
                htmlFor="rename-table-input"
                className="mb-1.5 block font-medium text-slate-300"
              >
                New Table Name
              </label>
              <input
                id="rename-table-input"
                type="text"
                autoFocus
                maxLength={64}
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                className="w-full rounded-md border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
              />
            </div>
          )}

          {action === "auto_increment" && (
            <div className="space-y-3">
              {engine === "postgres" && (
                <div>
                  <label
                    htmlFor="autoinc-column-input"
                    className="mb-1.5 block font-medium text-slate-300"
                  >
                    Serial / Identity Column
                  </label>
                  {autoIncColumns.length > 0 ? (
                    <select
                      id="autoinc-column-input"
                      value={selectedColumn}
                      onChange={(e) => setSelectedColumn(e.target.value)}
                      className="w-full rounded-md border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                    >
                      {autoIncColumns.map((col) => (
                        <option key={col.name} value={col.name}>
                          {col.name} ({col.native_type})
                        </option>
                      ))}
                    </select>
                  ) : (
                    <input
                      id="autoinc-column-input"
                      type="text"
                      value={selectedColumn}
                      onChange={(e) => setSelectedColumn(e.target.value)}
                      placeholder="e.g. id"
                      className="w-full rounded-md border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                    />
                  )}
                </div>
              )}

              <div>
                <label
                  htmlFor="autoinc-value-input"
                  className="mb-1.5 flex items-center justify-between font-medium text-slate-300"
                >
                  <span>Next Auto-Increment Value</span>
                  {table.auto_increment_value !== null &&
                    table.auto_increment_value !== undefined && (
                      <span className="rounded bg-indigo-500/15 px-2 py-0.5 font-mono text-[10px] text-indigo-300">
                        Current: {table.auto_increment_value}
                      </span>
                    )}
                </label>
                <input
                  id="autoinc-value-input"
                  type="number"
                  min={1}
                  autoFocus
                  value={nextValue}
                  onChange={(e) => setNextValue(e.target.value)}
                  className="w-full rounded-md border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                />
                <p className="mt-1 text-[11px] text-slate-500">
                  Sets the next generated ID to this value (must be &ge; 1).
                </p>
              </div>
            </div>
          )}

          <div>
            <div className="mb-1 text-[10px] font-medium uppercase tracking-wider text-slate-500">
              SQL Preview
            </div>
            <pre className="overflow-x-auto rounded-lg border border-slate-800 bg-slate-900 p-2.5 font-mono text-[11px] text-slate-300">
              {sqlPreview}
            </pre>
          </div>

          {error && (
            <div className="rounded-md border border-rose-500/40 bg-rose-950/40 px-3 py-2 text-xs text-rose-200">
              {error}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={onClose}
              disabled={submitting}
              className="rounded-lg border border-slate-700 px-3.5 py-1.5 text-xs font-medium text-slate-300 hover:bg-slate-800"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={submitting}
              className={[
                "rounded-lg px-4 py-1.5 text-xs font-semibold text-white disabled:opacity-50",
                action === "drop"
                  ? "bg-rose-600 hover:bg-rose-500"
                  : action === "truncate"
                    ? "bg-amber-600 hover:bg-amber-500"
                    : "bg-indigo-600 hover:bg-indigo-500",
              ].join(" ")}
            >
              {submitting ? "Executing..." : title}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
