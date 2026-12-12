import { useState } from "react";
import { AlertTriangle, CheckCircle2, Lock, Play, ShieldAlert, X } from "lucide-react";
import { ModalShell } from "../../components/ui/ModalShell";
import { ApiError, api } from "../../lib/apiClient";
import { formatInteger } from "../../lib/formatNumber";
import type { EngineKind } from "../../types/api";

interface OptimizationActionsModalProps {
  open: boolean;
  onClose: () => void;
  connectionId: string;
  connectionName: string;
  databaseName?: string;
  engine: EngineKind;
  isReadOnly: boolean;
  title: string;
  sql: string;
  lockRisk: string;
  onExecuted?: () => void;
}

export function OptimizationActionsModal({
  open,
  onClose,
  connectionId,
  connectionName,
  databaseName,
  engine,
  isReadOnly,
  title,
  sql: initialSql,
  lockRisk,
  onExecuted,
}: OptimizationActionsModalProps) {
  const [sql, setSql] = useState(initialSql);
  const [running, setRunning] = useState(false);
  const [needsConfirm, setNeedsConfirm] = useState(false);
  const [confirmReasons, setConfirmReasons] = useState<string[]>([]);
  const [confirmMessage, setConfirmMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [resultMsg, setResultMsg] = useState<string | null>(null);

  if (!open) return null;

  const execute = async (confirmDestructive: boolean) => {
    setRunning(true);
    setError(null);
    setResultMsg(null);
    try {
      const res = await api.runOptimizationAction({
        connection_id: connectionId,
        database_name: databaseName || undefined,
        sql,
        confirm_destructive: confirmDestructive,
      });
      setNeedsConfirm(false);
      setConfirmReasons([]);
      setConfirmMessage(null);
      setResultMsg(`${res.message} (${formatInteger(res.duration_ms)} ms)`);
      onExecuted?.();
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        setNeedsConfirm(true);
        setConfirmMessage(err.message);
        setConfirmReasons(err.reasons);
      } else {
        setError(err instanceof Error ? err.message : "Failed to execute optimization SQL");
      }
    } finally {
      setRunning(false);
    }
  };

  const riskBadgeClass =
    lockRisk === "high"
      ? "border-rose-500/40 bg-rose-500/10 text-rose-300"
      : lockRisk === "low"
        ? "border-amber-500/40 bg-amber-500/10 text-amber-300"
        : "border-emerald-500/40 bg-emerald-500/10 text-emerald-300";

  return (
    <ModalShell
      onClose={onClose}
      ariaLabel={title}
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 p-4 backdrop-blur-xs"
    >
      <div className="w-full max-w-2xl rounded-xl border border-slate-800 bg-slate-900 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-3.5">
          <div>
            <h3 className="text-sm font-semibold text-white">{title}</h3>
            <p className="mt-0.5 text-xs text-slate-400">
              {connectionName} ({engine.toUpperCase()})
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
            className="rounded-md p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 p-5">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-medium ${riskBadgeClass}`}
            >
              Lock Risk: {lockRisk.toUpperCase()}
            </span>
            {isReadOnly && (
              <span className="inline-flex items-center gap-1 rounded-full border border-amber-500/40 bg-amber-500/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-300">
                <Lock className="h-3 w-3" /> Read-Only Connection (Execution Blocked)
              </span>
            )}
          </div>

          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">
              Reviewable DDL / Maintenance SQL
            </label>
            <textarea
              value={sql}
              onChange={(e) => {
                setSql(e.target.value);
                setNeedsConfirm(false);
              }}
              rows={5}
              spellCheck={false}
              className="w-full rounded-lg border border-slate-700 bg-slate-950 p-3 font-mono text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            />
          </div>

          {needsConfirm && (
            <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-200">
              <div className="flex items-start gap-2">
                <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
                <div>
                  <div className="font-semibold text-amber-100">
                    {confirmMessage ?? "Confirmation Required"}
                  </div>
                  {confirmReasons.length > 0 && (
                    <ul className="mt-1 list-disc pl-4 text-amber-200/90">
                      {confirmReasons.map((r) => (
                        <li key={r}>{r}</li>
                      ))}
                    </ul>
                  )}
                </div>
              </div>
            </div>
          )}

          {error && (
            <div className="flex items-start gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
              <span>{error}</span>
            </div>
          )}

          {resultMsg && (
            <div className="flex items-start gap-2 rounded-lg border border-emerald-500/40 bg-emerald-500/10 p-3 text-xs text-emerald-200">
              <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
              <span>{resultMsg}</span>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2.5 border-t border-slate-800 px-5 py-3.5">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg border border-slate-700 px-3.5 py-1.5 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            Close
          </button>
          {needsConfirm ? (
            <button
              type="button"
              disabled={running || isReadOnly || !sql.trim()}
              onClick={() => execute(true)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-amber-500 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <ShieldAlert className="h-3.5 w-3.5" />
              {running ? "Executing..." : "Confirm & Execute"}
            </button>
          ) : (
            <button
              type="button"
              disabled={running || isReadOnly || !sql.trim()}
              onClick={() => execute(false)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {running ? "Executing..." : "Execute SQL"}
            </button>
          )}
        </div>
      </div>
    </ModalShell>
  );
}
