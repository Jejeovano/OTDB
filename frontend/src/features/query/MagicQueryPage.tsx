import { useCallback, useEffect, useMemo, useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  AlertCircle,
  CheckSquare,
  Database,
  ExternalLink,
  Loader2,
  Lock,
  Search,
  Sparkles,
  Square,
  Table2,
} from "lucide-react";
import { api, ApiError } from "../../lib/apiClient";
import { formatDuration } from "../../lib/formatDuration";
import { formatNumber } from "../../lib/formatNumber";
import type {
  DmlOperation,
  MagicSearchMode,
  MagicSearchResponse,
  MagicSearchTableResult,
  NormalizedTable,
  QueryExecuteResponse,
} from "../../types/api";
import { DataGridPanel, type EditableTableContext } from "./DataGridPanel";
import { DestructiveConfirmModal } from "./DestructiveConfirmModal";
import { DmlPreviewModal } from "./DmlPreviewModal";
import { getAllTables, tableKey } from "./fkQueryBuilder";
import { PageHeader } from "../../components/layout/PageHeader";

const SEARCH_MODES: { value: MagicSearchMode; label: string; hint: string }[] = [
  {
    value: "any_word",
    label: "At least one of the words",
    hint: "Matches rows containing any whitespace-separated word in any column",
  },
  {
    value: "all_words",
    label: "All of the words",
    hint: "Matches rows where every word appears in at least one column",
  },
  {
    value: "exact_phrase",
    label: "Exact phrase (substring)",
    hint: "Matches rows containing the exact phrase anywhere in a column",
  },
  {
    value: "exact_match",
    label: "Exact match (=)",
    hint: "Matches columns whose entire value equals the search text",
  },
  {
    value: "regex",
    label: "Regular expression",
    hint: "Matches columns using the database engine's REGEXP / ~ operator",
  },
];

function formatTableLabel(table: NormalizedTable): string {
  return table.schema && table.schema !== "main"
    ? `${table.schema}.${table.name}`
    : table.name;
}

