import { useEffect, useMemo, useRef, useState } from "react";
import {
  flexRender,
  getCoreRowModel,
  getFilteredRowModel,
  getSortedRowModel,
  useReactTable,
  type ColumnDef,
  type SortingState,
} from "@tanstack/react-table";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDownUp,
  Code2,
  Download,
  LayoutGrid,
  Pencil,
  Plus,
  Search,
  Table2,
  Trash2,
} from "lucide-react";
import type { DmlOperation, QueryExecuteResponse } from "../../types/api";
import { formatDuration } from "../../lib/formatDuration";
import { formatNumber } from "../../lib/formatNumber";

export interface EditableTableContext {
  schema: string | null;
  table: string;
  primaryKeyColumns: string[];
}

interface DataGridPanelProps {
  result: QueryExecuteResponse | null;
  isReadOnly: boolean;
  editableTable: EditableTableContext | null;
  onExport: (format: "csv" | "json") => void;
  onPreviewDml: (ops: DmlOperation[]) => void;
  isExporting: boolean;
  allowInsert?: boolean;
  executedSql?: string;
}

function isRowReturningSql(sql?: string): boolean {
  if (!sql) return false;
  const cleaned = sql
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .replace(/--[^\r\n]*/g, " ")
    .trimStart()
    .toUpperCase();
  return (
    cleaned.startsWith("SELECT") ||
    cleaned.startsWith("WITH") ||
    cleaned.startsWith("SHOW") ||
    cleaned.startsWith("PRAGMA") ||
    cleaned.startsWith("EXPLAIN") ||
    cleaned.startsWith("VALUES")
  );
}

interface GridRowRecord {
  __rowIndex: number;
  [key: string]: unknown;
}

function formatCellValue(val: unknown): string {
  if (val === null || val === undefined) return "NULL";
  if (typeof val === "object") return JSON.stringify(val);
  return String(val);
}

type TemporalInputKind = "date" | "time" | "datetime-local" | "text";

function getTemporalInputKind(typeName: string): TemporalInputKind {
  const t = typeName.trim().toUpperCase();
  if (t === "DATE") return "date";
  if (t === "TIME" || t === "TIMETZ" || t.startsWith("TIME(")) return "time";
  if (
    t.includes("TIMESTAMP") ||
    t.includes("DATETIME")
  ) {
    return "datetime-local";
  }
  return "text";
}

function toPickerDraft(val: unknown, kind: TemporalInputKind): string {
  if (val === null || val === undefined) return "";
  const raw = formatCellValue(val);
  if (kind === "date") {
    const match = raw.match(/^\d{4}-\d{2}-\d{2}/);
    return match ? match[0] : "";
  }
  if (kind === "time") {
    const match = raw.match(/(\d{2}:\d{2}(?::\d{2})?)/);
    return match ? match[1]! : "";
  }
  if (kind === "datetime-local") {
    const normalized = raw.trim().replace(" ", "T");
    const match = normalized.match(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2})?/);
    return match ? match[0] : "";
  }
  return raw;
}

function fromPickerInput(raw: string, kind: TemporalInputKind): unknown {
  if (kind === "text") return parseEditedInput(raw);
  const trimmed = raw.trim();
  if (trimmed === "") return null;
  if (kind === "datetime-local") {
    return trimmed.replace("T", " ");
  }
  return trimmed;
}

function parseEditedInput(raw: string): unknown {
  const trimmed = raw.trim();
  if (trimmed === "" || trimmed.toUpperCase() === "NULL") return null;
  if (trimmed === "true") return true;
  if (trimmed === "false") return false;
  if (/^-?\d+$/.test(trimmed)) {
    const num = Number(trimmed);
    if (Number.isSafeInteger(num)) return num;
  }
  if (/^-?\d+\.\d+$/.test(trimmed)) {
    const num = Number(trimmed);
    if (Number.isFinite(num)) return num;
  }
  return raw;
}

function escapeCsvField(value: string): string {
  if (/[",\r\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

function downloadBlob(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

function useIsSmallScreen(): boolean {
  const [isSmall, setIsSmall] = useState<boolean>(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return false;
    }
    return window.matchMedia("(max-width: 767px)").matches;
  });

  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return;
    }
    const mql = window.matchMedia("(max-width: 767px)");
    const onChange = (e: MediaQueryListEvent) => setIsSmall(e.matches);
    setIsSmall(mql.matches);
    mql.addEventListener("change", onChange);
    return () => mql.removeEventListener("change", onChange);
  }, []);

  return isSmall;
}

