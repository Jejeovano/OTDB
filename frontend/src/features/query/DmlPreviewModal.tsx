import { useCallback, useEffect, useState } from "react";
import { Check, Code2, Copy, X } from "lucide-react";
import { formatNumber } from "../../lib/formatNumber";

interface DmlPreviewModalProps {
  open: boolean;
  statements: string[];
  isCommitting: boolean;
  onCancel: () => void;
  onCommit: () => void;
}

export function DmlPreviewModal({
  open,
  statements,
  isCommitting,
  onCancel,
  onCommit,
}: DmlPreviewModalProps) {
  const [copied, setCopied] = useState(false);
  const combinedSql = statements.join("\n");

  const copyToClipboard = useCallback(async () => {
    if (!combinedSql) return;
    try {
      await navigator.clipboard?.writeText(combinedSql);
      setCopied(true);
    } catch {
      // Clipboard write may be blocked in non-HTTPS contexts
    }
  }, [combinedSql]);

  useEffect(() => {
    if (!open) {
      setCopied(false);
    }
  }, [open]);

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(timer);
  }, [copied]);

  if (!open) return null;

  return (
    <div
      onClick={() => {
        if (!isCommitting) onCancel();
      }}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-2xl rounded-xl border border-indigo-500/40 bg-slate-950 shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5 text-indigo-300">
            <Code2 className="h-5 w-5" />
            <h3 className="text-sm font-semibold">
              Review Staged Data Grid SQL ({formatNumber(statements.length)}{" "}
              {statements.length === 1 ? "statement" : "statements"})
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
          <div className="flex items-center justify-between gap-2">
            <p className="text-slate-300">
              The following SQL statements will be executed against the target
              table:
            </p>
            <button
              type="button"
              onClick={() => void copyToClipboard()}
              className={`flex shrink-0 items-center gap-1.5 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                copied
                  ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                  : "border-slate-700 bg-slate-900 text-slate-200 hover:bg-slate-800"
              }`}
            >
              {copied ? (
                <>
                  <Check className="h-3.5 w-3.5" />
                  Copied!
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" />
                  Copy SQL
                </>
              )}
            </button>
          </div>
          <pre className="max-h-72 overflow-auto rounded-lg border border-slate-800 bg-slate-900 p-3.5 font-mono text-[11px] leading-relaxed text-emerald-300">
            {combinedSql}
          </pre>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-800 px-5 py-3.5">
          <button
            type="button"
            onClick={onCancel}
            disabled={isCommitting}
            className="rounded-lg border border-slate-700 px-3.5 py-1.5 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            Back to Grid
          </button>
          <button
            type="button"
            onClick={onCommit}
            disabled={isCommitting}
            className="rounded-lg bg-indigo-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {isCommitting ? "Committing..." : "Commit Changes"}
          </button>
        </div>
      </div>
    </div>
  );
}
