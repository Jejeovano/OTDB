import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  Database,
  Edit3,
  FileKey2,
  FolderSearch,
  GripVertical,
  Loader2,
  Lock,
  Plus,
  ShieldCheck,
  Terminal,
  Trash2,
  Unplug,
  Zap,
} from "lucide-react";
import { api } from "../../lib/apiClient";
import { formatDuration } from "../../lib/formatDuration";
import type {
  ConnectionFormPayload,
  ConnectionPublic,
  NormalizedTable,
} from "../../types/api";
import { ConnectionFormModal } from "./ConnectionFormModal";
import { ConnectionVaultBackupModal } from "./ConnectionVaultBackupModal";
import { CreateDatabaseModal } from "./CreateDatabaseModal";
import { DatabaseActionModal, type DatabaseActionKind } from "./DatabaseActionModal";
import { ObjectExplorerTree } from "./ObjectExplorerTree";
import { TableActionModal, type TableActionKind } from "./TableActionModal";
import { PageHeader } from "../../components/layout/PageHeader";

export function ConnectionsPage() {
  const qc = useQueryClient();
  const [modalOpen, setModalOpen] = useState(false);
  const [vaultModalOpen, setVaultModalOpen] = useState(false);
  const [editing, setEditing] = useState<ConnectionPublic | null>(null);
  const [createDbConnection, setCreateDbConnection] =
    useState<ConnectionPublic | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedDatabase, setSelectedDatabase] = useState<string | null>(null);
  const [dbActionModal, setDbActionModal] = useState<{
    action: DatabaseActionKind;
    databaseName: string;
  } | null>(null);
  const [tableActionModal, setTableActionModal] = useState<{
    action: TableActionKind;
    schemaName: string;
    table: NormalizedTable;
  } | null>(null);
  const [actionNotice, setActionNotice] = useState<string | null>(null);
  const [testResults, setTestResults] = useState<
    Record<string, { ok: boolean; msg: string }>
  >({});
  const [testingIds, setTestingIds] = useState<Record<string, boolean>>({});
  const [draggedId, setDraggedId] = useState<string | null>(null);
  const [dragOverId, setDragOverId] = useState<string | null>(null);

  function isLocalhostConnection(conn: ConnectionPublic): boolean {
    const h = conn.host?.trim().toLowerCase() ?? "";
    return h === "localhost" || h === "127.0.0.1";
  }

  const connectionsQuery = useQuery({
    queryKey: ["connections"],
    queryFn: api.listConnections,
  });

  const schemaQuery = useQuery({
    queryKey: ["schema", selectedId, selectedDatabase],
    queryFn: () => api.getSchema(selectedId!, selectedDatabase),
    enabled: Boolean(selectedId),
    retry: false,
  });

  const saveMutation = useMutation({
    mutationFn: async (payload: ConnectionFormPayload) => {
      if (editing) {
        return api.updateConnection(editing.id, payload);
      }
      return api.createConnection(payload);
    },
    onSuccess: (saved) => {
      qc.invalidateQueries({ queryKey: ["connections"] });
      setSelectedId(saved.id);
    },
  });

  const deleteMutation = useMutation({
    mutationFn: api.deleteConnection,
    onSuccess: (_data, deletedId) => {
      qc.invalidateQueries({ queryKey: ["connections"] });
      if (selectedId === deletedId) {
        setSelectedId(null);
      }
    },
  });

  const disconnectMutation = useMutation({
    mutationFn: api.disconnectConnection,
    onSuccess: (_data, disconnectedId) => {
      setTestResults((prev) => {
        const next = { ...prev };
        delete next[disconnectedId];
        return next;
      });
      qc.invalidateQueries({ queryKey: ["connections"] });
      qc.invalidateQueries({ queryKey: ["connection-alerts"] });
    },
  });

  const reorderMutation = useMutation({
    mutationFn: api.reorderConnections,
    onSettled: () => {
      qc.invalidateQueries({ queryKey: ["connections"] });
    },
  });

  function handleDropReorder(targetId: string) {
    if (!draggedId || draggedId === targetId) {
      setDraggedId(null);
      setDragOverId(null);
      return;
    }
    const draggedConn = connections.find((c) => c.id === draggedId);
    const targetConn = connections.find((c) => c.id === targetId);
    if (
      !draggedConn ||
      !targetConn ||
      isLocalhostConnection(draggedConn) !== isLocalhostConnection(targetConn)
    ) {
      setDraggedId(null);
      setDragOverId(null);
      return;
    }
    const fromIndex = connections.findIndex((c) => c.id === draggedId);
    const toIndex = connections.findIndex((c) => c.id === targetId);
    if (fromIndex < 0 || toIndex < 0) {
      setDraggedId(null);
      setDragOverId(null);
      return;
    }
    const reordered = [...connections];
    const [moved] = reordered.splice(fromIndex, 1);
    if (!moved) {
      setDraggedId(null);
      setDragOverId(null);
      return;
    }
    reordered.splice(toIndex, 0, moved);
    qc.setQueryData(["connections"], reordered);
    setDraggedId(null);
    setDragOverId(null);
    reorderMutation.mutate(reordered.map((c) => c.id));
  }

  async function handleTestConnection(id: string) {
    if (testingIds[id]) return;
    setTestingIds((prev) => ({ ...prev, [id]: true }));
    try {
      const res = await api.testConnection(id);
      setTestResults((prev) => ({
        ...prev,
        [id]: {
          ok: true,
          msg: `Connected (${formatDuration(res.latency_ms)}) — ${res.server_version}`,
        },
      }));
    } catch (err) {
      setTestResults((prev) => ({
        ...prev,
        [id]: {
          ok: false,
          msg: err instanceof Error ? err.message : "Connection failed",
        },
      }));
    } finally {
      qc.invalidateQueries({ queryKey: ["connections"] });
      setTestingIds((prev) => {
        const next = { ...prev };
        delete next[id];
        return next;
      });
    }
  }

  const connections = connectionsQuery.data ?? [];
  const selectedConnection =
    connections.find((c) => c.id === selectedId) ?? null;

  const createDatabaseMutation = useMutation({
    mutationFn: ({ id, name }: { id: string; name: string }) =>
      api.createDatabase(id, { name }),
    onSuccess: (res, vars) => {
      qc.invalidateQueries({ queryKey: ["schema", vars.id] });
      setSelectedId(vars.id);
      setSelectedDatabase(res.database_name);
    },
  });

  return (
    <div className="flex h-full flex-col overflow-hidden bg-slate-950">
      <PageHeader
        title="Connections"
        subtitle="Encrypted database profiles & safety locks"
        icon={Database}
        actions={
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setVaultModalOpen(true)}
              className="flex h-8 items-center gap-1.5 rounded-md border border-slate-700 bg-slate-900 px-3 text-xs font-medium text-slate-200 hover:bg-slate-800"
            >
              <FileKey2 className="h-3.5 w-3.5 text-indigo-400" />
              Backup / Restore Vault
            </button>
            <button
              type="button"
              onClick={() => {
                setEditing(null);
                setModalOpen(true);
              }}
              className="flex h-8 items-center gap-1.5 rounded-md bg-indigo-600 px-3 text-xs font-semibold text-white hover:bg-indigo-500"
            >
              <Plus className="h-3.5 w-3.5" />
              New Connection
            </button>
          </div>
        }
      />

      <div className="mx-4 mt-3 flex items-start gap-2.5 rounded-lg border border-amber-500/30 bg-amber-950/25 px-3.5 py-2.5 text-xs text-amber-200">
        <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
        <div>
          <span className="font-semibold text-amber-300">SSH &amp; SSL Notice:</span>{" "}
          SSH Tunnel and SSL/TLS connection modes are implemented in the driver layer but have
          not yet been tested against live remote targets.
        </div>
      </div>
      <div className="mx-4 mt-3 flex items-start gap-2.5 rounded-lg border border-amber-500/30 bg-amber-950/25 px-3.5 py-2.5 text-xs text-amber-200">
        <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
        <div>
          <span className="font-semibold text-amber-300">Verify connectivity with{" "}</span>
          <span className="font-medium text-amber-100">Test</span> before do anything.
        </div>
      </div>

      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto lg:flex-row lg:overflow-hidden">
        {/* Left Pane: Connection Profiles */}
        <div className="flex w-full shrink-0 flex-col border-b border-slate-800 bg-slate-950 lg:w-[440px] lg:border-b-0 lg:border-r">
          <div className="flex-1 space-y-2.5 overflow-y-auto p-4">
          {connectionsQuery.isLoading && (
            <div className="py-8 text-center text-xs text-slate-500">
              Loading connections...
            </div>
          )}

          {!connectionsQuery.isLoading && connections.length === 0 && (
            <div className="rounded-xl border border-dashed border-slate-800 p-6 text-center">
              <Database className="mx-auto mb-2 h-8 w-8 text-slate-700" />
              <div className="text-sm font-medium text-slate-300">
                No connections yet
              </div>
              <p className="mt-1 text-xs text-slate-500">
                Add PostgreSQL, MySQL, MariaDB, or SQLite profiles to inspect schemas and run
                migrations.
              </p>
            </div>
          )}

          {connections.map((conn) => {
            const isSelected = selectedId === conn.id;
            const testInfo = testResults[conn.id];
            const isTesting = Boolean(testingIds[conn.id]);
            const draggedConn = draggedId
              ? connections.find((c) => c.id === draggedId)
              : undefined;
            const canDropHere =
              Boolean(draggedConn) &&
              draggedId !== conn.id &&
              isLocalhostConnection(draggedConn!) === isLocalhostConnection(conn);

            return (
              <div
                key={conn.id}
                draggable
                onDragStart={(e) => {
                  setDraggedId(conn.id);
                  e.dataTransfer.effectAllowed = "move";
                  e.dataTransfer.setData("text/plain", conn.id);
                }}
                onDragOver={(e) => {
                  if (canDropHere) {
                    e.preventDefault();
                    e.dataTransfer.dropEffect = "move";
                    if (dragOverId !== conn.id) {
                      setDragOverId(conn.id);
                    }
                  }
                }}
                onDragLeave={() => {
                  if (dragOverId === conn.id) {
                    setDragOverId(null);
                  }
                }}
                onDrop={(e) => {
                  e.preventDefault();
                  handleDropReorder(conn.id);
                }}
                onDragEnd={() => {
                  setDraggedId(null);
                  setDragOverId(null);
                }}
                className={[
                  "rounded-xl border p-3.5 transition-colors",
                  dragOverId === conn.id && canDropHere
                    ? "border-emerald-400/80 bg-slate-900/90"
                    : isSelected
                      ? "border-indigo-500/60 bg-slate-900"
                      : "border-slate-800 bg-slate-900/40 hover:border-slate-700",
                  draggedId === conn.id ? "opacity-60" : "",
                ].join(" ")}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-start gap-2">
                    <span
                      title={
                        isLocalhostConnection(conn)
                          ? "Drag to reorder within Localhost connections"
                          : "Drag to reorder within Remote connections"
                      }
                      className="mt-0.5 cursor-grab text-slate-600 hover:text-slate-300 active:cursor-grabbing"
                    >
                      <GripVertical className="h-4 w-4" />
                    </span>
                    <div>
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-semibold text-white">
                        {conn.name}
                      </span>
                      <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] uppercase text-indigo-300">
                        {conn.engine}
                      </span>
                      {conn.tested_in_session && (
                        <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
                          TESTED
                        </span>
                      )}
                      {conn.is_read_only && (
                        <span className="flex items-center gap-1 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-300">
                          <Lock className="h-2.5 w-2.5" />
                          READ-ONLY
                        </span>
                      )}
                    </div>
                    <div className="mt-1 font-mono text-[11px] text-slate-400">
                      {conn.engine === "sqlite"
                        ? conn.sqlite_path
                        : `${conn.host ?? ""}:${conn.port ?? ""}/${conn.database_name ?? ""}`}
                    </div>
                    <div className="mt-1.5 flex items-center gap-3 text-[10px] text-slate-500">
                      {conn.ssh_enabled && (
                        <span className="flex items-center gap-1 text-sky-400">
                          <Terminal className="h-3 w-3" />
                          SSH Tunnel
                        </span>
                      )}
                      {conn.ssl_mode !== "disable" && conn.engine !== "sqlite" && (
                        <span className="flex items-center gap-1 text-emerald-400">
                          <ShieldCheck className="h-3 w-3" />
                          SSL: {conn.ssl_mode}
                        </span>
                      )}
                      {conn.timezone && conn.engine !== "sqlite" && (
                        <span className="flex items-center gap-1 text-indigo-300">
                          <Clock className="h-3 w-3" />
                          TZ: {conn.timezone}
                        </span>
                      )}
                    </div>
                  </div>
                </div>

                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      title="Edit Connection"
                      onClick={() => {
                        setEditing(conn);
                        setModalOpen(true);
                      }}
                      className="rounded p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
                    >
                      <Edit3 className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      title="Delete Connection"
                      onClick={() => deleteMutation.mutate(conn.id)}
                      className="rounded p-1.5 text-slate-400 hover:bg-rose-950/60 hover:text-rose-300"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>

                <div className="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => handleTestConnection(conn.id)}
                    disabled={isTesting}
                    aria-busy={isTesting}
                    className="flex items-center gap-1.5 rounded-md border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-[11px] font-medium text-slate-200 hover:border-slate-600 hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-60"
                  >
                    {isTesting ? (
                      <>
                        <Loader2 className="h-3 w-3 animate-spin text-emerald-400" />
                        Testing...
                      </>
                    ) : (
                      <>
                        <Zap className="h-3 w-3 text-emerald-400" />
                        Test
                      </>
                    )}
                  </button>
                  {conn.tested_in_session && (
                    <button
                      type="button"
                      onClick={() => disconnectMutation.mutate(conn.id)}
                      disabled={disconnectMutation.isPending}
                      title="Disconnect from active session and hide from other menus"
                      className="flex items-center gap-1.5 rounded-md border border-rose-500/40 bg-rose-950/30 px-2.5 py-1.5 text-[11px] font-medium text-rose-200 hover:bg-rose-900/40 disabled:cursor-not-allowed disabled:opacity-50"
                    >
                      <Unplug className="h-3 w-3 text-rose-400" />
                      Disconnect
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedDatabase(null);
                      setSelectedId(conn.id);
                    }}
                    className="flex items-center gap-1.5 rounded-md border border-indigo-500/40 bg-indigo-950/40 px-2.5 py-1.5 text-[11px] font-medium text-indigo-200 hover:bg-indigo-900/50"
                  >
                    <FolderSearch className="h-3 w-3" />
                    Inspect Schema
                  </button>
                  <button
                    type="button"
                    disabled={conn.is_read_only || conn.engine === "sqlite"}
                    title={
                      conn.is_read_only
                        ? "Read-only connection: cannot create databases"
                        : conn.engine === "sqlite"
                          ? "SQLite uses file-based databases"
                          : "Create a new database on this server"
                    }
                    onClick={() => setCreateDbConnection(conn)}
                    className="flex items-center gap-1.5 rounded-md border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-[11px] font-medium text-slate-200 hover:border-slate-600 hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    <Plus className="h-3 w-3 text-indigo-400" />
                    New Database
                  </button>
                </div>

                {isTesting ? (
                  <div className="mt-2.5 flex items-center gap-1.5 rounded-md bg-slate-800/70 px-2.5 py-1.5 text-[11px] text-slate-300">
                    <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-emerald-400" />
                    <span>Testing connection...</span>
                  </div>
                ) : (
                  testInfo && (
                    <div
                      className={[
                        "mt-2.5 flex items-start gap-1.5 rounded-md px-2.5 py-1.5 text-[11px]",
                        testInfo.ok
                          ? "bg-emerald-950/40 text-emerald-300"
                          : "bg-rose-950/40 text-rose-300",
                      ].join(" ")}
                    >
                      {testInfo.ok && <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0" />}
                      <span className="break-all">{testInfo.msg}</span>
                    </div>
                  )
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Right Pane: Object Explorer */}
      <div className="flex min-h-[320px] flex-1 flex-col bg-slate-950/60 lg:min-h-0">
        {actionNotice && (
          <div className="flex items-center justify-between border-b border-emerald-500/30 bg-emerald-950/40 px-5 py-2 text-xs text-emerald-200">
            <span>{actionNotice}</span>
            <button
              type="button"
              onClick={() => setActionNotice(null)}
              className="text-[11px] text-emerald-300 hover:underline"
            >
              Dismiss
            </button>
          </div>
        )}
        <div className="min-h-0 flex-1">
          <ObjectExplorerTree
            schema={schemaQuery.data}
            isLoading={schemaQuery.isLoading}
            error={schemaQuery.error}
            isReadOnly={selectedConnection?.is_read_only ?? false}
            onSelectDatabase={(db) => {
              setActionNotice(null);
              setSelectedDatabase(db);
            }}
            onCreateDatabase={
              selectedConnection &&
              !selectedConnection.is_read_only &&
              selectedConnection.engine !== "sqlite"
                ? () => setCreateDbConnection(selectedConnection)
                : undefined
            }
            onDatabaseAction={(action, databaseName) =>
              setDbActionModal({ action, databaseName })
            }
            onTableAction={(action, schemaName, table) =>
              setTableActionModal({ action, schemaName, table })
            }
          />
        </div>
      </div>
      </div>

      {modalOpen && (
        <ConnectionFormModal
          initial={editing}
          onClose={() => setModalOpen(false)}
          onSave={async (payload) => {
            await saveMutation.mutateAsync(payload);
          }}
        />
      )}

      {createDbConnection && (
        <CreateDatabaseModal
          connection={createDbConnection}
          onClose={() => setCreateDbConnection(null)}
          onCreate={async (name) => {
            await createDatabaseMutation.mutateAsync({
              id: createDbConnection.id,
              name,
            });
          }}
        />
      )}

      {dbActionModal && selectedConnection && (
        <DatabaseActionModal
          action={dbActionModal.action}
          databaseName={dbActionModal.databaseName}
          engine={selectedConnection.engine}
          onClose={() => setDbActionModal(null)}
          onConfirm={async () => {
            const connId = selectedConnection.id;
            const db = dbActionModal.databaseName;
            const res =
              dbActionModal.action === "drop"
                ? await api.dropDatabase(connId, db)
                : dbActionModal.action === "truncate"
                  ? await api.truncateDatabase(connId, db)
                  : await api.emptyDatabase(connId, db);

            setActionNotice(res.message);
            if (dbActionModal.action === "drop" && selectedDatabase === db) {
              setSelectedDatabase(null);
            }
            await qc.invalidateQueries({ queryKey: ["schema", connId] });
          }}
        />
      )}

      {tableActionModal && selectedConnection && schemaQuery.data && (
        <TableActionModal
          action={tableActionModal.action}
          engine={selectedConnection.engine}
          schemaName={tableActionModal.schemaName}
          table={tableActionModal.table}
          onClose={() => setTableActionModal(null)}
          onConfirm={async ({ newName, column, nextValue }) => {
            const connId = selectedConnection.id;
            const db = schemaQuery.data.database_name;
            const basePayload = {
              database: db,
              schema: tableActionModal.schemaName,
              table: tableActionModal.table.name,
            };

            const res =
              tableActionModal.action === "truncate"
                ? await api.truncateTable(connId, basePayload)
                : tableActionModal.action === "drop"
                  ? await api.dropTable(connId, basePayload)
                  : tableActionModal.action === "rename"
                    ? await api.renameTable(connId, {
                        ...basePayload,
                        new_name: newName!,
                      })
                    : await api.setTableAutoIncrement(connId, {
                        ...basePayload,
                        column,
                        next_value: nextValue!,
                      });

            setActionNotice(res.message);
            await qc.invalidateQueries({ queryKey: ["schema", connId] });
          }}
        />
      )}
      {vaultModalOpen && (
        <ConnectionVaultBackupModal onClose={() => setVaultModalOpen(false)} />
      )}
    </div>
  );
}