export function DataGridPanel({
  result,
  isReadOnly,
  editableTable,
  onExport,
  onPreviewDml,
  isExporting,
  allowInsert = true,
  executedSql,
}: DataGridPanelProps) {
  const isSmallScreen = useIsSmallScreen();
  const [viewMode, setViewMode] = useState<"card" | "table">(() =>
    isSmallScreen ? "card" : "table"
  );
  useEffect(() => {
    setViewMode(isSmallScreen ? "card" : "table");
  }, [isSmallScreen]);
  const [sorting, setSorting] = useState<SortingState>([]);
  const [globalFilter, setGlobalFilter] = useState("");
  const [editingCell, setEditingCell] = useState<{
    rowIdx: number;
    colName: string;
    draft: string;
  } | null>(null);

  // Staged changes keyed by original rowIdx -> colName -> new value
  const [stagedUpdates, setStagedUpdates] = useState<
    Record<number, Record<string, unknown>>
  >({});
  const [stagedDeletes, setStagedDeletes] = useState<Record<number, boolean>>(
    {}
  );
  const [stagedInserts, setStagedInserts] = useState<
    Record<string, unknown>[]
  >([]);
  const [selectedRows, setSelectedRows] = useState<Record<number, boolean>>({});

  useEffect(() => {
    setSelectedRows({});
    setStagedUpdates({});
    setStagedDeletes({});
    setStagedInserts([]);
    setEditingCell(null);
  }, [result]);

  const selectedIndices = useMemo(
    () =>
      Object.entries(selectedRows)
        .filter(([, checked]) => checked)
        .map(([idx]) => Number(idx)),
    [selectedRows]
  );

  const canEdit =
    !isReadOnly &&
    editableTable !== null &&
    editableTable.primaryKeyColumns.length > 0 &&
    result !== null &&
    result.columns.length > 0;

  const stagedCount =
    Object.keys(stagedUpdates).length +
    Object.values(stagedDeletes).filter(Boolean).length +
    stagedInserts.length;

  const data = useMemo<GridRowRecord[]>(() => {
    if (!result) return [];
    return result.rows.map((rowArr, rowIdx) => {
      const rec: GridRowRecord = { __rowIndex: rowIdx };
      result.columns.forEach((_col, colIdx) => {
        rec[`col_${colIdx}`] = rowArr[colIdx] ?? null;
      });
      return rec;
    });
  }, [result]);

  const columns = useMemo<ColumnDef<GridRowRecord>[]>(() => {
    if (!result) return [];
    const baseCols: ColumnDef<GridRowRecord>[] = result.columns.map(
      (col, colIdx) => {
        const colKey = `col_${colIdx}`;
        return {
          id: colKey,
          accessorFn: (row) => row[colKey],
          header: () => (
            <div className="flex items-center gap-1.5">
              <span className="truncate font-semibold text-slate-200">
                {col.name}
              </span>
              <span className="text-[10px] font-normal text-slate-500">
                {col.type_name}
              </span>
            </div>
          ),
          cell: ({ row }) => {
            const rowIdx = row.original.__rowIndex;
            const stagedRow = stagedUpdates[rowIdx];
            const hasStaged = stagedRow && col.name in stagedRow;
            const val = hasStaged
              ? stagedRow[col.name]
              : row.original[colKey];

        const inputKind = getTemporalInputKind(col.type_name);
        if (
          editingCell &&
          editingCell.rowIdx === rowIdx &&
          editingCell.colName === col.name
        ) {
          return (
            <input
              autoFocus
              type={inputKind}
              step={inputKind === "time" || inputKind === "datetime-local" ? 1 : undefined}
              value={editingCell.draft}
              onChange={(e) =>
                setEditingCell({ ...editingCell, draft: e.target.value })
              }
              onBlur={() => {
                const parsed = fromPickerInput(editingCell.draft, inputKind);
                setStagedUpdates((prev) => ({
                  ...prev,
                  [rowIdx]: {
                    ...(prev[rowIdx] ?? {}),
                    [col.name]: parsed,
                  },
                }));
                setEditingCell(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  (e.target as HTMLInputElement).blur();
                } else if (e.key === "Escape") {
                  setEditingCell(null);
                }
              }}
              className="w-full rounded border border-indigo-500 bg-slate-900 px-1.5 py-0.5 font-mono text-xs text-white outline-none [color-scheme:dark]"
            />
          );
        }

        const isNull = val === null || val === undefined;
        return (
          <div
            onDoubleClick={() => {
              if (!canEdit || stagedDeletes[rowIdx]) return;
              setEditingCell({
                rowIdx,
                colName: col.name,
                draft: toPickerDraft(val, inputKind),
              });
            }}
            title={canEdit ? "Double-click to edit cell" : formatCellValue(val)}
            className={`truncate font-mono text-xs ${
              hasStaged
                ? "text-amber-300 underline decoration-amber-500/60"
                : isNull
                  ? "italic text-slate-500"
                  : "text-slate-200"
            }`}
          >
            {formatCellValue(val)}
          </div>
            );
          },
        };
      }
    );

    if (result.columns.length > 0) {
      baseCols.unshift({
        id: "__select",
        header: ({ table: tbl }) => {
          const visibleRows = tbl.getRowModel().rows;
          const allSelected =
            visibleRows.length > 0 &&
            visibleRows.every((r) => !!selectedRows[r.original.__rowIndex]);
          const someSelected =
            visibleRows.some((r) => !!selectedRows[r.original.__rowIndex]) &&
            !allSelected;
          return (
            <input
              type="checkbox"
              aria-label="Select all visible rows"
              checked={allSelected}
              ref={(el) => {
                if (el) el.indeterminate = someSelected;
              }}
              onClick={(e) => e.stopPropagation()}
              onChange={(e) => {
                const checked = e.target.checked;
                setSelectedRows((prev) => {
                  const next = { ...prev };
                  for (const r of visibleRows) {
                    if (checked) {
                      next[r.original.__rowIndex] = true;
                    } else {
                      delete next[r.original.__rowIndex];
                    }
                  }
                  return next;
                });
              }}
              className="h-3.5 w-3.5 cursor-pointer rounded border-slate-600 bg-slate-900 accent-indigo-500"
            />
          );
        },
        size: 38,
        enableSorting: false,
        cell: ({ row }) => {
          const rowIdx = row.original.__rowIndex;
          const isChecked = !!selectedRows[rowIdx];
          return (
            <input
              type="checkbox"
              aria-label={`Select row ${rowIdx + 1}`}
              checked={isChecked}
              onChange={(e) => {
                const checked = e.target.checked;
                setSelectedRows((prev) => {
                  const next = { ...prev };
                  if (checked) {
                    next[rowIdx] = true;
                  } else {
                    delete next[rowIdx];
                  }
                  return next;
                });
              }}
              className="h-3.5 w-3.5 cursor-pointer rounded border-slate-600 bg-slate-900 accent-indigo-500"
            />
          );
        },
      });
    }

    return baseCols;
  }, [result, canEdit, stagedUpdates, stagedDeletes, editingCell, selectedRows]);

  const table = useReactTable({
    data,
    columns,
    state: { sorting, globalFilter },
    onSortingChange: setSorting,
    onGlobalFilterChange: setGlobalFilter,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
    getFilteredRowModel: getFilteredRowModel(),
  });

  const parentRef = useRef<HTMLDivElement>(null);
  const { rows } = table.getRowModel();
  const rowVirtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => (viewMode === "card" ? 180 : 32),
    overscan: 12,
  });

  const handleStageInsert = () => {
    if (!result) return;
    const emptyRow: Record<string, unknown> = {};
    for (const col of result.columns) {
      emptyRow[col.name] = null;
    }
    setStagedInserts((prev) => [...prev, emptyRow]);
  };

  const handleDiscard = () => {
    setStagedUpdates({});
    setStagedDeletes({});
    setStagedInserts([]);
    setEditingCell(null);
  };

  const handleBulkDeleteSelected = () => {
    if (!canEdit || selectedIndices.length === 0) return;
    setStagedDeletes((prev) => {
      const next = { ...prev };
      const allAlreadyMarked = selectedIndices.every((idx) => !!next[idx]);
      for (const idx of selectedIndices) {
        if (allAlreadyMarked) {
          delete next[idx];
        } else {
          next[idx] = true;
        }
      }
      return next;
    });
  };

  const handleExportClick = (format: "csv" | "json") => {
    if (selectedIndices.length === 0 || !result) {
      onExport(format);
      return;
    }

    const selectedSet = new Set(selectedIndices);
    const selectedData = data.filter((r) => selectedSet.has(r.__rowIndex));

    if (format === "csv") {
      const header = result.columns
        .map((c) => escapeCsvField(c.name))
        .join(",");
      const bodyLines = selectedData.map((rec) =>
        result.columns
          .map((c) => {
            const v = rec[c.name];
            if (v === null || v === undefined) return "";
            if (typeof v === "object") return escapeCsvField(JSON.stringify(v));
            return escapeCsvField(String(v));
          })
          .join(",")
      );
      const csvContent = [header, ...bodyLines].join("\r\n");
      downloadBlob(
        new Blob([csvContent], { type: "text/csv;charset=utf-8" }),
        "otdb_export_selected.csv"
      );
    } else {
      const jsonRows = selectedData.map((rec) => {
        const obj: Record<string, unknown> = {};
        for (const c of result.columns) {
          obj[c.name] = rec[c.name] ?? null;
        }
        return obj;
      });
      downloadBlob(
        new Blob([JSON.stringify(jsonRows, null, 2)], {
          type: "application/json;charset=utf-8",
        }),
        "otdb_export_selected.json"
      );
    }
  };

  const handlePreviewClick = () => {
    if (!editableTable || !result) return;
    const ops: DmlOperation[] = [];

    for (const [rowIdxStr, updates] of Object.entries(stagedUpdates)) {
      const rowIdx = Number(rowIdxStr);
      if (stagedDeletes[rowIdx]) continue;
      const orig = data[rowIdx];
      if (!orig) continue;
      const pk: Record<string, unknown> = {};
      for (const pkCol of editableTable.primaryKeyColumns) {
        pk[pkCol] = orig[pkCol] ?? null;
      }
      ops.push({ op: "update", primary_key: pk, updates });
    }

    for (const [rowIdxStr, isDel] of Object.entries(stagedDeletes)) {
      if (!isDel) continue;
      const rowIdx = Number(rowIdxStr);
      const orig = data[rowIdx];
      if (!orig) continue;
      const pk: Record<string, unknown> = {};
      for (const pkCol of editableTable.primaryKeyColumns) {
        pk[pkCol] = orig[pkCol] ?? null;
      }
      ops.push({ op: "delete", primary_key: pk });
    }

    for (const ins of stagedInserts) {
      const nonNullValues: Record<string, unknown> = {};
      for (const [k, v] of Object.entries(ins)) {
        if (v !== null) nonNullValues[k] = v;
      }
      if (Object.keys(nonNullValues).length > 0) {
        ops.push({ op: "insert", values: nonNullValues });
      }
    }

    if (ops.length > 0) {
      onPreviewDml(ops);
    }
  };

  if (!result) {
    return (
      <div className="flex h-full items-center justify-center rounded-lg border border-dashed border-slate-800 bg-slate-950/50 text-xs text-slate-500">
        Run a SQL query (Ctrl/Cmd + Enter) to inspect results in the grid.
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col overflow-hidden rounded-lg border border-slate-800 bg-slate-950">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 bg-slate-900/60 px-3 py-2 text-xs">
        <div className="flex flex-wrap items-center gap-2 sm:gap-3">
          <span className="font-medium text-slate-300">
            {result.columns.length > 0
              ? `${formatNumber(rows.length)} row${rows.length === 1 ? "" : "s"}${
                  result.truncated ? " (limit reached)" : ""
                }`
              : isRowReturningSql(executedSql)
                ? "0 rows returned"
                : `${formatNumber(result.rows_affected)} row${
                    result.rows_affected === 1 ? "" : "s"
                  } affected`}
          </span>
          <span className="text-slate-500">{formatDuration(result.duration_ms)}</span>
          {canEdit && (
            <span className="rounded bg-indigo-500/15 px-2 py-0.5 text-[11px] text-indigo-300">
              {viewMode === "card" ? "Tap a field to edit" : "Double-click a cell to edit"}
            </span>
          )}
        </div>

        <div className="flex w-full flex-wrap items-center gap-2 sm:w-auto">
          {result.columns.length > 0 && (
            <div
              role="group"
              aria-label="Data view mode"
              className="inline-flex h-7 items-center rounded border border-slate-700 bg-slate-900 p-0.5"
            >
              <button
                type="button"
                onClick={() => setViewMode("card")}
                title="Card view"
                aria-pressed={viewMode === "card"}
                className={`flex h-6 items-center gap-1 rounded px-2 text-[11px] font-medium transition-colors ${
                  viewMode === "card"
                    ? "bg-indigo-600 text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <LayoutGrid className="h-3 w-3" />
                <span>Card</span>
              </button>
              <button
                type="button"
                onClick={() => setViewMode("table")}
                title="Table view"
                aria-pressed={viewMode === "table"}
                className={`flex h-6 items-center gap-1 rounded px-2 text-[11px] font-medium transition-colors ${
                  viewMode === "table"
                    ? "bg-indigo-600 text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <Table2 className="h-3 w-3" />
                <span>Table</span>
              </button>
            </div>
          )}

          {result.columns.length > 0 && (
            <div className="relative min-w-[140px] flex-1 sm:flex-initial">
              <Search className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
              <input
                value={globalFilter}
                onChange={(e) => setGlobalFilter(e.target.value)}
                placeholder="Filter rows..."
                className="h-7 w-full rounded border border-slate-700 bg-slate-900 pl-7 pr-2 text-xs text-slate-200 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none sm:w-44"
              />
            </div>
          )}

          {canEdit && (
            <>
              {allowInsert && selectedIndices.length === 0 && (
                <button
                  type="button"
                  onClick={handleStageInsert}
                  className="flex h-7 items-center gap-1 rounded border border-slate-700 bg-slate-900 px-2 text-slate-200 hover:bg-slate-800"
                >
                  <Plus className="h-3.5 w-3.5" />
                  Insert Row
                </button>
              )}
              {selectedIndices.length > 0 && (
                <button
                  type="button"
                  onClick={handleBulkDeleteSelected}
                  className="flex h-7 items-center gap-1 rounded border border-rose-500/40 bg-rose-500/10 px-2.5 font-medium text-rose-300 hover:bg-rose-500/20"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  Delete Selected ({formatNumber(selectedIndices.length)})
                </button>
              )}
              {stagedCount > 0 && (
                <>
                  <button
                    type="button"
                    onClick={handleDiscard}
                    className="h-7 rounded border border-slate-700 px-2 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
                  >
                    Discard
                  </button>
                  <button
                    type="button"
                    onClick={handlePreviewClick}
                    className="flex h-7 items-center gap-1 rounded bg-indigo-600 px-2.5 font-medium text-white hover:bg-indigo-500"
                  >
                    <Code2 className="h-3.5 w-3.5" />
                    Preview SQL ({formatNumber(stagedCount)})
                  </button>
                </>
              )}
            </>
          )}

          {selectedIndices.length > 0 && (
            <button
              type="button"
              onClick={() => setSelectedRows({})}
              className="h-7 rounded px-2 text-[11px] text-slate-400 hover:bg-slate-800 hover:text-slate-200"
            >
              Clear ({formatNumber(selectedIndices.length)})
            </button>
          )}

          <button
            type="button"
            disabled={isExporting}
            onClick={() => handleExportClick("csv")}
            title={
              selectedIndices.length > 0
                ? `Export ${formatNumber(selectedIndices.length)} selected row(s) to CSV`
                : "Export all rows to CSV"
            }
            className="flex h-7 items-center gap-1 rounded border border-slate-700 bg-slate-900 px-2.5 text-slate-200 hover:bg-slate-800 disabled:opacity-50"
          >
            <Download className="h-3.5 w-3.5" />
            {selectedIndices.length > 0
              ? `CSV (${formatNumber(selectedIndices.length)})`
              : "CSV"}
          </button>
          <button
            type="button"
            disabled={isExporting}
            onClick={() => handleExportClick("json")}
            title={
              selectedIndices.length > 0
                ? `Export ${formatNumber(selectedIndices.length)} selected row(s) to JSON`
                : "Export all rows to JSON"
            }
            className="flex h-7 items-center gap-1 rounded border border-slate-700 bg-slate-900 px-2.5 text-slate-200 hover:bg-slate-800 disabled:opacity-50"
          >
            <Download className="h-3.5 w-3.5" />
            {selectedIndices.length > 0
              ? `JSON (${formatNumber(selectedIndices.length)})`
              : "JSON"}
          </button>
        </div>
      </div>

      {/* Staged Inserts Editor */}
      {stagedInserts.length > 0 && result.columns.length > 0 && (
        <div className="border-b border-emerald-500/30 bg-emerald-500/5 p-2.5">
          <div className="mb-1.5 text-[11px] font-semibold text-emerald-300">
            Staged New Rows ({formatNumber(stagedInserts.length)})
          </div>
          <div className="space-y-1.5">
            {stagedInserts.map((ins, idx) => (
              <div
                key={idx}
                className="flex flex-wrap items-center gap-1.5 text-xs"
              >
                {result.columns.map((col) => {
                  const inputKind = getTemporalInputKind(col.type_name);
                  return (
                    <input
                      key={col.name}
                      type={inputKind}
                      step={
                        inputKind === "time" || inputKind === "datetime-local"
                          ? 1
                          : undefined
                      }
                      title={`${col.name} (${col.type_name})`}
                      placeholder={col.name}
                      value={toPickerDraft(ins[col.name], inputKind)}
                      onChange={(e) => {
                        const val = fromPickerInput(e.target.value, inputKind);
                        setStagedInserts((prev) =>
                          prev.map((r, i) =>
                            i === idx ? { ...r, [col.name]: val } : r
                          )
                        );
                      }}
                      className="h-7 w-full rounded border border-slate-700 bg-slate-900 px-2 font-mono text-[11px] text-slate-200 placeholder:text-slate-500 [color-scheme:dark] sm:w-auto sm:min-w-32"
                    />
                  );
                })}
                <button
                  type="button"
                  onClick={() =>
                    setStagedInserts((prev) => prev.filter((_, i) => i !== idx))
                  }
                  className="rounded p-1 text-slate-400 hover:text-rose-400"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Virtualized Table (Desktop) / Card List (Small Screens) */}
      {result.columns.length === 0 ? (
        <div className="flex flex-1 items-center justify-center p-4 text-center text-xs text-emerald-400">
          {isRowReturningSql(executedSql)
            ? `Query returned 0 rows in ${formatDuration(result.duration_ms)}.`
            : `Statement executed successfully (${formatNumber(result.rows_affected)} row${
                result.rows_affected === 1 ? "" : "s"
              } affected in ${formatDuration(result.duration_ms)}).`}
        </div>
      ) : viewMode === "card" ? (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          {/* Mobile Select-All & Sort Bar */}
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 bg-slate-900/40 px-3 py-1.5 text-[11px] text-slate-300">
            <label className="flex cursor-pointer items-center gap-2">
              <input
                type="checkbox"
                aria-label="Select all visible rows"
                checked={
                  rows.length > 0 &&
                  rows.every((r) => !!selectedRows[r.original.__rowIndex])
                }
                ref={(el) => {
                  if (!el) return;
                  const some = rows.some(
                    (r) => !!selectedRows[r.original.__rowIndex]
                  );
                  const all =
                    rows.length > 0 &&
                    rows.every((r) => !!selectedRows[r.original.__rowIndex]);
                  el.indeterminate = some && !all;
                }}
                onChange={(e) => {
                  const checked = e.target.checked;
                  setSelectedRows((prev) => {
                    const next = { ...prev };
                    for (const r of rows) {
                      if (checked) {
                        next[r.original.__rowIndex] = true;
                      } else {
                        delete next[r.original.__rowIndex];
                      }
                    }
                    return next;
                  });
                }}
                className="h-3.5 w-3.5 cursor-pointer rounded border-slate-600 bg-slate-900 accent-indigo-500"
              />
              <span>Select all ({formatNumber(rows.length)})</span>
            </label>

            <div className="flex items-center gap-1.5">
              <ArrowDownUp className="h-3 w-3 text-slate-500" />
              <select
                aria-label="Sort by column"
                value={sorting[0] ? `${sorting[0].id}:${sorting[0].desc ? "desc" : "asc"}` : ""}
                onChange={(e) => {
                  const val = e.target.value;
                  if (!val) {
                    setSorting([]);
                  } else {
                    const sepIdx = val.lastIndexOf(":");
                    const id = val.slice(0, sepIdx);
                    const desc = val.slice(sepIdx + 1) === "desc";
                    setSorting([{ id, desc }]);
                  }
                }}
                className="h-6 max-w-[160px] rounded border border-slate-700 bg-slate-900 px-1.5 text-[11px] text-slate-200 focus:border-indigo-500 focus:outline-none"
              >
                <option value="">Default order</option>
                {result.columns.map((col, colIdx) => {
                  const colKey = `col_${colIdx}`;
                  return (
                    <optgroup key={colKey} label={col.name}>
                      <option value={`${colKey}:asc`}>{col.name} (A-Z)</option>
                      <option value={`${colKey}:desc`}>{col.name} (Z-A)</option>
                    </optgroup>
                  );
                })}
              </select>
            </div>
          </div>

          <div ref={parentRef} className="flex-1 overflow-y-auto p-2.5">
            {rows.length === 0 ? (
              <div className="py-8 text-center text-xs text-slate-500">
                No matching rows.
              </div>
            ) : (
              <div
                style={{
                  height: `${rowVirtualizer.getTotalSize()}px`,
                  position: "relative",
                  width: "100%",
                }}
              >
                {rowVirtualizer.getVirtualItems().map((virtualRow) => {
                  const row = rows[virtualRow.index];
                  if (!row) return null;
                  const rowIdx = row.original.__rowIndex;
                  const isDeleted = !!stagedDeletes[rowIdx];
                  const isChecked = !!selectedRows[rowIdx];
                  const stagedRow = stagedUpdates[rowIdx];
                  const hasRowEdits =
                    stagedRow !== undefined && Object.keys(stagedRow).length > 0;

                  return (
                    <div
                      key={row.id}
                      data-index={virtualRow.index}
                      ref={rowVirtualizer.measureElement}
                      style={{
                        position: "absolute",
                        top: 0,
                        left: 0,
                        width: "100%",
                        transform: `translateY(${virtualRow.start}px)`,
                      }}
                      className="pb-2.5"
                    >
                      <div
                        className={`rounded-lg border p-3 text-xs transition-colors ${
                          isDeleted
                            ? "border-rose-500/40 bg-rose-500/10 opacity-75"
                            : isChecked
                              ? "border-indigo-500/50 bg-slate-900/90"
                              : "border-slate-800 bg-slate-900/50"
                        }`}
                      >
                        {/* Card Header */}
                        <div className="mb-2 flex items-center justify-between gap-2 border-b border-slate-800/80 pb-2">
                          <label className="flex cursor-pointer items-center gap-2">
                            <input
                              type="checkbox"
                              aria-label={`Select row ${rowIdx + 1}`}
                              checked={isChecked}
                              onChange={(e) => {
                                const checked = e.target.checked;
                                setSelectedRows((prev) => {
                                  const next = { ...prev };
                                  if (checked) {
                                    next[rowIdx] = true;
                                  } else {
                                    delete next[rowIdx];
                                  }
                                  return next;
                                });
                              }}
                              className="h-3.5 w-3.5 cursor-pointer rounded border-slate-600 bg-slate-900 accent-indigo-500"
                            />
                            <span className="font-mono text-[11px] font-semibold text-slate-300">
                              Row #{rowIdx + 1}
                            </span>
                            {isDeleted && (
                              <span className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] font-medium text-rose-300">
                                Staged Delete
                              </span>
                            )}
                            {!isDeleted && hasRowEdits && (
                              <span className="rounded bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-medium text-amber-300">
                                Edited
                              </span>
                            )}
                          </label>

                          {canEdit && (
                            <button
                              type="button"
                              onClick={() => {
                                setStagedDeletes((prev) => {
                                  const next = { ...prev };
                                  if (next[rowIdx]) {
                                    delete next[rowIdx];
                                  } else {
                                    next[rowIdx] = true;
                                  }
                                  return next;
                                });
                              }}
                              title={isDeleted ? "Undo delete" : "Mark row for deletion"}
                              className={`inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] ${
                                isDeleted
                                  ? "bg-slate-800 text-slate-200 hover:bg-slate-700"
                                  : "text-slate-400 hover:bg-rose-950/60 hover:text-rose-300"
                              }`}
                            >
                              <Trash2 className="h-3 w-3" />
                              {isDeleted ? "Undo" : "Delete"}
                            </button>
                          )}
                        </div>

                        {/* Card Fields */}
                        <div className="space-y-2">
                          {result.columns.map((col, colIdx) => {
                            const colKey = `col_${colIdx}`;
                            const hasStaged = stagedRow && col.name in stagedRow;
                            const val = hasStaged
                              ? stagedRow[col.name]
                              : row.original[colKey];
                            const inputKind = getTemporalInputKind(col.type_name);
                            const isEditing =
                              editingCell !== null &&
                              editingCell.rowIdx === rowIdx &&
                              editingCell.colName === col.name;
                            const isNull = val === null || val === undefined;

                            return (
                              <div
                                key={colKey}
                                className="flex flex-col gap-0.5 rounded bg-slate-950/50 px-2.5 py-1.5"
                              >
                                <div className="flex items-center justify-between gap-2">
                                  <span className="truncate font-semibold text-slate-300">
                                    {col.name}
                                  </span>
                                  <span className="shrink-0 font-mono text-[10px] text-slate-500">
                                    {col.type_name}
                                  </span>
                                </div>
                                {isEditing ? (
                                  <input
                                    autoFocus
                                    type={inputKind}
                                    step={
                                      inputKind === "time" ||
                                      inputKind === "datetime-local"
                                        ? 1
                                        : undefined
                                    }
                                    value={editingCell.draft}
                                    onChange={(e) =>
                                      setEditingCell({
                                        ...editingCell,
                                        draft: e.target.value,
                                      })
                                    }
                                    onBlur={() => {
                                      const parsed = fromPickerInput(
                                        editingCell.draft,
                                        inputKind
                                      );
                                      setStagedUpdates((prev) => ({
                                        ...prev,
                                        [rowIdx]: {
                                          ...(prev[rowIdx] ?? {}),
                                          [col.name]: parsed,
                                        },
                                      }));
                                      setEditingCell(null);
                                    }}
                                    onKeyDown={(e) => {
                                      if (e.key === "Enter") {
                                        (e.target as HTMLInputElement).blur();
                                      } else if (e.key === "Escape") {
                                        setEditingCell(null);
                                      }
                                    }}
                                    className="mt-0.5 w-full rounded border border-indigo-500 bg-slate-900 px-2 py-1 font-mono text-xs text-white outline-none [color-scheme:dark]"
                                  />
                                ) : (
                                  <div
                                    onClick={() => {
                                      if (!canEdit || isDeleted) return;
                                      setEditingCell({
                                        rowIdx,
                                        colName: col.name,
                                        draft: toPickerDraft(val, inputKind),
                                      });
                                    }}
                                    className={`flex items-start justify-between gap-2 break-all font-mono text-xs ${
                                      canEdit && !isDeleted ? "cursor-pointer" : ""
                                    } ${
                                      isDeleted
                                        ? "line-through text-slate-400"
                                        : hasStaged
                                          ? "text-amber-300 underline decoration-amber-500/60"
                                          : isNull
                                            ? "italic text-slate-500"
                                            : "text-slate-200"
                                    }`}
                                  >
                                    <span>{formatCellValue(val)}</span>
                                    {canEdit && !isDeleted && (
                                      <Pencil className="mt-0.5 h-3 w-3 shrink-0 text-slate-600" />
                                    )}
                                  </div>
                                )}
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      ) : (
        <div ref={parentRef} className="flex-1 overflow-auto">
          <table className="w-full border-collapse text-left text-xs">
            <thead className="sticky top-0 z-10 bg-slate-900">
              {table.getHeaderGroups().map((headerGroup) => (
                <tr key={headerGroup.id} className="border-b border-slate-800">
                  {headerGroup.headers.map((header) => (
                    <th
                      key={header.id}
                      onClick={header.column.getToggleSortingHandler()}
                      className="cursor-pointer select-none whitespace-nowrap border-r border-slate-800/70 px-3 py-2 hover:bg-slate-800/60"
                    >
                      <div className="flex items-center justify-between gap-1">
                        {flexRender(
                          header.column.columnDef.header,
                          header.getContext()
                        )}
                        {header.column.getCanSort() && (
                          <ArrowDownUp className="h-3 w-3 shrink-0 text-slate-600" />
                        )}
                      </div>
                    </th>
                  ))}
                </tr>
              ))}
            </thead>
            <tbody>
              {rowVirtualizer.getVirtualItems().length > 0 && (
                <tr
                  style={{
                    height: `${rowVirtualizer.getVirtualItems()[0]?.start ?? 0}px`,
                  }}
                />
              )}
              {rowVirtualizer.getVirtualItems().map((virtualRow) => {
                const row = rows[virtualRow.index];
                if (!row) return null;
                const isDeleted = !!stagedDeletes[row.original.__rowIndex];
                return (
                  <tr
                    key={row.id}
                    className={`border-b border-slate-800/60 ${
                      isDeleted
                        ? "bg-rose-500/15 line-through opacity-70"
                        : "hover:bg-slate-900/70"
                    }`}
                  >
                    {row.getVisibleCells().map((cell) => (
                      <td
                        key={cell.id}
                        className="max-w-[280px] border-r border-slate-800/40 px-3 py-1.5"
                      >
                        {flexRender(
                          cell.column.columnDef.cell,
                          cell.getContext()
                        )}
                      </td>
                    ))}
                  </tr>
                );
              })}
              {rowVirtualizer.getVirtualItems().length > 0 && (
                <tr
                  style={{
                    height: `${
                      rowVirtualizer.getTotalSize() -
                      (rowVirtualizer.getVirtualItems().at(-1)?.end ?? 0)
                    }px`,
                  }}
                />
              )}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
