import { useCallback, useEffect, useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  BookmarkPlus,
  ChevronDown,
  ChevronUp,
  Clock,
  Database,
  History,
  Lock,
  Play,
  Plus,
  Table2,
  TerminalSquare,
  Trash2,
  X,
} from "lucide-react";
import { PageHeader } from "../../components/layout/PageHeader";
import { api, ApiError } from "../../lib/apiClient";
import { formatDuration } from "../../lib/formatDuration";
import { formatNumber } from "../../lib/formatNumber";
import type {
  DmlOperation,
  EngineKind,
  NormalizedTable,
  QueryExecuteResponse,
} from "../../types/api";
import { SqlCodeEditor } from "./SqlCodeEditor";
import { DataGridPanel, type EditableTableContext } from "./DataGridPanel";
import { DestructiveConfirmModal } from "./DestructiveConfirmModal";
import { DmlPreviewModal } from "./DmlPreviewModal";

interface QueryTab {
  id: string;
  title: string;
  sql: string;
  selectedText: string;
  result: QueryExecuteResponse | null;
  error: string | null;
  editableTable: EditableTableContext | null;
}

function quoteIdent(engine: EngineKind, name: string): string {
  if (engine === "mysql" || engine === "mariadb") {
    return `\`${name.replace(/`/g, "``")}\``;
  }
  return `"${name.replace(/"/g, '""')}"`;
}

function buildSelectForTable(engine: EngineKind, table: NormalizedTable): string {
  const qualified =
    table.schema && table.schema !== "main" && engine === "postgres"
      ? `${quoteIdent(engine, table.schema)}.${quoteIdent(engine, table.name)}`
      : quoteIdent(engine, table.name);
  return `SELECT * FROM ${qualified} LIMIT 1000;`;
}