export function MagicQueryPage() {
  const navigate = useNavigate();

  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const [selectedConnectionId, setSelectedConnectionId] = useState<string>("");
  const [selectedDatabase, setSelectedDatabase] = useState<string | null>(null);

  useEffect(() => {
    if (!selectedConnectionId && connections.length > 0) {
      setSelectedConnectionId(connections[0]!.id);
    }
  }, [connections, selectedConnectionId]);

  const activeConnection = useMemo(
    () => connections.find((c) => c.id === selectedConnectionId) ?? null,
    [connections, selectedConnectionId]
  );

  const {
    data: schema,
    isLoading: schemaLoading,
    error: schemaError,
  } = useQuery({
    queryKey: ["schema", selectedConnectionId, selectedDatabase],
    queryFn: () => api.getSchema(selectedConnectionId, selectedDatabase),
    enabled: !!selectedConnectionId,
  });

  const allTables = useMemo(() => getAllTables(schema), [schema]);

  // Search form state
  const [searchTerm, setSearchTerm] = useState("");
  const [mode, setMode] = useState<MagicSearchMode>("any_word");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [fastMode, setFastMode] = useState(false);
  const [textColumnsOnly, setTextColumnsOnly] = useState(false);
  const [rowLimit, setRowLimit] = useState(100);
  const [tableFilter, setTableFilter] = useState("");
  const [columnFilter, setColumnFilter] = useState("");
  const [selectedTableKeys, setSelectedTableKeys] = useState<Set<string>>(
    () => new Set()
  );
  const [showZeroMatches, setShowZeroMatches] = useState(false);
  const [showTablesSidebar, setShowTablesSidebar] = useState<boolean>(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return true;
    }
    return !window.matchMedia("(max-width: 1023px)").matches;
  });

  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return;
    }
    const mql = window.matchMedia("(max-width: 1023px)");
    const onChange = (e: MediaQueryListEvent) => setShowTablesSidebar(!e.matches);
    mql.addEventListener("change", onChange);
    return () => mql.removeEventListener("change", onChange);
  }, []);

  // Results & preview state
  const [searchResult, setSearchResult] = useState<MagicSearchResponse | null>(
    null
  );
  const [searchError, setSearchError] = useState<string | null>(null);
  const [activeTableResult, setActiveTableResult] =
    useState<MagicSearchTableResult | null>(null);
  const [gridResult, setGridResult] = useState<QueryExecuteResponse | null>(null);
  const [gridError, setGridError] = useState<string | null>(null);

  // DML & Export state
  const [isExporting, setIsExporting] = useState(false);
  const [pendingDml, setPendingDml] = useState<{
    ops: DmlOperation[];
    statements: string[];
    editableTable: EditableTableContext;
  } | null>(null);
  const [pendingConfirm, setPendingConfirm] = useState<{
    ops: DmlOperation[];
    reasons: string[];
    editableTable: EditableTableContext;
  } | null>(null);

  // Select all tables by default whenever schema loads or changes
  useEffect(() => {
    setSelectedTableKeys(
      new Set(allTables.map((t) => tableKey(t.schema, t.name)))
    );
    setSearchResult(null);
    setSearchError(null);
    setActiveTableResult(null);
    setGridResult(null);
    setGridError(null);
  }, [allTables]);

  const filteredTables = useMemo(() => {
    const q = tableFilter.trim().toLowerCase();
    if (!q) return allTables;
    return allTables.filter((t) => t.name.toLowerCase().includes(q));
  }, [allTables, tableFilter]);

  const toggleTable = useCallback((key: string) => {
    setSelectedTableKeys((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }, []);

  const selectAllFiltered = useCallback(() => {
    setSelectedTableKeys((prev) => {
      const next = new Set(prev);
      for (const t of filteredTables) {
        next.add(tableKey(t.schema, t.name));
      }
      return next;
    });
  }, [filteredTables]);

  const clearAllFiltered = useCallback(() => {
    setSelectedTableKeys((prev) => {
      const next = new Set(prev);
      for (const t of filteredTables) {
        next.delete(tableKey(t.schema, t.name));
      }
      return next;
    });
  }, [filteredTables]);

  const loadTableRowsMutation = useMutation({
    mutationFn: api.executeQuery,
    onSuccess: (data) => {
      setGridResult(data);
      setGridError(null);
    },
    onError: (err) => {
      setGridResult(null);
      setGridError(
        err instanceof Error ? err.message : "Failed to load matching rows"
      );
    },
  });

  const handleSelectMatchedTable = useCallback(
    (entry: MagicSearchTableResult) => {
      setActiveTableResult(entry);
      if (!entry.generated_sql || !selectedConnectionId) {
        setGridResult(null);
        return;
      }
      loadTableRowsMutation.mutate({
        connection_id: selectedConnectionId,
        database_name: selectedDatabase,
        sql: entry.generated_sql,
        limit: rowLimit,
      });
    },
    [selectedConnectionId, selectedDatabase, rowLimit, loadTableRowsMutation]
  );

  const magicSearchMutation = useMutation({
    mutationFn: api.magicSearch,
    onSuccess: (data) => {
      setSearchResult(data);
      setSearchError(null);
      const firstMatch = data.results.find((r) => r.match_count > 0);
      if (firstMatch) {
        handleSelectMatchedTable(firstMatch);
      } else {
        setActiveTableResult(null);
        setGridResult(null);
        setGridError(null);
      }
    },
    onError: (err) => {
      setSearchError(
        err instanceof Error ? err.message : "Magic search failed"
      );
    },
  });

  const handleRunSearch = useCallback(() => {
    if (!selectedConnectionId || !searchTerm.trim()) return;
    const colNeedle = columnFilter.trim().toLowerCase();

    const targets = allTables
      .filter((t) => selectedTableKeys.has(tableKey(t.schema, t.name)))
      .map((t) => {
        const cols = t.columns
          .filter((c) => {
            if (textColumnsOnly) {
              const fam = c.data_type_family.toLowerCase();
              const nat = c.native_type.toLowerCase();
              const isText =
                fam.includes("text") ||
                fam.includes("string") ||
                fam.includes("char") ||
                fam.includes("json") ||
                fam.includes("uuid") ||
                nat.includes("char") ||
                nat.includes("text") ||
                nat.includes("enum");
              if (!isText) return false;
            }
            return colNeedle ? c.name.toLowerCase().includes(colNeedle) : true;
          })
          .map((c) => c.name);
        return {
          schema: t.schema,
          table: t.name,
          columns: cols,
        };
      })
      .filter((t) => t.columns.length > 0);

    if (targets.length === 0) {
      setSearchError(
        "Select at least one table with matching searchable columns."
      );
      return;
    }

    setSearchError(null);
    magicSearchMutation.mutate({
      connection_id: selectedConnectionId,
      database_name: selectedDatabase,
      query: searchTerm.trim(),
      mode,
      case_sensitive: caseSensitive,
      fast_mode: fastMode,
      tables: targets,
      max_rows_per_table: rowLimit,
    });
  }, [
    selectedConnectionId,
    selectedDatabase,
    searchTerm,
    mode,
    caseSensitive,
    fastMode,
    textColumnsOnly,
    rowLimit,
    columnFilter,
    allTables,
    selectedTableKeys,
    magicSearchMutation,
  ]);

  const activeEditableTable = useMemo<EditableTableContext | null>(() => {
    if (!activeTableResult) return null;
    const found = allTables.find(
      (t) =>
        t.name === activeTableResult.table &&
        (t.schema === activeTableResult.schema ||
          (!t.schema && !activeTableResult.schema))
    );
    if (!found || !found.primary_key || found.primary_key.columns.length === 0) {
      return null;
    }
    return {
      schema: found.schema || null,
      table: found.name,
      primaryKeyColumns: found.primary_key.columns,
    };
  }, [activeTableResult, allTables]);

  const handleExport = useCallback(
    async (format: "csv" | "json") => {
      if (!selectedConnectionId || !activeTableResult?.generated_sql) return;
      setIsExporting(true);
      try {
        const blob = await api.exportQuery({
          connection_id: selectedConnectionId,
          sql: activeTableResult.generated_sql,
          format,
          limit: rowLimit,
        });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = `otdb_magic_${activeTableResult.table}.${format}`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        URL.revokeObjectURL(url);
      } catch (err) {
        setGridError(err instanceof Error ? err.message : "Export failed");
      } finally {
        setIsExporting(false);
      }
    },
    [selectedConnectionId, activeTableResult, rowLimit]
  );

  const previewDmlMutation = useMutation({
    mutationFn: api.previewDml,
    onSuccess: (res, vars) => {
      if (!activeEditableTable) return;
      setPendingDml({
        ops: vars.operations,
        statements: res.statements,
        editableTable: activeEditableTable,
      });
    },
  });

  const commitDmlMutation = useMutation({
    mutationFn: api.commitDml,
    onSuccess: () => {
      setPendingDml(null);
      setPendingConfirm(null);
      if (activeTableResult) {
        handleSelectMatchedTable(activeTableResult);
      }
    },
    onError: (err, vars) => {
      if (err instanceof ApiError && err.code === "confirmation_required") {
        if (activeEditableTable) {
          setPendingDml(null);
          setPendingConfirm({
            ops: vars.operations,
            reasons: err.reasons,
            editableTable: activeEditableTable,
          });
        }
      } else {
        setGridError(err instanceof Error ? err.message : "DML commit failed");
      }
    },
  });

  const handleOpenInSqlQuery = useCallback(() => {
    if (!selectedConnectionId || !activeTableResult?.generated_sql) return;
    const params = new URLSearchParams({
      connectionId: selectedConnectionId,
      sql: activeTableResult.generated_sql,
    });
    if (selectedDatabase) {
      params.set("database", selectedDatabase);
    }
    navigate(`/query?${params.toString()}`);
  }, [selectedConnectionId, selectedDatabase, activeTableResult, navigate]);

  const displayedTableResults = useMemo(() => {
    if (!searchResult) return [];
    const sorted = [...searchResult.results].sort(
      (a, b) => b.match_count - a.match_count
    );
    if (showZeroMatches) return sorted;
    return sorted.filter((r) => r.match_count > 0 || r.error !== null);
  }, [searchResult, showZeroMatches]);

  return (
    <div className="flex h-full flex-col overflow-hidden bg-slate-950 text-slate-100">
      {/* Mobile & Tablet Workspace Header (< lg) */}
      <header className="shrink-0 space-y-2 border-b border-slate-800 bg-slate-900/70 px-3 py-2.5 sm:px-4 lg:hidden">
        {/* Row 1: Title | Tables */}
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-300 ring-1 ring-inset ring-indigo-500/30">
            <Sparkles className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <h1 className="truncate text-sm font-semibold leading-tight text-white">
              Magic Query
            </h1>
            <p className="truncate text-[11px] leading-tight text-slate-400">
              Cross-table database search
            </p>
          </div>
          <div className="hidden h-5 w-px bg-slate-800 sm:block" />
          <button
            type="button"
            onClick={() => setShowTablesSidebar((v) => !v)}
            className={`flex h-8 shrink-0 items-center gap-1.5 rounded-md border px-2.5 text-xs ${
              showTablesSidebar
                ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-200"
                : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
            }`}
          >
            <Table2 className="h-3.5 w-3.5" />
            Tables
          </button>
          {activeConnection?.is_read_only && (
            <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-amber-500/40 bg-amber-500/10 px-2 py-0.5 text-[10px] font-medium text-amber-300">
              <Lock className="h-2.5 w-2.5" />
              RO
            </span>
          )}
        </div>

        {/* Row 2: Database Icon | Connection | Database */}
        <div className="flex items-center gap-2">
          <Database className="h-4 w-4 shrink-0 text-slate-400" />
          <select
            value={selectedConnectionId}
            onChange={(e) => {
              setSelectedConnectionId(e.target.value);
              setSelectedDatabase(null);
            }}
            aria-label="Select connection"
            className="h-8 min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none sm:px-2.5"
          >
            {connections.length === 0 ? (
              <option value="">No connections</option>
            ) : (
              connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine})
                </option>
              ))
            )}
          </select>

          {schema && schema.available_databases.length > 0 && (
            <select
              value={selectedDatabase ?? schema.database_name}
              onChange={(e) => setSelectedDatabase(e.target.value)}
              aria-label="Select database"
              className="h-8 min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2 font-mono text-xs text-indigo-300 focus:border-indigo-500 focus:outline-none sm:px-2.5"
            >
              {schema.available_databases.map((db) => (
                <option key={db} value={db}>
                  {db}
                </option>
              ))}
            </select>
          )}
        </div>
      </header>

      {/* Desktop Top Toolbar */}
      <div className="hidden lg:block">
        <PageHeader
          title="Magic Query"
          subtitle="Cross-table database search"
          icon={Sparkles}
        >
          <button
            type="button"
            onClick={() => setShowTablesSidebar((v) => !v)}
            className={`flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs ${
              showTablesSidebar
                ? "border-indigo-500/50 bg-indigo-500/15 text-indigo-200"
                : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
            }`}
          >
            <Table2 className="h-3.5 w-3.5" />
            Tables
          </button>

          <div className="flex items-center gap-2">
            <Database className="h-4 w-4 shrink-0 text-slate-400" />
            <select
              value={selectedConnectionId}
              onChange={(e) => {
                setSelectedConnectionId(e.target.value);
                setSelectedDatabase(null);
              }}
              aria-label="Select connection"
              className="h-8 rounded-md border border-slate-700 bg-slate-900 px-2.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
              {connections.length === 0 ? (
                <option value="">No connections</option>
              ) : (
                connections.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name} ({c.engine})
                  </option>
                ))
              )}
            </select>
          </div>

          {schema && schema.available_databases.length > 0 && (
            <select
              value={selectedDatabase ?? schema.database_name}
              onChange={(e) => setSelectedDatabase(e.target.value)}
              aria-label="Select database"
              className="h-8 rounded-md border border-slate-700 bg-slate-900 px-2.5 font-mono text-xs text-indigo-300 focus:border-indigo-500 focus:outline-none"
            >
              {schema.available_databases.map((db) => (
                <option key={db} value={db}>
                  {db}
                </option>
              ))}
            </select>
          )}

          {activeConnection?.is_read_only && (
            <span className="inline-flex items-center gap-1 rounded-full border border-amber-500/40 bg-amber-500/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-300">
              <Lock className="h-3 w-3" />
              Read-Only
            </span>
          )}
        </PageHeader>
      </div>

      {/* Main Split Body */}
      <div className="relative flex min-h-0 flex-1 overflow-hidden">
        {/* Left Panel: Table Checklist */}
        {showTablesSidebar && (
          <aside className="absolute inset-y-0 left-0 z-20 flex w-72 max-w-[85vw] shrink-0 flex-col border-r border-slate-800 bg-slate-950/95 backdrop-blur-xs lg:static lg:bg-slate-900/40">
          <div className="border-b border-slate-800 p-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                Tables ({formatNumber(selectedTableKeys.size)}/{formatNumber(allTables.length)})
              </span>
              <div className="flex items-center gap-2 text-[11px]">
                <button
                  type="button"
                  onClick={selectAllFiltered}
                  className="text-indigo-400 hover:text-indigo-300"
                >
                  All
                </button>
                <span className="text-slate-600">/</span>
                <button
                  type="button"
                  onClick={clearAllFiltered}
                  className="text-slate-400 hover:text-slate-200"
                >
                  None
                </button>
              </div>
            </div>
            <div className="relative mt-2">
              <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-500" />
              <input
                type="text"
                value={tableFilter}
                onChange={(e) => setTableFilter(e.target.value)}
                placeholder="Filter tables..."
                className="w-full rounded-md border border-slate-700 bg-slate-950 py-1.5 pl-8 pr-2.5 text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
              />
            </div>
          </div>

          <div className="flex-1 overflow-y-auto p-2">
            {schemaLoading ? (
              <div className="flex items-center gap-2 p-3 text-xs text-slate-400">
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                Loading tables...
              </div>
            ) : schemaError ? (
              <div className="rounded-md border border-rose-500/30 bg-rose-500/10 p-2.5 text-xs text-rose-300">
                {schemaError instanceof Error
                  ? schemaError.message
                  : "Failed to load schema"}
              </div>
            ) : filteredTables.length === 0 ? (
              <div className="p-3 text-xs text-slate-500">
                No tables found.
              </div>
            ) : (
              <div className="space-y-0.5">
                {filteredTables.map((t) => {
                  const key = tableKey(t.schema, t.name);
                  const checked = selectedTableKeys.has(key);
                  return (
                    <button
                      key={key}
                      type="button"
                      onClick={() => toggleTable(key)}
                      className={`flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-xs transition-colors ${
                        checked
                          ? "bg-indigo-600/10 text-slate-100 hover:bg-indigo-600/20"
                          : "text-slate-400 hover:bg-slate-800/60"
                      }`}
                    >
                      <span className="flex min-w-0 items-center gap-2">
                        {checked ? (
                          <CheckSquare className="h-3.5 w-3.5 shrink-0 text-indigo-400" />
                        ) : (
                          <Square className="h-3.5 w-3.5 shrink-0 text-slate-600" />
                        )}
                        <span
                          className="truncate font-mono"
                          title={formatTableLabel(t)}
                        >
                          {t.name}
                        </span>
                      </span>
                      <span className="ml-2 shrink-0 text-[10px] text-slate-500">
                        {formatNumber(t.columns.length)}c
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </aside>
        )}

        {/* Right Main Area: Search Controls + Matched Tables + Data Grid */}
        <div className="flex flex-1 flex-col overflow-hidden">
          {/* Search Criteria Card */}
          <section className="border-b border-slate-800 bg-slate-900/30 p-4">
            <div className="flex flex-wrap items-center gap-2.5">
              <div className="relative min-w-[260px] flex-1">
                <Search className="pointer-events-none absolute left-3 top-2.5 h-4 w-4 text-slate-400" />
                <input
                  type="text"
                  value={searchTerm}
                  onChange={(e) => setSearchTerm(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") handleRunSearch();
                  }}
                  placeholder="Words or values to search for across selected tables..."
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 py-2 pl-9 pr-3 text-sm text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <button
                type="button"
                onClick={handleRunSearch}
                disabled={
                  !selectedConnectionId ||
                  !searchTerm.trim() ||
                  magicSearchMutation.isPending
                }
                className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {magicSearchMutation.isPending ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Sparkles className="h-3.5 w-3.5" />
                )}
                Find in Database
              </button>
            </div>

            {/* phpMyAdmin-style Options Row */}
            <div className="mt-3 flex flex-wrap items-center gap-4 text-xs">
              <label className="flex items-center gap-2 text-slate-300">
                <span className="text-slate-400">Find:</span>
                <select
                  value={mode}
                  onChange={(e) => setMode(e.target.value as MagicSearchMode)}
                  title={SEARCH_MODES.find((m) => m.value === mode)?.hint}
                  className="rounded-md border border-slate-700 bg-slate-950 px-2.5 py-1 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
                >
                  {SEARCH_MODES.map((m) => (
                    <option key={m.value} value={m.value}>
                      {m.label}
                    </option>
                  ))}
                </select>
              </label>

              <label className="flex cursor-pointer items-center gap-1.5 text-slate-300">
                <input
                  type="checkbox"
                  checked={caseSensitive}
                  onChange={(e) => setCaseSensitive(e.target.checked)}
                  className="h-3.5 w-3.5 rounded border-slate-600 bg-slate-950 text-indigo-500"
                />
                Case-sensitive
              </label>

              <label
                className="flex cursor-pointer items-center gap-1.5 text-slate-300"
                title="Stop scanning each table on the first matching row (much faster on large tables)"
              >
                <input
                  type="checkbox"
                  checked={fastMode}
                  onChange={(e) => setFastMode(e.target.checked)}
                  className="h-3.5 w-3.5 rounded border-slate-600 bg-slate-950 text-indigo-500"
                />
                Fast check (1+)
              </label>

              <label
                className="flex cursor-pointer items-center gap-1.5 text-slate-300"
                title="Skip numeric, date, and binary columns"
              >
                <input
                  type="checkbox"
                  checked={textColumnsOnly}
                  onChange={(e) => setTextColumnsOnly(e.target.checked)}
                  className="h-3.5 w-3.5 rounded border-slate-600 bg-slate-950 text-indigo-500"
                />
                Text columns only
              </label>

              <label className="flex items-center gap-2 text-slate-300">
                <span className="text-slate-400">Column filter:</span>
                <input
                  type="text"
                  value={columnFilter}
                  onChange={(e) => setColumnFilter(e.target.value)}
                  placeholder="All columns"
                  className="w-36 rounded-md border border-slate-700 bg-slate-950 px-2 py-1 text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                />
              </label>

              <label className="flex items-center gap-2 text-slate-300">
                <span className="text-slate-400">Preview limit:</span>
                <input
                  type="number"
                  min={1}
                  max={1000}
                  value={rowLimit}
                  onChange={(e) =>
                    setRowLimit(
                      Math.max(1, Math.min(1000, Number(e.target.value) || 100))
                    )
                  }
                  className="w-20 rounded-md border border-slate-700 bg-slate-950 px-2 py-1 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
                />
              </label>
            </div>

            {searchError && (
              <div className="mt-3 flex items-center gap-2 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
                <AlertCircle className="h-4 w-4 shrink-0" />
                {searchError}
              </div>
            )}
          </section>

          {/* Results Area */}
          {!searchResult ? (
            <div className="flex flex-1 flex-col items-center justify-center p-8 text-center">
              <div className="rounded-xl border border-slate-800 bg-slate-900/40 px-8 py-6">
                <Sparkles className="mx-auto h-7 w-7 text-indigo-400" />
                <h2 className="mt-2 text-sm font-semibold text-white">
                  Cross-Table Database Search
                </h2>
                <p className="mt-1 max-w-md text-xs text-slate-400">
                  Enter a search term, choose your tables on the left, and click{" "}
                  <span className="text-indigo-300">Find in Database</span> to
                  locate matching records across your database.
                </p>
              </div>
            </div>
          ) : (
            <div className="flex flex-1 flex-col overflow-hidden">
              {/* Summary Strip */}
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 bg-slate-900/50 px-4 py-2 text-xs">
                <div className="flex flex-wrap items-center gap-3">
                  <span className="font-semibold text-white">
                    {searchResult.fast_mode
                      ? `${formatNumber(searchResult.tables_matched)} matching tables`
                      : `${formatNumber(searchResult.total_matches)} total matches`}
                  </span>
                  <span className="text-slate-400">
                    {searchResult.fast_mode ? (
                      <>out of {formatNumber(searchResult.tables_searched)} searched</>
                    ) : (
                      <>
                        in{" "}
                        <strong className="text-slate-200">
                          {formatNumber(searchResult.tables_matched)}
                        </strong>{" "}
                        of {formatNumber(searchResult.tables_searched)} tables
                      </>
                    )}
                  </span>
                  <span className="text-slate-500">
                    ({formatDuration(searchResult.duration_ms)})
                  </span>
                </div>

                <div className="flex items-center gap-3">
                  <label className="flex cursor-pointer items-center gap-1.5 text-slate-400">
                    <input
                      type="checkbox"
                      checked={showZeroMatches}
                      onChange={(e) => setShowZeroMatches(e.target.checked)}
                      className="h-3.5 w-3.5 rounded border-slate-600 bg-slate-950 text-indigo-500"
                    />
                    Show 0-match tables
                  </label>

                  {activeTableResult?.generated_sql && (
                    <button
                      type="button"
                      onClick={handleOpenInSqlQuery}
                      className="inline-flex items-center gap-1.5 rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs font-medium text-slate-200 hover:bg-slate-700"
                    >
                      <ExternalLink className="h-3 w-3" />
                      Open in SQL Query
                    </button>
                  )}
                </div>
              </div>

              {/* Matched Tables + Grid Split */}
              <div className="flex min-h-0 flex-1 flex-col overflow-hidden md:flex-row">
                {/* Matched Tables List */}
                <div className="max-h-48 w-full shrink-0 overflow-y-auto border-b border-slate-800 bg-slate-900/20 p-2 md:max-h-none md:w-64 md:border-b-0 md:border-r">
                  {displayedTableResults.length === 0 ? (
                    <div className="p-3 text-xs text-slate-500">
                      No matching rows found in any selected table.
                    </div>
                  ) : (
                    <div className="space-y-1">
                      {displayedTableResults.map((entry) => {
                        const isActive =
                          activeTableResult?.table === entry.table &&
                          activeTableResult?.schema === entry.schema;
                        const label =
                          entry.schema && entry.schema !== "main"
                            ? `${entry.schema}.${entry.table}`
                            : entry.table;
                        return (
                          <button
                            key={`${entry.schema}.${entry.table}`}
                            type="button"
                            onClick={() => handleSelectMatchedTable(entry)}
                            className={`flex w-full items-center justify-between rounded-md px-2.5 py-2 text-left text-xs transition-colors ${
                              isActive
                                ? "bg-indigo-600/20 text-indigo-200 ring-1 ring-inset ring-indigo-500/40"
                                : "text-slate-300 hover:bg-slate-800/70"
                            }`}
                          >
                            <span className="flex min-w-0 items-center gap-2">
                              <Table2 className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                              <span
                                className="truncate font-mono"
                                title={label}
                              >
                                {entry.table}
                              </span>
                            </span>
                            {entry.error ? (
                              <span
                                title={entry.error}
                                className="ml-2 shrink-0 rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] font-medium text-rose-300"
                              >
                                Error
                              </span>
                            ) : (
                              <span
                                className={`ml-2 shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                                  entry.match_count > 0
                                    ? "bg-emerald-500/20 text-emerald-300"
                                    : "bg-slate-800 text-slate-500"
                                }`}
                              >
                                {searchResult.fast_mode && entry.match_count > 0
                                  ? "1+"
                                  : entry.match_count}
                              </span>
                            )}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>

                {/* Data Grid Preview */}
                <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
                  {activeTableResult?.error && (
                    <div className="m-3 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
                      {activeTableResult.error}
                    </div>
                  )}
                  {gridError && (
                    <div className="m-3 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
                      {gridError}
                    </div>
                  )}
                  {loadTableRowsMutation.isPending ? (
                    <div className="flex flex-1 items-center justify-center gap-2 text-xs text-slate-400">
                      <Loader2 className="h-4 w-4 animate-spin" />
                      Loading matching rows...
                    </div>
                  ) : (
                    <DataGridPanel
                      result={gridResult}
                      isReadOnly={activeConnection?.is_read_only ?? true}
                      editableTable={activeEditableTable}
                      onExport={handleExport}
                      isExporting={isExporting}
                      allowInsert={false}
                      onPreviewDml={(ops) => {
                        if (!activeEditableTable || !selectedConnectionId) return;
                        previewDmlMutation.mutate({
                          connection_id: selectedConnectionId,
                          schema: activeEditableTable.schema,
                          table: activeEditableTable.table,
                          operations: ops,
                        });
                      }}
                    />
                  )}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Inline DML Preview Modal */}
      <DmlPreviewModal
        open={!!pendingDml}
        statements={pendingDml?.statements ?? []}
        isCommitting={commitDmlMutation.isPending}
        onCancel={() => setPendingDml(null)}
        onCommit={() => {
          if (!pendingDml || !selectedConnectionId) return;
          commitDmlMutation.mutate({
            connection_id: selectedConnectionId,
            database_name: selectedDatabase,
            schema: pendingDml.editableTable.schema,
            table: pendingDml.editableTable.table,
            operations: pendingDml.ops,
            confirm_destructive: false,
          });
        }}
      />

      {/* Destructive SQL Confirmation Modal */}
      <DestructiveConfirmModal
        open={!!pendingConfirm}
        sql={pendingConfirm ? `${pendingConfirm.ops.length} DML operation(s)` : ""}
        reasons={pendingConfirm?.reasons ?? []}
        isSubmitting={commitDmlMutation.isPending}
        onCancel={() => setPendingConfirm(null)}
        onConfirm={() => {
          if (!pendingConfirm || !selectedConnectionId) return;
          commitDmlMutation.mutate({
            connection_id: selectedConnectionId,
            database_name: selectedDatabase,
            schema: pendingConfirm.editableTable.schema,
            table: pendingConfirm.editableTable.table,
            operations: pendingConfirm.ops,
            confirm_destructive: true,
          });
        }}
      />
    </div>
  );
}
