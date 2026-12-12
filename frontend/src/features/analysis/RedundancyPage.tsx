import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  CheckCircle2,
  Play,
  ScanSearch,
  Search,
  Wrench,
} from "lucide-react";
import { PageHeader } from "../../components/layout/PageHeader";
import { api } from "../../lib/apiClient";
import { formatBytes } from "../../lib/formatNumber";
import type { AnalysisFinding, AnalysisReport, ConnectionPublic } from "../../types/api";
import { OptimizationActionsModal } from "./OptimizationActionsModal";

const CATEGORY_LABELS: Record<string, string> = {
  all: "All Categories",
  duplicate_index: "Duplicate Indexes",
  prefix_index: "Prefix-Covered Indexes",
  unused_index: "Unused Indexes",
  missing_fk_index: "Missing FK Indexes",
  keyless_table: "Keyless Tables",
  schema_redundancy: "Schema Redundancy",
  data_redundancy: "Data Redundancy",
  denormalized_fk_value: "Denormalized FK Values",
  bloat: "Storage Bloat",
  stale_stats: "Stale Statistics",
};

export function RedundancyPage() {
  const { data: connections = [] } = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const [selectedConnId, setSelectedConnId] = useState<string>("");
  const [selectedDatabase, setSelectedDatabase] = useState<string>("");
  const [severityFilter, setSeverityFilter] = useState<string>("all");
  const [categoryFilter, setCategoryFilter] = useState<string>("all");
  const [searchQuery, setSearchQuery] = useState<string>("");
  const [sortKey, setSortKey] = useState<
    "severity" | "category" | "table" | "title" | "savings"
  >("severity");
  const [sortDir, setSortDir] = useState<"asc" | "desc">("asc");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<AnalysisReport | null>(null);
  const [selectedFinding, setSelectedFinding] = useState<AnalysisFinding | null>(null);

  useEffect(() => {
    if (!selectedConnId && connections.length > 0 && connections[0]) {
      setSelectedConnId(connections[0].id);
    }
  }, [connections, selectedConnId]);

  const selectedConn: ConnectionPublic | undefined = connections.find(
    (c) => c.id === selectedConnId
  );

  const schemaQuery = useQuery({
    queryKey: ["schema", selectedConnId],
    queryFn: () => api.getSchema(selectedConnId),
    enabled: Boolean(selectedConnId),
  });

  const availableDatabases = schemaQuery.data?.available_databases ?? [];

  useEffect(() => {
    if (!schemaQuery.data) return;
    const defaultDb =
      schemaQuery.data.database_name || schemaQuery.data.available_databases[0] || "";
    if (!selectedDatabase && defaultDb) {
      setSelectedDatabase(defaultDb);
    }
  }, [schemaQuery.data, selectedDatabase]);

  // Load latest saved report matching the selected connection & database
  useEffect(() => {
    if (!selectedConnId) return;
    let cancelled = false;
    api
      .listAnalysisReports(selectedConnId, 25)
      .then((list) => {
        if (cancelled) return null;
        const match = selectedDatabase
          ? list.find((item) => item.database_name === selectedDatabase)
          : list[0];
        if (match) {
          return api.getAnalysisReport(selectedConnId, match.id);
        }
        return null;
      })
      .then((loaded) => {
        if (!cancelled) setReport(loaded);
      })
      .catch(() => {
        if (!cancelled) setReport(null);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedConnId, selectedDatabase]);

  const handleRunScan = async () => {
    if (!selectedConnId) return;
    setRunning(true);
    setError(null);
    try {
      const res = await api.analyzeConnection(selectedConnId, {
        database_name: selectedDatabase || undefined,
        include_sample_data_check: true,
      });
      setReport(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Redundancy scan failed");
    } finally {
      setRunning(false);
    }
  };

  const filteredFindings = useMemo(() => {
    if (!report) return [];
    const q = searchQuery.trim().toLowerCase();
    const severityRank: Record<string, number> = {
      critical: 0,
      warning: 1,
      info: 2,
    };

    const filtered = report.findings.filter((f) => {
      if (severityFilter !== "all" && f.severity !== severityFilter) return false;
      if (categoryFilter !== "all" && f.category !== categoryFilter) return false;
      if (q) {
        const hay = `${f.table} ${f.schema} ${f.object_name ?? ""} ${f.title} ${f.description} ${f.recommendation}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    return [...filtered].sort((a, b) => {
      let cmp = 0;
      switch (sortKey) {
        case "severity":
          cmp = (severityRank[a.severity] ?? 9) - (severityRank[b.severity] ?? 9);
          break;
        case "category":
          cmp = a.category.localeCompare(b.category);
          break;
        case "table":
          cmp = `${a.schema}.${a.table}`.localeCompare(`${b.schema}.${b.table}`);
          break;
        case "title":
          cmp = a.title.localeCompare(b.title);
          break;
        case "savings":
          cmp = (a.estimated_savings_bytes ?? -1) - (b.estimated_savings_bytes ?? -1);
          break;
      }
      return sortDir === "asc" ? cmp : -cmp;
    });
  }, [report, severityFilter, categoryFilter, searchQuery, sortKey, sortDir]);

  const toggleSort = (key: typeof sortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(key);
      setSortDir(key === "savings" ? "desc" : "asc");
    }
  };

  const renderSortIcon = (key: typeof sortKey) => {
    if (sortKey !== key) return <ArrowUpDown className="h-3 w-3 text-slate-500" />;
    return sortDir === "asc" ? (
      <ArrowUp className="h-3 w-3 text-indigo-400" />
    ) : (
      <ArrowDown className="h-3 w-3 text-indigo-400" />
    );
  };

  const severityBadge = (sev: string) => {
    if (sev === "critical") return "border-rose-500/40 bg-rose-500/10 text-rose-300";
    if (sev === "warning") return "border-amber-500/40 bg-amber-500/10 text-amber-300";
    return "border-sky-500/40 bg-sky-500/10 text-sky-300";
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={ScanSearch}
        title="Index, Schema & Data Redundancy Check"
        subtitle="Detect duplicate/prefix/unused indexes, missing foreign key indexes, keyless tables, and sampled duplicate rows"
        actions={
          <>
            <select
              value={selectedConnId}
              onChange={(e) => {
                setSelectedConnId(e.target.value);
                setSelectedDatabase("");
                setReport(null);
              }}
              className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
              {connections.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name} ({c.engine})
                </option>
              ))}
            </select>

            <select
              value={selectedDatabase}
              onChange={(e) => {
                setSelectedDatabase(e.target.value);
                setReport(null);
              }}
              disabled={!selectedConnId || schemaQuery.isLoading}
              aria-label="Target database"
              className="min-w-[160px] rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none disabled:opacity-50"
            >
              {schemaQuery.isLoading ? (
                <option value="">Loading databases...</option>
              ) : availableDatabases.length > 0 ? (
                availableDatabases.map((db) => (
                  <option key={db} value={db}>
                    {db}
                  </option>
                ))
              ) : schemaQuery.data?.database_name ? (
                <option value={schemaQuery.data.database_name}>
                  {schemaQuery.data.database_name}
                </option>
              ) : (
                <option value="">Select database</option>
              )}
            </select>

            <button
              type="button"
              disabled={!selectedConnId || running}
              onClick={handleRunScan}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {running ? "Scanning..." : "Run Redundancy Scan"}
            </button>
          </>
        }
      />

      <div className="flex-1 overflow-y-auto p-4 md:p-6">

      {error && (
        <div className="mb-4 flex items-center gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
          <AlertTriangle className="h-4 w-4 shrink-0 text-rose-400" />
          <span>{error}</span>
        </div>
      )}

      {/* Filter Bar */}
      <div className="mb-4 flex flex-wrap items-center gap-2.5">
        <div className="relative min-w-[220px] flex-1 sm:max-w-xs">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Filter table, column, or finding..."
            className="w-full rounded-lg border border-slate-700 bg-slate-900 py-1.5 pr-3 pl-8 text-xs text-slate-100 placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
          />
        </div>

        <select
          value={severityFilter}
          onChange={(e) => setSeverityFilter(e.target.value)}
          className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200"
        >
          <option value="all">All Severities</option>
          <option value="critical">Critical</option>
          <option value="warning">Warning</option>
          <option value="info">Info</option>
        </select>

        <select
          value={categoryFilter}
          onChange={(e) => setCategoryFilter(e.target.value)}
          className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200"
        >
          {Object.entries(CATEGORY_LABELS).map(([k, label]) => (
            <option key={k} value={k}>
              {label}
            </option>
          ))}
        </select>

        {report && (
          <span className="ml-auto text-xs text-slate-400">
            Showing {filteredFindings.length} of {report.findings.length}{" "}
            {report.findings.length === 1 ? "finding" : "findings"}
          </span>
        )}
      </div>

      {!report ? (
        <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-800 bg-slate-900/30 py-12 text-center">
          <ScanSearch className="h-8 w-8 text-slate-600" />
          <p className="mt-2 text-sm font-medium text-slate-300">
            Click &ldquo;Run Redundancy Scan&rdquo; to inspect indexes &amp; schema
          </p>
        </div>
      ) : filteredFindings.length === 0 ? (
        <div className="flex flex-col items-center justify-center rounded-xl border border-emerald-500/20 bg-emerald-500/5 py-10 text-center">
          <CheckCircle2 className="h-8 w-8 text-emerald-400" />
          <p className="mt-2 text-sm font-medium text-emerald-200">
            No redundancy issues match the selected filters
          </p>
        </div>
      ) : (
        <div className="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/50">
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="border-b border-slate-800 bg-slate-950/60 text-[11px] uppercase text-slate-400">
                <tr>
                  <th className="px-3 py-2.5">
                    <button
                      type="button"
                      onClick={() => toggleSort("severity")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Severity {renderSortIcon("severity")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5">
                    <button
                      type="button"
                      onClick={() => toggleSort("category")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Category {renderSortIcon("category")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5">
                    <button
                      type="button"
                      onClick={() => toggleSort("table")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Table / Object {renderSortIcon("table")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5">
                    <button
                      type="button"
                      onClick={() => toggleSort("title")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Finding &amp; Recommendation {renderSortIcon("title")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">
                    <button
                      type="button"
                      onClick={() => toggleSort("savings")}
                      className="inline-flex items-center gap-1 hover:text-white"
                    >
                      Est. Savings {renderSortIcon("savings")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">Action</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-800/70">
                {filteredFindings.map((f) => (
                  <tr key={f.id} className="align-top hover:bg-slate-800/30">
                    <td className="px-3 py-2.5 whitespace-nowrap">
                      <span
                        className={`inline-block rounded-full border px-2 py-0.5 text-[10px] font-semibold uppercase ${severityBadge(
                          f.severity
                        )}`}
                      >
                        {f.severity}
                      </span>
                    </td>
                    <td className="px-3 py-2.5 whitespace-nowrap">
                      <span className="inline-block rounded-full border border-slate-700 bg-slate-800 px-2 py-0.5 text-[10px] font-medium text-slate-300">
                        {CATEGORY_LABELS[f.category] ?? f.category}
                      </span>
                    </td>
                    <td className="px-3 py-2.5 font-mono text-[11px] text-slate-300">
                      <div>{f.schema ? `${f.schema}.${f.table}` : f.table}</div>
                      {f.object_name && (
                        <div className="mt-0.5 text-indigo-300">{f.object_name}</div>
                      )}
                    </td>
                    <td className="max-w-xl px-3 py-2.5">
                      <div className="font-semibold text-white">{f.title}</div>
                      <div className="mt-0.5 text-slate-300">{f.description}</div>
                      <div className="mt-1 text-indigo-300">
                        Recommendation: {f.recommendation}
                      </div>
                    </td>
                    <td className="px-3 py-2.5 text-right whitespace-nowrap text-emerald-400">
                      {f.estimated_savings_bytes != null && f.estimated_savings_bytes > 0
                        ? formatBytes(f.estimated_savings_bytes)
                        : "—"}
                    </td>
                    <td className="px-3 py-2.5 text-right whitespace-nowrap">
                      {f.suggested_sql ? (
                        <button
                          type="button"
                          onClick={() => setSelectedFinding(f)}
                          className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/10 px-2.5 py-1 text-[11px] font-medium text-indigo-300 hover:bg-indigo-500/20"
                        >
                          <Wrench className="h-3 w-3" />
                          Preview Fix SQL
                        </button>
                      ) : (
                        <span className="text-slate-600">—</span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {selectedFinding && selectedFinding.suggested_sql && selectedConn && (
        <OptimizationActionsModal
          open={Boolean(selectedFinding)}
          onClose={() => setSelectedFinding(null)}
          connectionId={selectedConn.id}
          connectionName={selectedConn.name}
          databaseName={selectedDatabase || undefined}
          engine={selectedConn.engine}
          isReadOnly={selectedConn.is_read_only}
          title={selectedFinding.title}
          sql={selectedFinding.suggested_sql}
          lockRisk={selectedFinding.lock_risk}
          onExecuted={() => void handleRunScan()}
        />
      )}
      </div>
    </div>
  );
}
