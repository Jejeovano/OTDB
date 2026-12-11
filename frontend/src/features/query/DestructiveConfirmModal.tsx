import { AlertTriangle, X } from "lucide-react";

interface DestructiveConfirmModalProps {
  open: boolean;
  reasons: string[];
  sql: string;
  isSubmitting: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

export function DestructiveConfirmModal({
  open,
  reasons,
  sql,
  isSubmitting,
  onCancel,
  onConfirm,
}: DestructiveConfirmModalProps) {
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div className="w-full max-w-lg rounded-xl border border-rose-500/40 bg-slate-950 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5 text-rose-400">
            <AlertTriangle className="h-5 w-5" />
            <h3 className="text-sm font-semibold">
              Destructive SQL Confirmation Required
            </h3>
          </div>
          <button
            type="button"
            onClick={onCancel}
            className="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-3 p-5 text-xs">
          <p className="text-slate-300">
            The AST guardrail flagged this query as potentially destructive.
            Review the detected operations before confirming execution:
          </p>

          <ul className="space-y-1 rounded-lg border border-rose-500/30 bg-rose-500/10 p-3 text-rose-200">
            {reasons.map((reason, idx) => (
              <li key={idx} className="flex items-start gap-2">
                <span className="mt-1 h-1.5 w-1.5 shrink-0 rounded-full bg-rose-400" />
                <span>{reason}</span>
              </li>
            ))}
          </ul>

          <div>
            <div className="mb-1 text-[11px] font-medium uppercase tracking-wider text-slate-400">
              SQL Statement
            </div>
            <pre className="max-h-40 overflow-auto rounded-lg border border-slate-800 bg-slate-900 p-3 font-mono text-[11px] text-slate-200">
              {sql}
            </pre>
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-800 px-5 py-3.5">
          <button
            type="button"
            onClick={onCancel}
            disabled={isSubmitting}
            className="rounded-lg border border-slate-700 px-3.5 py-1.5 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={onConfirm}
            disabled={isSubmitting}
            className="rounded-lg bg-rose-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
          >
            {isSubmitting ? "Executing..." : "Confirm & Execute"}
          </button>
        </div>
      </div>
    </div>
  );
}
