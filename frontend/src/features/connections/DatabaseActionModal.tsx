import { useState } from "react";
import { AlertTriangle, X } from "lucide-react";
import type { EngineKind } from "../../types/api";

export type DatabaseActionKind = "truncate" | "empty" | "drop";

interface Props {
  action: DatabaseActionKind;
  databaseName: string;
  engine: EngineKind;
  onClose: () => void;
  onConfirm: () => Promise<void>;
}

const ACTION_META: Record<
  DatabaseActionKind,
  { title: string; buttonLabel: string; description: string; tone: "amber" | "rose" }
> = {
  truncate: {
    title: "Truncate Database",
    buttonLabel: "Truncate All Tables",
    description:
      "Deletes all rows from every table in this database while keeping table structures, indexes, and constraints intact.",
    tone: "amber",
  },
  empty: {
    title: "Empty Database",
    buttonLabel: "Drop All Objects",
    description:
      "Drops all tables, views, sequences, triggers, routines, and events inside this database while keeping the database itself.",
    tone: "rose",
  },
  drop: {
    title: "Drop Database",
    buttonLabel: "Drop Database",
    description:
      "Permanently deletes the entire database and all of its tables, objects, and data. This cannot be undone.",
    tone: "rose",
  },
};

export function DatabaseActionModal({
  action,
  databaseName,
  engine,
  onClose,
  onConfirm,
}: Props) {
  const [typedName, setTypedName] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const meta = ACTION_META[action];
  const matches = typedName.trim() === databaseName;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!matches) return;

    setSubmitting(true);
    setError(null);
    try {
      await onConfirm();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Database action failed.");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div className="w-full max-w-md rounded-xl border border-rose-500/40 bg-slate-950 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5 text-rose-400">
            <AlertTriangle className="h-5 w-5" />
            <div>
              <h3 className="text-sm font-semibold text-white">{meta.title}</h3>
              <p className="font-mono text-[11px] text-slate-400">
                {databaseName} ({engine})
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
          <p className="leading-relaxed text-slate-300">{meta.description}</p>

          <div>
            <label
              htmlFor="confirm-db-name"
              className="mb-1.5 block text-[11px] font-medium text-slate-300"
            >
              Type <span className="font-mono font-semibold text-white">{databaseName}</span> to
              confirm
            </label>
            <input
              id="confirm-db-name"
              type="text"
              autoFocus
              value={typedName}
              onChange={(e) => setTypedName(e.target.value)}
              placeholder={databaseName}
              className="w-full rounded-md border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-white placeholder:text-slate-600 focus:border-rose-500 focus:outline-none"
            />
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
              disabled={!matches || submitting}
              className={[
                "rounded-lg px-4 py-1.5 text-xs font-semibold text-white disabled:cursor-not-allowed disabled:opacity-40",
                meta.tone === "amber"
                  ? "bg-amber-600 hover:bg-amber-500"
                  : "bg-rose-600 hover:bg-rose-500",
              ].join(" ")}
            >
              {submitting ? "Executing..." : meta.buttonLabel}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