export function SqlWorkspacePage() {
  const queryClient = useQueryClient();
  const [searchParams] = useSearchParams();

  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const [selectedConnectionId, setSelectedConnectionId] = useState<string>(
    () => searchParams.get("connectionId") ?? ""
  );
  const [selectedDatabase, setSelectedDatabase] = useState<string | null>(
    () => searchParams.get("database")
  );
  const [tableFilter, setTableFilter] = useState("");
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
    const onChange = (e: MediaQueryListEvent) => {
      setShowTablesSidebar(!e.matches);
    };
    mql.addEventListener("change", onChange);
    return () => mql.removeEventListener("change", onChange);
  }, []);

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

  const { data: snippets = [] } = useQuery({
    queryKey: ["snippets", selectedConnectionId],
    queryFn: () => api.listSnippets(selectedConnectionId || undefined),
  });

  const { data: history = [] } = useQuery({
    queryKey: ["query-history", selectedConnectionId],
    queryFn: () =>
      api.listQueryHistory(selectedConnectionId || undefined, 50),
    enabled: !!selectedConnectionId,
  });

  const [tabs, setTabs] = useState<QueryTab[]>([
    {
      id: "tab-1",
      title: "Query 1",
      sql: searchParams.get("sql") ?? "SELECT 1 AS status;",
      selectedText: "",
      result: null,
      error: null,
      editableTable: null,
    },
  ]);
  const [activeTabId, setActiveTabId] = useState("tab-1");
  const [rowLimit, setRowLimit] = useState<number>(1000);
  const [rightDrawer, setRightDrawer] = useState<"none" | "snippets" | "history">(
    "none"
  );
  const [snippetTitle, setSnippetTitle] = useState("");
  const [showSaveSnippet, setShowSaveSnippet] = useState(false);
  const [editorCollapsed, setEditorCollapsed] = useState(false);

  // Destructive confirmation state
  const [pendingConfirm, setPendingConfirm] = useState<{
    sql: string;
    reasons: string[];
  } | null>(null);

  // Inline DML preview modal state
  const [pendingDml, setPendingDml] = useState<{
    ops: DmlOperation[];
    statements: string[];
    editableTable: EditableTableContext;
  } | null>(null);

  const activeTab = useMemo(
    () => tabs.find((t) => t.id === activeTabId) ?? tabs[0]!,
    [tabs, activeTabId]
  );

  const updateActiveTab = useCallback(
    (updater: (tab: QueryTab) => QueryTab) => {
      setTabs((prev) =>
        prev.map((t) => (t.id === activeTab.id ? updater(t) : t))
      );
    },
    [activeTab.id]
  );

  const executeMutation = useMutation({
    mutationFn: api.executeQuery,
    onSuccess: (data) => {
      setPendingConfirm(null);
      updateActiveTab((t) => ({ ...t, result: data, error: null }));
      queryClient.invalidateQueries({
        queryKey: ["query-history", selectedConnectionId],
      });
    },
    onError: (err, variables) => {
      if (err instanceof ApiError && err.code === "confirmation_required") {
        setPendingConfirm({
          sql: variables.sql,
          reasons:
            err.reasons.length > 0
              ? err.reasons
              : [err.message || "Destructive operation detected"],
        });
        return;
      }
      updateActiveTab((t) => ({
        ...t,
        error: err instanceof Error ? err.message : "Query execution failed",
      }));
      queryClient.invalidateQueries({
        queryKey: ["query-history", selectedConnectionId],
      });
    },
  });

  const handleExecute = useCallback(
    (selectedOnly: boolean) => {
      if (!selectedConnectionId) return;
      const sqlToRun =
        selectedOnly && activeTab.selectedText.trim()
          ? activeTab.selectedText
          : activeTab.sql;
      if (!sqlToRun.trim()) return;

      executeMutation.mutate({
        connection_id: selectedConnectionId,
        sql: sqlToRun,
        limit: rowLimit,
        confirm_destructive: false,
        database_name: selectedDatabase ?? activeConnection?.database_name,
      });
    },
    [
      selectedConnectionId,
      selectedDatabase,
      activeTab.selectedText,
      activeTab.sql,
      rowLimit,
      activeConnection?.database_name,
      executeMutation,
    ]
  );

  const exportMutation = useMutation({
    mutationFn: api.exportQuery,
    onSuccess: (blob, variables) => {
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `otdb_export.${variables.format}`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
    },
    onError: (err) => {
      updateActiveTab((t) => ({
        ...t,
        error: err instanceof Error ? err.message : "Export failed",
      }));
    },
  });

  const previewDmlMutation = useMutation({
    mutationFn: api.previewDml,
    onSuccess: (resp, variables) => {
      if (!activeTab.editableTable) return;
      setPendingDml({
        ops: variables.operations,
        statements: resp.statements,
        editableTable: activeTab.editableTable,
      });
    },
    onError: (err) => {
      updateActiveTab((t) => ({
        ...t,
        error: err instanceof Error ? err.message : "DML preview failed",
      }));
    },
  });

  const commitDmlMutation = useMutation({
    mutationFn: api.commitDml,
    onSuccess: () => {
      setPendingDml(null);
      handleExecute(false);
    },
    onError: (err) => {
      setPendingDml(null);
      updateActiveTab((t) => ({
        ...t,
        error: err instanceof Error ? err.message : "DML commit failed",
      }));
    },
  });

  const saveSnippetMutation = useMutation({
    mutationFn: api.createSnippet,
    onSuccess: () => {
      setSnippetTitle("");
      setShowSaveSnippet(false);
      queryClient.invalidateQueries({
        queryKey: ["snippets", selectedConnectionId],
      });
    },
  });

  const deleteSnippetMutation = useMutation({
    mutationFn: api.deleteSnippet,
    onSuccess: () => {
      queryClient.invalidateQueries({
        queryKey: ["snippets", selectedConnectionId],
      });
    },
  });

  const handleAddTab = () => {
    const nextNum = tabs.length + 1;
    const newTab: QueryTab = {
      id: `tab-${Date.now()}`,
      title: `Query ${nextNum}`,
      sql: "",
      selectedText: "",
      result: null,
      error: null,
      editableTable: null,
    };
    setTabs((prev) => [...prev, newTab]);
    setActiveTabId(newTab.id);
  };

  const handleCloseTab = (id: string) => {
    if (tabs.length === 1) return;
    setTabs((prev) => {
      const next = prev.filter((t) => t.id !== id);
      if (activeTabId === id && next[0]) {
        setActiveTabId(next[0].id);
      }
      return next;
    });
  };

  const handleBrowseTable = (tbl: NormalizedTable) => {
    if (!activeConnection) return;
    const sql = buildSelectForTable(activeConnection.engine, tbl);
    const editableTable: EditableTableContext = {
      schema: tbl.schema || null,
      table: tbl.name,
      primaryKeyColumns: tbl.primary_key?.columns ?? [],
    };
    updateActiveTab((t) => ({
      ...t,
      title: tbl.name,
      sql,
      editableTable,
      error: null,
    }));
    executeMutation.mutate({
      connection_id: activeConnection.id,
      sql,
      limit: rowLimit,
      confirm_destructive: false,
      database_name: selectedDatabase ?? activeConnection.database_name,
    });
  };

  return (
    <div className="flex h-full flex-col overflow-hidden bg-slate-950 text-slate-100">
      {/* Mobile Workspace Header (4-row compact layout) */}
      <header className="shrink-0 space-y-2 border-b border-slate-800 bg-slate-900/70 px-3 py-2.5 md:hidden">
        {/* Row 1: Title | Tables */}
        <div className="flex items-center gap-2">
          <div className="flex min-w-0 items-center gap-2">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-300 ring-1 ring-inset ring-indigo-500/30">
              <TerminalSquare className="h-4 w-4" />
            </div>
            <h1 className="truncate text-sm font-semibold text-white">
              SQL Query
            </h1>
            {activeConnection?.is_read_only && (
              <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-amber-500/40 bg-amber-500/10 px-2 py-0.5 text-[10px] font-medium text-amber-300">
                <Lock className="h-2.5 w-2.5" />
                RO
              </span>
            )}
          </div>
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
        </div>

        {/* Row 2: Connection | Database */}
        <div className="flex items-center gap-2">
          <div className="flex min-w-0 flex-1 items-center gap-1.5">
            <Database className="h-4 w-4 shrink-0 text-slate-400" />
            <select
              aria-label="Connection"
              value={selectedConnectionId}
              onChange={(e) => {
                setSelectedConnectionId(e.target.value);
                setSelectedDatabase(null);
                setTableFilter("");
              }}
              className="h-8 min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
            {connections.length === 0 && (
              <option value="">No connections configured</option>
            )}
            {connections.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.engine})
              </option>
            ))}
            </select>
          </div>

          {schema?.available_databases && schema.available_databases.length > 0 && (
            <select
              aria-label="Database"
              value={selectedDatabase ?? schema.database_name}
              onChange={(e) => setSelectedDatabase(e.target.value)}
              title="Active Database"
              className="h-8 min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2 font-mono text-xs text-indigo-300 focus:border-indigo-500 focus:outline-none"
            >
              {schema.available_databases.map((db) => (
                <option key={db} value={db}>
                  {db}
                </option>
              ))}
            </select>
          )}
        </div>

        {/* Row 3: Limit | Run */}
        <div className="flex items-center justify-between gap-2">
          <label className="flex items-center gap-1.5 text-xs text-slate-400">
            <span>Limit:</span>
            <input
              type="number"
              min={1}
              max={50000}
              value={rowLimit}
              onChange={(e) =>
                setRowLimit(
                  Math.max(1, Math.min(50000, Number(e.target.value) || 1000))
                )
              }
              className="h-8 w-24 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            />
          </label>

          <div className="flex items-center gap-1.5">
            {activeTab.selectedText.trim().length > 0 && (
              <button
                type="button"
                disabled={!selectedConnectionId || executeMutation.isPending}
                onClick={() => handleExecute(true)}
                className="flex h-8 items-center gap-1 rounded-md border border-indigo-500/50 bg-indigo-500/15 px-2.5 text-xs font-medium text-indigo-200 hover:bg-indigo-500/25"
              >
                <Play className="h-3.5 w-3.5" />
                Selection
              </button>
            )}
            <button
              type="button"
              disabled={!selectedConnectionId || executeMutation.isPending}
              onClick={() => handleExecute(false)}
              className="flex h-8 items-center gap-1.5 rounded-md bg-indigo-600 px-3 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {executeMutation.isPending ? "Running..." : "Run"}
            </button>
          </div>
        </div>

        {/* Row 4: Save | Snippets | History */}
        <div className="grid grid-cols-3 gap-2">
          <button
            type="button"
            onClick={() => setShowSaveSnippet((v) => !v)}
            className="flex h-8 items-center justify-center gap-1 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-300 hover:bg-slate-800"
          >
            <BookmarkPlus className="h-3.5 w-3.5 shrink-0" />
            <span>Save</span>
          </button>

          <button
            type="button"
            onClick={() =>
              setRightDrawer((d) => (d === "snippets" ? "none" : "snippets"))
            }
            className={`flex h-8 items-center justify-center gap-1 rounded-md border px-2 text-xs ${
              rightDrawer === "snippets"
                ? "border-indigo-500 bg-indigo-500/15 text-indigo-200"
                : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
            }`}
          >
            <BookmarkPlus className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate">Snippets ({formatNumber(snippets.length)})</span>
          </button>

          <button
            type="button"
            onClick={() =>
              setRightDrawer((d) => (d === "history" ? "none" : "history"))
            }
            className={`flex h-8 items-center justify-center gap-1 rounded-md border px-2 text-xs ${
              rightDrawer === "history"
                ? "border-indigo-500 bg-indigo-500/15 text-indigo-200"
                : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
            }`}
          >
            <History className="h-3.5 w-3.5 shrink-0" />
            <span>History</span>
          </button>
        </div>
      </header>

      {/* Tablet Workspace Header (3-row layout: md to < lg) */}
      <header className="hidden shrink-0 space-y-2 border-b border-slate-800 bg-slate-900/70 px-4 py-2.5 md:block lg:hidden">
        {/* Row 1: Title | Tables */}
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-300 ring-1 ring-inset ring-indigo-500/30">
            <TerminalSquare className="h-4 w-4" />
          </div>
          <h1 className="text-sm font-semibold text-white">SQL Query</h1>
          <div className="h-5 w-px bg-slate-800" />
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
            <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-amber-500/40 bg-amber-500/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-300">
              <Lock className="h-3 w-3" />
              Read-Only
            </span>
          )}
        </div>

        {/* Row 2: Connection | Database | Limit | Run */}
        <div className="flex items-center gap-2">
          <Database className="h-4 w-4 shrink-0 text-slate-400" />
          <select
            aria-label="Connection"
            value={selectedConnectionId}
            onChange={(e) => {
              setSelectedConnectionId(e.target.value);
              setSelectedDatabase(null);
              setTableFilter("");
            }}
            className="h-8 min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
          >
            {connections.length === 0 && (
              <option value="">No connections configured</option>
            )}
            {connections.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.engine})
              </option>
            ))}
          </select>

          {schema?.available_databases && schema.available_databases.length > 0 && (
            <select
              aria-label="Database"
              value={selectedDatabase ?? schema.database_name}
              onChange={(e) => setSelectedDatabase(e.target.value)}
              title="Active Database"
              className="h-8 min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2.5 font-mono text-xs text-indigo-300 focus:border-indigo-500 focus:outline-none"
            >
              {schema.available_databases.map((db) => (
                <option key={db} value={db}>
                  {db}
                </option>
              ))}
            </select>
          )}

          <label className="flex shrink-0 items-center gap-1.5 text-xs text-slate-400">
            <span>Limit:</span>
            <input
              type="number"
              min={1}
              max={50000}
              value={rowLimit}
              onChange={(e) =>
                setRowLimit(
                  Math.max(1, Math.min(50000, Number(e.target.value) || 1000))
                )
              }
              className="h-8 w-20 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            />
          </label>

          {activeTab.selectedText.trim().length > 0 && (
            <button
              type="button"
              disabled={!selectedConnectionId || executeMutation.isPending}
              onClick={() => handleExecute(true)}
              className="flex h-8 shrink-0 items-center gap-1.5 rounded-md border border-indigo-500/50 bg-indigo-500/15 px-2.5 text-xs font-medium text-indigo-200 hover:bg-indigo-500/25"
            >
              <Play className="h-3.5 w-3.5" />
              Run Selection
            </button>
          )}

          <button
            type="button"
            disabled={!selectedConnectionId || executeMutation.isPending}
            onClick={() => handleExecute(false)}
            className="flex h-8 shrink-0 items-center gap-1.5 rounded-md bg-indigo-600 px-3 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            <Play className="h-3.5 w-3.5" />
            {executeMutation.isPending ? "Running..." : "Run (Ctrl+Enter)"}
          </button>
        </div>

        {/* Row 3: Save | Snippets | History */}
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setShowSaveSnippet((v) => !v)}
            className="flex h-8 items-center gap-1 rounded-md border border-slate-700 bg-slate-900 px-2.5 text-xs text-slate-300 hover:bg-slate-800"
          >
            <BookmarkPlus className="h-3.5 w-3.5" />
            Save
          </button>

          <button
            type="button"
            onClick={() =>
              setRightDrawer((d) => (d === "snippets" ? "none" : "snippets"))
            }
            className={`flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs ${
              rightDrawer === "snippets"
                ? "border-indigo-500 bg-indigo-500/15 text-indigo-200"
                : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
            }`}
          >
            <BookmarkPlus className="h-3.5 w-3.5" />
            Snippets ({formatNumber(snippets.length)})
          </button>

          <button
            type="button"
            onClick={() =>
              setRightDrawer((d) => (d === "history" ? "none" : "history"))
            }
            className={`flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs ${
              rightDrawer === "history"
                ? "border-indigo-500 bg-indigo-500/15 text-indigo-200"
                : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
            }`}
          >
            <History className="h-3.5 w-3.5" />
            History
          </button>
        </div>
      </header>

      {/* Desktop Top Workspace Bar */}
      <div className="hidden lg:block">
        <PageHeader
          title="SQL Query"
          icon={TerminalSquare}
          actions={
          <>
            <button
              type="button"
              disabled={!selectedConnectionId || executeMutation.isPending}
              onClick={() => handleExecute(false)}
              className="flex h-8 items-center gap-1.5 rounded-md bg-indigo-600 px-3 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {executeMutation.isPending ? "Running..." : "Run (Ctrl+Enter)"}
            </button>

            {activeTab.selectedText.trim().length > 0 && (
              <button
                type="button"
                disabled={!selectedConnectionId || executeMutation.isPending}
                onClick={() => handleExecute(true)}
                className="flex h-8 items-center gap-1.5 rounded-md border border-indigo-500/50 bg-indigo-500/15 px-3 text-xs font-medium text-indigo-200 hover:bg-indigo-500/25"
              >
                <Play className="h-3.5 w-3.5" />
                Run Selection
              </button>
            )}

            <button
              type="button"
              onClick={() => setShowSaveSnippet((v) => !v)}
              className="flex h-8 items-center gap-1 rounded-md border border-slate-700 bg-slate-900 px-2.5 text-xs text-slate-300 hover:bg-slate-800"
            >
              <BookmarkPlus className="h-3.5 w-3.5" />
              Save
            </button>

            <button
              type="button"
              onClick={() =>
                setRightDrawer((d) => (d === "snippets" ? "none" : "snippets"))
              }
              className={`flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs ${
                rightDrawer === "snippets"
                  ? "border-indigo-500 bg-indigo-500/15 text-indigo-200"
                  : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
              }`}
            >
              <BookmarkPlus className="h-3.5 w-3.5" />
              Snippets ({formatNumber(snippets.length)})
            </button>

            <button
              type="button"
              onClick={() =>
                setRightDrawer((d) => (d === "history" ? "none" : "history"))
              }
              className={`flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs ${
                rightDrawer === "history"
                  ? "border-indigo-500 bg-indigo-500/15 text-indigo-200"
                  : "border-slate-700 bg-slate-900 text-slate-300 hover:bg-slate-800"
              }`}
            >
              <History className="h-3.5 w-3.5" />
              History
            </button>
          </>
        }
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

        <Database className="h-4 w-4 text-slate-400" />
        <select
          value={selectedConnectionId}
          onChange={(e) => {
            setSelectedConnectionId(e.target.value);
            setSelectedDatabase(null);
            setTableFilter("");
          }}
          className="h-8 max-w-full min-w-0 truncate rounded-md border border-slate-700 bg-slate-900 px-2.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none sm:max-w-[240px]"
        >
          {connections.length === 0 && (
            <option value="">No connections configured</option>
          )}
          {connections.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name} ({c.engine})
            </option>
          ))}
        </select>

        {schema?.available_databases && schema.available_databases.length > 0 && (
          <select
            value={selectedDatabase ?? schema.database_name}
            onChange={(e) => setSelectedDatabase(e.target.value)}
            title="Active Database"
            className="h-8 max-w-full min-w-0 truncate rounded-md border border-slate-700 bg-slate-900 px-2.5 font-mono text-xs text-indigo-300 focus:border-indigo-500 focus:outline-none sm:max-w-[260px]"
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

        <label className="flex items-center gap-1.5 text-xs text-slate-400">
          <span>Limit:</span>
          <input
            type="number"
            min={1}
            max={50000}
            value={rowLimit}
            onChange={(e) =>
              setRowLimit(
                Math.max(1, Math.min(50000, Number(e.target.value) || 1000))
              )
            }
            className="h-8 w-20 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
          />
        </label>
        </PageHeader>
      </div>

      {/* Save Snippet Inline Bar */}
      {showSaveSnippet && (
        <div className="flex flex-wrap items-center gap-2 border-b border-slate-800 bg-slate-900/50 px-3 py-2 text-xs sm:px-4">
          <input
            value={snippetTitle}
            onChange={(e) => setSnippetTitle(e.target.value)}
            placeholder="Snippet title (e.g. Active Users Last 7d)..."
            className="h-7 w-full rounded border border-slate-700 bg-slate-950 px-2.5 text-slate-200 focus:border-indigo-500 focus:outline-none sm:w-72"
          />
          <button
            type="button"
            disabled={!snippetTitle.trim() || saveSnippetMutation.isPending}
            onClick={() =>
              saveSnippetMutation.mutate({
                connection_id: selectedConnectionId || null,
                title: snippetTitle,
                sql_text: activeTab.sql,
              })
            }
            className="h-7 rounded bg-emerald-600 px-3 font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            Save Snippet
          </button>
          <button
            type="button"
            onClick={() => setShowSaveSnippet(false)}
            className="h-7 rounded px-2 text-slate-400 hover:text-slate-200"
          >
            Cancel
          </button>
        </div>
      )}

      {/* Main Split Workspace */}
      <div className="relative flex min-h-0 flex-1 overflow-hidden">
        {/* Left Schema Quick Browser */}
        {showTablesSidebar && (
          <aside className="absolute inset-y-0 left-0 z-20 flex w-60 max-w-[85vw] shrink-0 flex-col border-r border-slate-800 bg-slate-950/95 backdrop-blur-xs lg:static lg:bg-slate-900/30">
            <div className="border-b border-slate-800 px-3 py-2">
              <div className="flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                <span>
                  Tables (
                  {schema?.namespaces.reduce((a, n) => a + n.tables.length, 0) ??
                    0}
                  )
                </span>
                {schema && (
                  <span className="truncate font-mono text-[10px] font-normal lowercase text-indigo-400">
                    {schema.database_name}
                  </span>
                )}
              </div>
              <input
                value={tableFilter}
                onChange={(e) => setTableFilter(e.target.value)}
                placeholder="Filter tables..."
                className="mt-1.5 h-7 w-full rounded border border-slate-800 bg-slate-950 px-2 text-xs text-slate-200 placeholder:text-slate-600 focus:border-indigo-500 focus:outline-none"
              />
            </div>
            <div className="flex-1 overflow-auto p-2 text-xs">
              {schemaLoading && (
                <div className="p-2 text-slate-400">Loading tables...</div>
              )}
              {schemaError && (
                <div className="rounded border border-rose-500/40 bg-rose-500/10 p-2 text-[11px] text-rose-200">
                  {schemaError instanceof Error
                    ? schemaError.message
                    : "Failed to load tables"}
                </div>
              )}
              {!schemaLoading &&
                !schemaError &&
                schema &&
                schema.namespaces.every((ns) => ns.tables.length === 0) && (
                  <div className="p-2 text-slate-500">
                    No tables found in{" "}
                    <span className="font-mono text-slate-300">
                      {schema.database_name}
                    </span>
                    .
                  </div>
                )}
              {schema?.namespaces.map((ns) => {
                const needle = tableFilter.trim().toLowerCase();
                const visibleTables = needle
                  ? ns.tables.filter((t) =>
                      t.name.toLowerCase().includes(needle)
                    )
                  : ns.tables;
                if (visibleTables.length === 0) return null;
                return (
                  <div key={ns.name} className="mb-3">
                    <div className="px-1.5 py-1 text-[10px] font-semibold uppercase tracking-wider text-slate-500">
                      {ns.name} ({formatNumber(visibleTables.length)})
                    </div>
                    {visibleTables.map((tbl) => {
                      const isActiveTable =
                        activeTab.editableTable?.table === tbl.name &&
                        (activeTab.editableTable.schema ?? null) ===
                          (tbl.schema || null);
                      return (
                        <button
                          key={`${ns.name}.${tbl.name}`}
                          type="button"
                          onClick={() => handleBrowseTable(tbl)}
                          title="Click to browse first 1,000 rows"
                          className={`flex w-full items-center justify-between rounded border px-2 py-1 text-left transition-colors ${
                            isActiveTable
                              ? "border-indigo-500/40 bg-indigo-600/20 font-medium text-white"
                              : "border-transparent text-slate-300 hover:bg-slate-800/70 hover:text-white"
                          }`}
                        >
                          <span className="flex items-center gap-1.5 truncate">
                            <Table2
                              className={`h-3.5 w-3.5 shrink-0 ${
                                isActiveTable
                                  ? "text-indigo-300"
                                  : "text-indigo-400"
                              }`}
                            />
                            <span className="truncate">{tbl.name}</span>
                          </span>
                          {tbl.primary_key && (
                            <span className="text-[10px] text-emerald-400">
                              PK
                            </span>
                          )}
                        </button>
                      );
                    })}
                  </div>
                );
              })}
              {!schemaLoading && !schemaError && !schema && (
                <div className="p-2 text-slate-500">
                  Select a connection to load tables.
                </div>
              )}
            </div>
          </aside>
        )}

        {/* Center Editor + Grid */}
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {/* Tab Strip */}
          <div className="flex items-center gap-1 overflow-x-auto border-b border-slate-800 bg-slate-900/40 px-2 pt-1.5">
            {tabs.map((tab) => {
              const isActive = tab.id === activeTab.id;
              return (
                <div
                  key={tab.id}
                  onClick={() => setActiveTabId(tab.id)}
                  className={`group flex cursor-pointer items-center gap-2 rounded-t-md border-x border-t px-3 py-1.5 text-xs ${
                    isActive
                      ? "border-slate-800 bg-slate-950 font-medium text-white"
                      : "border-transparent text-slate-400 hover:bg-slate-900 hover:text-slate-200"
                  }`}
                >
                  <span className="max-w-[140px] truncate">{tab.title}</span>
                  {tabs.length > 1 && (
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleCloseTab(tab.id);
                      }}
                      className="rounded p-0.5 text-slate-500 hover:bg-slate-800 hover:text-slate-200"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  )}
                </div>
              );
            })}
            <button
              type="button"
              onClick={handleAddTab}
              title="New SQL Tab"
              className="mb-1 rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
            >
              <Plus className="h-3.5 w-3.5" />
            </button>

            <button
              type="button"
              onClick={() => setEditorCollapsed((v) => !v)}
              title={editorCollapsed ? "Expand SQL editor" : "Collapse SQL editor"}
              aria-expanded={!editorCollapsed}
              className="mb-1 ml-auto flex shrink-0 items-center gap-1 rounded border border-slate-700/80 bg-slate-900 px-2 py-0.5 text-[11px] text-slate-300 hover:bg-slate-800 hover:text-white"
            >
              {editorCollapsed ? (
                <>
                  <ChevronDown className="h-3 w-3" />
                  <span>Show SQL</span>
                </>
              ) : (
                <>
                  <ChevronUp className="h-3 w-3" />
                  <span>Hide SQL</span>
                </>
              )}
            </button>
          </div>

          {/* Editor Pane */}
          {!editorCollapsed && (
            <div className="h-48 shrink-0 p-3 pb-1.5 sm:h-56">
              <SqlCodeEditor
                value={activeTab.sql}
                onChange={(sql) =>
                  updateActiveTab((t) => ({ ...t, sql, editableTable: null }))
                }
                onSelectionChange={(selectedText) =>
                  updateActiveTab((t) => ({ ...t, selectedText }))
                }
                onExecute={handleExecute}
                engine={activeConnection?.engine ?? "postgres"}
                schema={schema}
              />
            </div>
          )}

          {/* Error Banner */}
          {activeTab.error && (
            <div className="mx-3 mt-1.5 flex items-center justify-between rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
              <span>{activeTab.error}</span>
              <button
                type="button"
                onClick={() => updateActiveTab((t) => ({ ...t, error: null }))}
                className="text-rose-300 hover:text-white"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          )}

          {/* Data Grid Pane */}
          <div className="min-h-0 flex-1 p-3 pt-1.5">
            <DataGridPanel
              result={activeTab.result}
              isReadOnly={activeConnection?.is_read_only ?? false}
              editableTable={activeTab.editableTable}
              executedSql={activeTab.sql}
              isExporting={exportMutation.isPending}
              onExport={(format) => {
                if (!selectedConnectionId) return;
                exportMutation.mutate({
                  connection_id: selectedConnectionId,
                  sql: activeTab.sql,
                  format,
                  limit: 50_000,
                });
              }}
              onPreviewDml={(ops) => {
                if (!selectedConnectionId || !activeTab.editableTable) return;
                previewDmlMutation.mutate({
                  connection_id: selectedConnectionId,
                  schema: activeTab.editableTable.schema,
                  table: activeTab.editableTable.table,
                  operations: ops,
                });
              }}
            />
          </div>
        </div>

        {/* Right Drawer: Snippets or History */}
        {rightDrawer !== "none" && (
          <aside className="absolute inset-y-0 right-0 z-20 flex w-80 max-w-[90vw] shrink-0 flex-col border-l border-slate-800 bg-slate-950/95 backdrop-blur-xs lg:static lg:bg-slate-900/40">
            <div className="flex items-center justify-between border-b border-slate-800 px-3 py-2 text-xs font-semibold text-slate-200">
              <span>
                {rightDrawer === "snippets" ? "Saved Snippets" : "Query History"}
              </span>
              <button
                type="button"
                onClick={() => setRightDrawer("none")}
                className="rounded p-1 text-slate-400 hover:text-white"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>

            <div className="flex-1 space-y-2 overflow-auto p-3 text-xs">
              {rightDrawer === "snippets" &&
                (snippets.length === 0 ? (
                  <div className="text-slate-500">No saved snippets yet.</div>
                ) : (
                  snippets.map((s) => (
                    <div
                      key={s.id}
                      className="rounded-lg border border-slate-800 bg-slate-950 p-2.5"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <button
                          type="button"
                          onClick={() =>
                            updateActiveTab((t) => ({
                              ...t,
                              sql: s.sql_text,
                              title: s.title,
                            }))
                          }
                          className="truncate text-left font-semibold text-indigo-300 hover:underline"
                        >
                          {s.title}
                        </button>
                        <button
                          type="button"
                          onClick={() => deleteSnippetMutation.mutate(s.id)}
                          className="text-slate-500 hover:text-rose-400"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                      <pre className="mt-1.5 max-h-20 overflow-hidden font-mono text-[11px] text-slate-400">
                        {s.sql_text}
                      </pre>
                    </div>
                  ))
                ))}

              {rightDrawer === "history" &&
                (history.length === 0 ? (
                  <div className="text-slate-500">No query history yet.</div>
                ) : (
                  history.map((h) => (
                    <button
                      key={h.id}
                      type="button"
                      onClick={() =>
                        updateActiveTab((t) => ({ ...t, sql: h.sql_text }))
                      }
                      className="w-full rounded-lg border border-slate-800 bg-slate-950 p-2.5 text-left hover:border-slate-700"
                    >
                      <div className="flex items-center justify-between text-[11px]">
                        <span
                          className={
                            h.status === "success"
                              ? "text-emerald-400"
                              : "text-rose-400"
                          }
                        >
                          {h.status}
                        </span>
                        <span className="flex items-center gap-1 text-slate-500">
                          <Clock className="h-3 w-3" />
                          {formatDuration(h.duration_ms)}
                        </span>
                      </div>
                      <pre className="mt-1 max-h-16 overflow-hidden font-mono text-[11px] text-slate-300">
                        {h.sql_text}
                      </pre>
                    </button>
                  ))
                ))}
            </div>
          </aside>
        )}
      </div>

      {/* Modals */}
      <DestructiveConfirmModal
        open={pendingConfirm !== null}
        reasons={pendingConfirm?.reasons ?? []}
        sql={pendingConfirm?.sql ?? ""}
        isSubmitting={executeMutation.isPending}
        onCancel={() => setPendingConfirm(null)}
        onConfirm={() => {
          if (!pendingConfirm || !selectedConnectionId) return;
          executeMutation.mutate({
            connection_id: selectedConnectionId,
            sql: pendingConfirm.sql,
            limit: rowLimit,
            confirm_destructive: true,
            database_name: selectedDatabase ?? activeConnection?.database_name,
          });
        }}
      />

      <DmlPreviewModal
        open={pendingDml !== null}
        statements={pendingDml?.statements ?? []}
        isCommitting={commitDmlMutation.isPending}
        onCancel={() => setPendingDml(null)}
        onCommit={() => {
          if (!pendingDml || !selectedConnectionId) return;
          commitDmlMutation.mutate({
            connection_id: selectedConnectionId,
            database_name: selectedDatabase ?? activeConnection?.database_name,
            schema: pendingDml.editableTable.schema,
            table: pendingDml.editableTable.table,
            operations: pendingDml.ops,
            confirm_destructive: true,
          });
        }}
      />
    </div>
  );
}
