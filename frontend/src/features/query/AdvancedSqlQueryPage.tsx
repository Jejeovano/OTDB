import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Database,
  GitBranch,
  Link2,
  Lock,
  Play,
  Plus,
  RotateCcw,
  Table2,
  Trash2,
  X,
} from "lucide-react";
import { api, ApiError } from "../../lib/apiClient";
import { formatNumber } from "../../lib/formatNumber";
import type {
  EngineKind,
  NormalizedTable,
  QueryExecuteResponse,
} from "../../types/api";
import { DataGridPanel } from "./DataGridPanel";
import { DestructiveConfirmModal } from "./DestructiveConfirmModal";
import { SqlCodeEditor } from "./SqlCodeEditor";
import { PageHeader } from "../../components/layout/PageHeader";
import {
  buildAdvancedSql,
  findConnectedTables,
  getAllTables,
  removeTableAndPrune,
  tableKey,
  type AggregateFunc,
  type FkEdge,
  type JoinType,
  type QueryBlockSpec,
  type SetOperator,
} from "./fkQueryBuilder";

const AGGREGATE_OPTIONS: AggregateFunc[] = [
  "",
  "COUNT",
  "SUM",
  "AVG",
  "MIN",
  "MAX",
];

const SET_OPERATOR_OPTIONS: SetOperator[] = [
  "UNION",
  "UNION ALL",
  "INTERSECT",
  "EXCEPT",
];

function createEmptyBlock(index: number): QueryBlockSpec {
  return {
    id: `block-${Date.now()}-${index}`,
    label: `Query ${index + 1}`,
    setOperator: "UNION",
    nodes: [],
    distinct: false,
    whereClause: "",
    groupByClause: "",
    havingClause: "",
  };
}

function formatTableLabel(table: NormalizedTable): string {
  return table.schema && table.schema !== "main"
    ? `${table.schema}.${table.name}`
    : table.name;
}

function formatEdgeLabel(
  edge: FkEdge,
  aliasMap: Map<string, string>
): string {
  const fromAlias =
    aliasMap.get(tableKey(edge.fromTable.schema, edge.fromTable.name)) ?? "t1";
  const pairs = edge.fromColumns
    .map((col, idx) => `${fromAlias}.${col} = ${edge.toColumns[idx] ?? ""}`)
    .join(" AND ");
  return `${edge.fromTable.name} (${pairs}) [${edge.fkName}]`;
}

export function AdvancedSqlQueryPage() {
  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const [selectedConnectionId, setSelectedConnectionId] = useState<string>("");
  const [selectedDatabase, setSelectedDatabase] = useState<string | null>(null);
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

  const engine: EngineKind = activeConnection?.engine ?? "postgres";
  const allTables = useMemo(() => getAllTables(schema), [schema]);

  const [blocks, setBlocks] = useState<QueryBlockSpec[]>(() => [
    createEmptyBlock(0),
  ]);
  const [activeBlockIdx, setActiveBlockIdx] = useState<number>(0);
  const [expandedNodeId, setExpandedNodeId] = useState<string | null>(null);
  const [pendingJoinTableKey, setPendingJoinTableKey] = useState<string>("");
  const [orderByClause, setOrderByClause] = useState<string>("");
  const [rowLimit, setRowLimit] = useState<number>(1000);

  const [manualSql, setManualSql] = useState<string | null>(null);
  const [selectedText, setSelectedText] = useState<string>("");
  const [result, setResult] = useState<QueryExecuteResponse | null>(null);
  const [queryError, setQueryError] = useState<string | null>(null);

  const [destructiveConfirm, setDestructiveConfirm] = useState<{
    sql: string;
    reasons: string[];
  } | null>(null);

  const cardsContainerRef = useRef<HTMLDivElement | null>(null);

  // Collapse expanded table column list when clicking outside table cards
  useEffect(() => {
    const handleOutsideMouseDown = (event: MouseEvent) => {
      if (
        expandedNodeId !== null &&
        cardsContainerRef.current &&
        !cardsContainerRef.current.contains(event.target as Node)
      ) {
        setExpandedNodeId(null);
      }
    };
    document.addEventListener("mousedown", handleOutsideMouseDown);
    return () =>
      document.removeEventListener("mousedown", handleOutsideMouseDown);
  }, [expandedNodeId]);

  // Reset builder when connection or database changes
  useEffect(() => {
    setBlocks([createEmptyBlock(0)]);
    setActiveBlockIdx(0);
    setExpandedNodeId(null);
    setPendingJoinTableKey("");
    setOrderByClause("");
    setManualSql(null);
    setResult(null);
    setQueryError(null);
  }, [selectedConnectionId, selectedDatabase]);

  const activeBlock = blocks[activeBlockIdx] ?? blocks[0]!;
  const selectedNodes = activeBlock.nodes;

  const updateActiveBlock = useCallback(
    (updater: (block: QueryBlockSpec) => QueryBlockSpec) => {
      setBlocks((prev) =>
        prev.map((blk, idx) => (idx === activeBlockIdx ? updater(blk) : blk))
      );
      setManualSql(null);
    },
    [activeBlockIdx]
  );

  const connectedOptions = useMemo(
    () => findConnectedTables(schema, selectedNodes),
    [schema, selectedNodes]
  );

  useEffect(() => {
    if (connectedOptions.length === 0) {
      setPendingJoinTableKey("");
      return;
    }
    const stillValid = connectedOptions.some(
      (opt) => tableKey(opt.table.schema, opt.table.name) === pendingJoinTableKey
    );
    if (!stillValid) {
      const first = connectedOptions[0]!.table;
      setPendingJoinTableKey(tableKey(first.schema, first.name));
    }
  }, [connectedOptions, pendingJoinTableKey]);

  const generatedSql = useMemo(
    () =>
      buildAdvancedSql(engine, blocks, {
        orderByClause,
        limit: rowLimit,
      }),
    [engine, blocks, orderByClause, rowLimit]
  );

  const activeSql = manualSql ?? generatedSql;

  const aliasByTableKey = useMemo(() => {
    const map = new Map<string, string>();
    for (const node of selectedNodes) {
      map.set(tableKey(node.table.schema, node.table.name), node.alias);
    }
    return map;
  }, [selectedNodes]);

  const handleSelectBaseTable = (key: string) => {
    if (!key) {
      updateActiveBlock((blk) => ({ ...blk, nodes: [] }));
      setExpandedNodeId(null);
      return;
    }
    const found = allTables.find((t) => tableKey(t.schema, t.name) === key);
    if (!found) return;
    const newId = `node-${Date.now()}`;
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: [
        {
          id: newId,
          alias: "t1",
          table: found,
          selectedColumns: found.columns.map((c) => c.name),
          joinType: "INNER JOIN",
          edge: null,
        },
      ],
    }));
    setExpandedNodeId(newId);
  };

  const handleAddJoinedTable = () => {
    if (!pendingJoinTableKey) return;
    const option = connectedOptions.find(
      (opt) => tableKey(opt.table.schema, opt.table.name) === pendingJoinTableKey
    );
    if (!option || option.edges.length === 0) return;

    const nextAlias = `t${selectedNodes.length + 1}`;
    const newId = `node-${Date.now()}-${nextAlias}`;
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: [
        ...blk.nodes,
        {
          id: newId,
          alias: nextAlias,
          table: option.table,
          selectedColumns: option.table.columns.map((c) => c.name),
          joinType: "INNER JOIN",
          edge: option.edges[0]!,
        },
      ],
    }));
    setExpandedNodeId(newId);
  };

  const handleRemoveTable = (idx: number) => {
    const removedId = selectedNodes[idx]?.id;
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: removeTableAndPrune(blk.nodes, idx),
    }));
    if (removedId && expandedNodeId === removedId) {
      setExpandedNodeId(null);
    }
  };

  const handleToggleColumn = (nodeIdx: number, colName: string) => {
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: blk.nodes.map((node, idx) => {
        if (idx !== nodeIdx) return node;
        const exists = node.selectedColumns.includes(colName);
        return {
          ...node,
          selectedColumns: exists
            ? node.selectedColumns.filter((c) => c !== colName)
            : [...node.selectedColumns, colName],
        };
      }),
    }));
  };

  const handleSetAllColumns = (nodeIdx: number, selectAll: boolean) => {
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: blk.nodes.map((node, idx) =>
        idx === nodeIdx
          ? {
              ...node,
              selectedColumns: selectAll
                ? node.table.columns.map((c) => c.name)
                : [],
            }
          : node
      ),
    }));
  };

  const handleColumnConfigChange = (
    nodeIdx: number,
    colName: string,
    patch: { aggregate?: AggregateFunc; alias?: string }
  ) => {
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: blk.nodes.map((node, idx) => {
        if (idx !== nodeIdx) return node;
        const prevCfg = node.columnConfigs?.[colName] ?? {
          aggregate: "" as AggregateFunc,
          alias: "",
        };
        return {
          ...node,
          columnConfigs: {
            ...(node.columnConfigs ?? {}),
            [colName]: {
              aggregate: patch.aggregate ?? prevCfg.aggregate,
              alias: patch.alias ?? prevCfg.alias,
            },
          },
        };
      }),
    }));
  };

  const handleJoinTypeChange = (nodeIdx: number, joinType: JoinType) => {
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: blk.nodes.map((node, idx) =>
        idx === nodeIdx ? { ...node, joinType } : node
      ),
    }));
  };

  const handleEdgeChange = (nodeIdx: number, edgeId: string, edges: FkEdge[]) => {
    const chosen = edges.find((e) => e.id === edgeId);
    if (!chosen) return;
    updateActiveBlock((blk) => ({
      ...blk,
      nodes: blk.nodes.map((node, idx) =>
        idx === nodeIdx ? { ...node, edge: chosen } : node
      ),
    }));
  };

  const handleAddBlock = () => {
    setBlocks((prev) => {
      const next = [...prev, createEmptyBlock(prev.length)];
      setActiveBlockIdx(next.length - 1);
      return next;
    });
    setExpandedNodeId(null);
    setManualSql(null);
  };

  const handleRemoveBlock = (idx: number) => {
    if (blocks.length <= 1) return;
    setBlocks((prev) => {
      const next = prev
        .filter((_, i) => i !== idx)
        .map((b, i) => ({ ...b, label: `Query ${i + 1}` }));
      return next;
    });
    setActiveBlockIdx((prev) => Math.max(0, prev >= idx ? prev - 1 : prev));
    setExpandedNodeId(null);
    setManualSql(null);
  };

  const executeMutation = useMutation({
    mutationFn: (vars: { sql: string; confirmDestructive?: boolean }) =>
      api.executeQuery({
        connection_id: selectedConnectionId,
        sql: vars.sql,
        limit: rowLimit,
        confirm_destructive: vars.confirmDestructive,
        database_name: selectedDatabase,
      }),
    onSuccess: (res) => {
      setResult(res);
      setQueryError(null);
    },
    onError: (err, vars) => {
      if (err instanceof ApiError && err.code === "confirmation_required") {
        setDestructiveConfirm({
          sql: vars.sql,
          reasons:
            err.reasons.length > 0
              ? err.reasons
              : [err.message || "Destructive operation detected"],
        });
        return;
      }
      setQueryError(err instanceof Error ? err.message : String(err));
    },
  });

  const handleExecute = useCallback(
    (selectedOnly: boolean) => {
      if (!selectedConnectionId) return;
      const sqlToRun =
        selectedOnly && selectedText.trim() ? selectedText : activeSql;
      if (!sqlToRun.trim()) return;
      executeMutation.mutate({ sql: sqlToRun });
    },
    [selectedConnectionId, selectedText, activeSql, executeMutation]
  );

  const exportMutation = useMutation({
    mutationFn: (format: "csv" | "json") =>
      api.exportQuery({
        connection_id: selectedConnectionId,
        sql: activeSql,
        format,
      }),
    onSuccess: (blob, format) => {
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `otdb_advanced_export.${format}`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
    },
    onError: (err) => {
      setQueryError(err instanceof Error ? err.message : "Export failed");
    },
  });

  const getAvailableEdgesForNode = (nodeIdx: number): FkEdge[] => {
    if (!schema || nodeIdx <= 0) return [];
    const targetNode = selectedNodes[nodeIdx];
    if (!targetNode) return [];
    const preceding = selectedNodes.slice(0, nodeIdx);
    const options = findConnectedTables(schema, preceding);
    const match = options.find(
      (o) =>
        tableKey(o.table.schema, o.table.name) ===
        tableKey(targetNode.table.schema, targetNode.table.name)
    );
    return match?.edges ?? (targetNode.edge ? [targetNode.edge] : []);
  };

  return (
    <div className="flex h-full flex-col bg-slate-950 text-slate-100">
      {/* Mobile & Tablet Workspace Header (< lg) */}
      <header className="shrink-0 space-y-2 border-b border-slate-800 bg-slate-900/70 px-3 py-2.5 sm:px-4 lg:hidden">
        {/* Row 1: Title | Tables */}
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-300 ring-1 ring-inset ring-indigo-500/30">
            <GitBranch className="h-4 w-4" />
          </div>
          <h1 className="truncate text-sm font-semibold text-white">
            Advanced SQL Query
          </h1>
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

        {/* Row 2 (Mobile: Connection + Database, Tablet: Connection + Database + Limit + Run) */}
        <div className="flex flex-wrap items-center gap-2 md:flex-nowrap">
          <div className="flex w-full items-center gap-2 md:w-auto md:min-w-0 md:flex-1">
            <Database className="h-4 w-4 shrink-0 text-slate-400" />
            <select
              value={selectedConnectionId}
              onChange={(e) => {
                setSelectedConnectionId(e.target.value);
                setSelectedDatabase(null);
              }}
              aria-label="Connection"
              className="h-8 min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none sm:px-2.5"
            >
              {connections.length === 0 && (
                <option value="">No connections</option>
              )}
              {connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine})
                </option>
              ))}
            </select>

            {schema && schema.available_databases.length > 1 && (
              <select
                value={selectedDatabase ?? schema.database_name}
                onChange={(e) => setSelectedDatabase(e.target.value)}
                aria-label="Database"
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

          <div className="flex w-full items-center justify-between gap-2 md:w-auto md:shrink-0">
            <label className="flex items-center gap-1.5 text-xs text-slate-400">
              <span>Limit:</span>
              <input
                type="number"
                min={1}
                max={50000}
                value={rowLimit}
                onChange={(e) => {
                  setRowLimit(Math.max(1, Number(e.target.value) || 1000));
                  setManualSql(null);
                }}
                className="h-8 w-20 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
              />
            </label>

            <button
              type="button"
              onClick={() => handleExecute(false)}
              disabled={
                !selectedConnectionId ||
                !activeSql.trim() ||
                executeMutation.isPending
              }
              className="flex h-8 shrink-0 items-center gap-1.5 rounded-md bg-indigo-600 px-3 text-xs font-semibold text-white shadow-sm hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {executeMutation.isPending ? "Running..." : "Run Query"}
            </button>
          </div>
        </div>
      </header>

      {/* Desktop Top Toolbar */}
      <div className="hidden lg:block">
        <PageHeader
          title="Advanced SQL Query"
          icon={GitBranch}
          actions={
            <>
              <label className="flex items-center gap-1.5 text-xs text-slate-400">
                Limit
                <input
                  type="number"
                  min={1}
                  max={50000}
                  value={rowLimit}
                  onChange={(e) => {
                    setRowLimit(Math.max(1, Number(e.target.value) || 1000));
                    setManualSql(null);
                  }}
                  className="h-8 w-20 rounded-md border border-slate-700 bg-slate-900 px-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
                />
              </label>

              <button
                type="button"
                onClick={() => handleExecute(false)}
                disabled={
                  !selectedConnectionId ||
                  !activeSql.trim() ||
                  executeMutation.isPending
                }
                className="flex h-8 items-center gap-1.5 rounded-md bg-indigo-600 px-3 text-xs font-semibold text-white shadow-sm hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                {executeMutation.isPending ? "Running..." : "Run Query"}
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

          <div className="flex items-center gap-2">
            <Database className="h-4 w-4 shrink-0 text-slate-400" />
            <select
              value={selectedConnectionId}
              onChange={(e) => {
                setSelectedConnectionId(e.target.value);
                setSelectedDatabase(null);
              }}
              aria-label="Connection"
              className="h-8 rounded-md border border-slate-700 bg-slate-900 px-2.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
              {connections.length === 0 && (
                <option value="">No connections</option>
              )}
              {connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine})
                </option>
              ))}
            </select>
          </div>

          {schema && schema.available_databases.length > 1 && (
            <select
              value={selectedDatabase ?? schema.database_name}
              onChange={(e) => setSelectedDatabase(e.target.value)}
              aria-label="Database"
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

      {/* Main Split Workspace */}
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto lg:flex-row lg:overflow-hidden">
        {/* Left: FK-Guided Multi-Table Builder */}
        {showTablesSidebar && (
          <aside className="flex max-h-[50vh] w-full shrink-0 flex-col border-b border-slate-800 bg-slate-900/40 lg:max-h-none lg:w-[420px] lg:border-b-0 lg:border-r">
          <div className="border-b border-slate-800 px-4 py-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                FK-Guided Table Builder
              </h2>
              <button
                type="button"
                onClick={handleAddBlock}
                title="Experimental: UNION query blocks have not been fully tested yet"
                className="inline-flex items-center gap-1 rounded border border-amber-500/40 bg-amber-500/10 px-2 py-0.5 text-[11px] font-medium text-amber-200 hover:bg-amber-500/20"
              >
                <Plus className="h-3 w-3" />
                Add UNION
                <span className="ml-0.5 inline-flex items-center gap-0.5 rounded bg-amber-500/20 px-1 py-px text-[9px] font-semibold uppercase tracking-wide text-amber-300">
                  <AlertTriangle className="h-2.5 w-2.5" />
                  Untested
                </span>
              </button>
            </div>
            <p className="mt-0.5 text-[11px] text-slate-400">
              Click a table card to expand its columns; click another table or
              outside to collapse.
            </p>

            {/* Query Block Tabs (Query 1, UNION Query 2, ...) */}
            {blocks.length > 1 && (
              <div className="mt-2.5 space-y-2">
                <div
                  role="alert"
                  className="flex items-start gap-2 rounded-md border border-amber-500/35 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-200"
                >
                  <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />
                  <span>
                    <strong>Experimental:</strong> UNION / set-operation query
                    blocks are not tested yet. Review the generated SQL before
                    running.
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                {blocks.map((blk, idx) => {
                  const isActive = idx === activeBlockIdx;
                  return (
                    <div
                      key={blk.id}
                      className={`inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium transition-colors ${
                        isActive
                          ? "border-indigo-500/50 bg-indigo-600/20 text-indigo-200"
                          : "border-slate-700 bg-slate-900 text-slate-400 hover:text-slate-200"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => {
                          setActiveBlockIdx(idx);
                          setExpandedNodeId(null);
                        }}
                      >
                        {idx > 0 ? `${blk.setOperator} · ` : ""}
                        {blk.label}
                      </button>
                      {blocks.length > 1 && (
                        <button
                          type="button"
                          onClick={() => handleRemoveBlock(idx)}
                          title="Remove query block"
                          className="ml-0.5 rounded p-0.5 text-slate-400 hover:bg-slate-800 hover:text-rose-400"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                  );
                })}
                </div>
              </div>
            )}
          </div>

          <div className="flex-1 space-y-4 overflow-y-auto p-4">
            {schemaLoading && (
              <div className="text-xs text-slate-400">Loading schema...</div>
            )}
            {schemaError && (
              <div className="rounded-md border border-rose-500/30 bg-rose-500/10 p-2.5 text-xs text-rose-300">
                Failed to load schema:{" "}
                {schemaError instanceof Error
                  ? schemaError.message
                  : String(schemaError)}
              </div>
            )}

            {/* Set Operator & DISTINCT row for active block */}
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-slate-800 bg-slate-900/60 px-3 py-2">
              <label className="flex items-center gap-2 text-xs text-slate-200">
                <input
                  type="checkbox"
                  checked={activeBlock.distinct}
                  onChange={(e) =>
                    updateActiveBlock((blk) => ({
                      ...blk,
                      distinct: e.target.checked,
                    }))
                  }
                  className="rounded border-slate-600 bg-slate-950 text-indigo-500 focus:ring-0"
                />
                SELECT DISTINCT
              </label>

              {activeBlockIdx > 0 && (
                <label className="flex items-center gap-1.5 text-[11px] text-slate-400">
                  Combine with
                  <select
                    value={activeBlock.setOperator}
                    onChange={(e) =>
                      updateActiveBlock((blk) => ({
                        ...blk,
                        setOperator: e.target.value as SetOperator,
                      }))
                    }
                    className="rounded border border-slate-700 bg-slate-950 px-2 py-0.5 text-[11px] text-slate-100 focus:border-indigo-500 focus:outline-none"
                  >
                    {SET_OPERATOR_OPTIONS.map((op) => (
                      <option key={op} value={op}>
                        {op}
                      </option>
                    ))}
                  </select>
                </label>
              )}
            </div>

            {/* Step 1: Base Table */}
            <div className="space-y-1.5">
              <label className="block text-xs font-medium text-slate-300">
                1. Base Table (t1)
              </label>
              <select
                value={
                  selectedNodes[0]
                    ? tableKey(
                        selectedNodes[0].table.schema,
                        selectedNodes[0].table.name
                      )
                    : ""
                }
                onChange={(e) => handleSelectBaseTable(e.target.value)}
                disabled={allTables.length === 0}
                className="w-full rounded-md border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
              >
                <option value="">-- Select base table --</option>
                {allTables.map((t) => {
                  const key = tableKey(t.schema, t.name);
                  return (
                    <option key={key} value={key}>
                      {formatTableLabel(t)}
                    </option>
                  );
                })}
              </select>
            </div>

            {/* Selected Table Cards (Accordion: click to expand, click another or outside to collapse) */}
            <div ref={cardsContainerRef} className="space-y-3">
              {selectedNodes.map((node, idx) => {
                const edgesForNode =
                  idx > 0 ? getAvailableEdgesForNode(idx) : [];
                const isExpanded = expandedNodeId === node.id;

                return (
                  <div
                    key={node.id}
                    onClick={() => setExpandedNodeId(node.id)}
                    className={`cursor-pointer rounded-lg border p-3 transition-colors ${
                      isExpanded
                        ? "border-indigo-500/50 bg-slate-900"
                        : "border-slate-800 bg-slate-900/70 hover:border-slate-700"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex min-w-0 items-center gap-2">
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            setExpandedNodeId(isExpanded ? null : node.id);
                          }}
                          aria-label={
                            isExpanded ? "Collapse columns" : "Expand columns"
                          }
                          className="rounded p-0.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
                        >
                          {isExpanded ? (
                            <ChevronDown className="h-3.5 w-3.5" />
                          ) : (
                            <ChevronRight className="h-3.5 w-3.5" />
                          )}
                        </button>
                        <span className="rounded bg-indigo-500/20 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-indigo-300">
                          {node.alias}
                        </span>
                        <span className="truncate text-xs font-semibold text-slate-100">
                          {formatTableLabel(node.table)}
                        </span>
                      </div>

                      <div className="flex items-center gap-1.5">
                        <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-300">
                          {formatNumber(node.selectedColumns.length)}/
                          {formatNumber(node.table.columns.length)} cols
                        </span>
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            handleRemoveTable(idx);
                          }}
                          title={
                            idx === 0
                              ? "Clear all tables"
                              : "Remove table and dependent joins"
                          }
                          className="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-rose-400"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>

                    {/* Join Controls for Table 2+ */}
                    {idx > 0 && node.edge && (
                      <div
                        onClick={(e) => e.stopPropagation()}
                        className="mt-2.5 space-y-2 border-t border-slate-800 pt-2.5"
                      >
                        <div className="grid grid-cols-2 gap-2">
                          <div>
                            <label className="mb-1 block text-[10px] uppercase tracking-wider text-slate-400">
                              Join Type
                            </label>
                            <select
                              value={node.joinType}
                              onChange={(e) =>
                                handleJoinTypeChange(
                                  idx,
                                  e.target.value as JoinType
                                )
                              }
                              className="w-full rounded border border-slate-700 bg-slate-950 px-2 py-1 text-[11px] text-slate-100 focus:border-indigo-500 focus:outline-none"
                            >
                              <option value="INNER JOIN">INNER JOIN</option>
                              <option value="LEFT JOIN">LEFT JOIN</option>
                              <option value="RIGHT JOIN">RIGHT JOIN</option>
                            </select>
                          </div>
                          <div>
                            <label className="mb-1 block text-[10px] uppercase tracking-wider text-slate-400">
                              FK Link
                            </label>
                            <select
                              value={node.edge.id}
                              onChange={(e) =>
                                handleEdgeChange(
                                  idx,
                                  e.target.value,
                                  edgesForNode
                                )
                              }
                              className="w-full rounded border border-slate-700 bg-slate-950 px-2 py-1 text-[11px] text-slate-100 focus:border-indigo-500 focus:outline-none"
                            >
                              {edgesForNode.map((edge) => (
                                <option key={edge.id} value={edge.id}>
                                  {formatEdgeLabel(edge, aliasByTableKey)}
                                </option>
                              ))}
                            </select>
                          </div>
                        </div>
                      </div>
                    )}

                    {/* Collapsible Column Selector + Aggregates */}
                    {isExpanded && (
                      <div
                        onClick={(e) => e.stopPropagation()}
                        className="mt-2.5 cursor-default border-t border-slate-800 pt-2"
                      >
                        <div className="mb-1.5 flex items-center justify-between text-[11px]">
                          <span className="text-slate-400">
                            Columns & Aggregates
                          </span>
                          <div className="flex gap-2">
                            <button
                              type="button"
                              onClick={() => handleSetAllColumns(idx, true)}
                              className="text-indigo-400 hover:underline"
                            >
                              All
                            </button>
                            <button
                              type="button"
                              onClick={() => handleSetAllColumns(idx, false)}
                              className="text-slate-400 hover:underline"
                            >
                              None
                            </button>
                          </div>
                        </div>
                        <div className="max-h-48 space-y-1 overflow-y-auto pr-1">
                          {node.table.columns.map((col) => {
                            const checked = node.selectedColumns.includes(
                              col.name
                            );
                            const cfg = node.columnConfigs?.[col.name];
                            return (
                              <div
                                key={col.name}
                                className="flex items-center justify-between gap-1.5 rounded px-1.5 py-1 text-[11px] hover:bg-slate-800/60"
                              >
                                <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5">
                                  <input
                                    type="checkbox"
                                    checked={checked}
                                    onChange={() =>
                                      handleToggleColumn(idx, col.name)
                                    }
                                    className="rounded border-slate-600 bg-slate-950 text-indigo-500 focus:ring-0"
                                  />
                                  <span className="truncate text-slate-200">
                                    {col.name}
                                  </span>
                                </label>

                                {checked ? (
                                  <div className="flex shrink-0 items-center gap-1">
                                    <select
                                      value={cfg?.aggregate ?? ""}
                                      onChange={(e) =>
                                        handleColumnConfigChange(
                                          idx,
                                          col.name,
                                          {
                                            aggregate: e.target
                                              .value as AggregateFunc,
                                          }
                                        )
                                      }
                                      aria-label={`Aggregate for ${col.name}`}
                                      className="rounded border border-slate-700 bg-slate-950 px-1 py-0.5 text-[10px] text-slate-200 focus:border-indigo-500 focus:outline-none"
                                    >
                                      {AGGREGATE_OPTIONS.map((fn) => (
                                        <option key={fn} value={fn}>
                                          {fn || "Fn"}
                                        </option>
                                      ))}
                                    </select>
                                    <input
                                      type="text"
                                      value={cfg?.alias ?? ""}
                                      onChange={(e) =>
                                        handleColumnConfigChange(
                                          idx,
                                          col.name,
                                          { alias: e.target.value }
                                        )
                                      }
                                      placeholder="AS"
                                      className="w-14 rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[10px] text-slate-200 placeholder:text-slate-600 focus:border-indigo-500 focus:outline-none"
                                    />
                                  </div>
                                ) : (
                                  <span className="shrink-0 font-mono text-[10px] text-slate-500">
                                    {col.native_type}
                                  </span>
                                )}
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>

            {/* Step 2+: Add FK-Connected Table */}
            {selectedNodes.length > 0 && (
              <div className="space-y-2 rounded-lg border border-dashed border-slate-700 bg-slate-900/30 p-3">
                <div className="flex items-center gap-1.5 text-xs font-medium text-slate-300">
                  <Link2 className="h-3.5 w-3.5 text-indigo-400" />
                  Add Joined Table (FK Connected Only)
                </div>

                {connectedOptions.length > 0 ? (
                  <div className="flex gap-2">
                    <select
                      value={pendingJoinTableKey}
                      onChange={(e) => setPendingJoinTableKey(e.target.value)}
                      aria-label="FK-connected table"
                      className="min-w-0 flex-1 rounded-md border border-slate-700 bg-slate-900 px-2 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
                    >
                      {connectedOptions.map((opt) => {
                        const key = tableKey(opt.table.schema, opt.table.name);
                        return (
                          <option key={key} value={key}>
                            {formatTableLabel(opt.table)} ({formatNumber(opt.edges.length)} FK
                            {opt.edges.length > 1 ? "s" : ""})
                          </option>
                        );
                      })}
                    </select>
                    <button
                      type="button"
                      onClick={handleAddJoinedTable}
                      className="inline-flex shrink-0 items-center gap-1 rounded-md bg-indigo-600 px-2.5 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
                    >
                      <Plus className="h-3.5 w-3.5" />
                      Join
                    </button>
                  </div>
                ) : (
                  <p className="text-[11px] text-slate-400">
                    No remaining tables have a foreign key connection to the
                    selected tables.
                  </p>
                )}
              </div>
            )}

            {/* Block & Global Clauses: WHERE, GROUP BY, HAVING, ORDER BY */}
            {selectedNodes.length > 0 && (
              <div className="space-y-2.5 border-t border-slate-800 pt-3">
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-300">
                    WHERE (optional)
                  </label>
                  <input
                    type="text"
                    value={activeBlock.whereClause}
                    onChange={(e) =>
                      updateActiveBlock((blk) => ({
                        ...blk,
                        whereClause: e.target.value,
                      }))
                    }
                    placeholder="e.g. t1.is_active = true"
                    className="w-full rounded-md border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-300">
                    GROUP BY (optional)
                  </label>
                  <input
                    type="text"
                    value={activeBlock.groupByClause}
                    onChange={(e) =>
                      updateActiveBlock((blk) => ({
                        ...blk,
                        groupByClause: e.target.value,
                      }))
                    }
                    placeholder="e.g. t1.id, t1.name"
                    className="w-full rounded-md border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-300">
                    HAVING (optional)
                  </label>
                  <input
                    type="text"
                    value={activeBlock.havingClause}
                    onChange={(e) =>
                      updateActiveBlock((blk) => ({
                        ...blk,
                        havingClause: e.target.value,
                      }))
                    }
                    placeholder="e.g. COUNT(t2.id) > 1"
                    className="w-full rounded-md border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-300">
                    ORDER BY (global, optional)
                  </label>
                  <input
                    type="text"
                    value={orderByClause}
                    onChange={(e) => {
                      setOrderByClause(e.target.value);
                      setManualSql(null);
                    }}
                    placeholder="e.g. 1 DESC"
                    className="w-full rounded-md border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
              </div>
            )}
          </div>
        </aside>
        )}

        {/* Right: SQL Preview + Data Grid */}
        <section className="flex min-h-[420px] min-w-0 flex-1 flex-col overflow-hidden lg:min-h-0">
          <div className="flex items-center justify-between border-b border-slate-800 bg-slate-900/40 px-4 py-1.5 text-xs">
            <div className="flex items-center gap-2 text-slate-400">
              <span>Generated SQL</span>
              {manualSql !== null ? (
                <span className="rounded bg-amber-500/10 px-1.5 py-0.5 text-[10px] text-amber-300 ring-1 ring-inset ring-amber-500/30">
                  Edited manually
                </span>
              ) : (
                <span className="rounded bg-emerald-500/10 px-1.5 py-0.5 text-[10px] text-emerald-300 ring-1 ring-inset ring-emerald-500/30">
                  Synced with builder
                </span>
              )}
            </div>
            {manualSql !== null && (
              <button
                type="button"
                onClick={() => setManualSql(null)}
                className="inline-flex items-center gap-1 text-[11px] text-indigo-400 hover:text-indigo-300"
              >
                <RotateCcw className="h-3 w-3" />
                Reset to Builder SQL
              </button>
            )}
          </div>

          <div className="h-56 shrink-0 border-b border-slate-800 p-3">
            <SqlCodeEditor
              value={activeSql}
              onChange={(val) => setManualSql(val)}
              onSelectionChange={setSelectedText}
              onExecute={handleExecute}
              engine={engine}
              schema={schema}
            />
          </div>

          {queryError && (
            <div className="mx-3 mt-3 rounded-md border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
              {queryError}
            </div>
          )}

          <div className="min-h-0 flex-1 overflow-hidden p-3">
            <DataGridPanel
              result={result}
              isReadOnly={true}
              editableTable={null}
              executedSql="SELECT"
              onExport={(fmt) => exportMutation.mutate(fmt)}
              onPreviewDml={() => {}}
              isExporting={exportMutation.isPending}
            />
          </div>
        </section>
      </div>

      <DestructiveConfirmModal
        open={destructiveConfirm !== null}
        sql={destructiveConfirm?.sql ?? ""}
        reasons={destructiveConfirm?.reasons ?? []}
        isSubmitting={executeMutation.isPending}
        onCancel={() => setDestructiveConfirm(null)}
        onConfirm={() => {
          if (!destructiveConfirm) return;
          const sql = destructiveConfirm.sql;
          setDestructiveConfirm(null);
          executeMutation.mutate({ sql, confirmDestructive: true });
        }}
      />
    </div>
  );
}
