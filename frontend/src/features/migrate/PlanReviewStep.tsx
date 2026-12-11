import { AlertTriangle, CheckCircle2, Play } from "lucide-react";
import { formatNumber } from "../../lib/formatNumber";
import type { MigrationPlanResponse, TransferOptions } from "../../types/api";

interface PlanReviewStepProps {
  plan: MigrationPlanResponse | undefined;
  loading: boolean;
  error: string | null;
  batchSize: number;
  onChangeBatchSize: (n: number) => void;
  dropExisting: boolean;
  onChangeDropExisting: (v: boolean) => void;
  transferOptions: TransferOptions;
  onChangeTransferOptions: (next: TransferOptions) => void;
  onStartMigration: () => void;
  starting: boolean;
}

export function PlanReviewStep({
  plan,
  loading,
  error,
  batchSize,
  onChangeBatchSize,
  dropExisting,
  onChangeDropExisting,
  transferOptions,
  onChangeTransferOptions,
  onStartMigration,
  starting,
}: PlanReviewStepProps) {
  if (loading) {
    return (
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-8 text-center text-sm text-slate-400">
        Generating pre-flight migration plan, topological order, and target DDL...
      </div>
    );
  }

  if (error) {
    return (
      <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-4 text-xs text-rose-300">
        {error}
      </div>
    );
  }

  if (!plan) return null;

  return (
    <div className="space-y-4">
      {/* Execution Options */}
      <div className="space-y-4 rounded-xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex flex-wrap items-center gap-5">
            <div>
              <label className="block text-[11px] uppercase tracking-wider text-slate-400">
                Batch Size (Rows)
              </label>
              <input
                type="number"
                min={100}
                max={50000}
                step={500}
                value={batchSize}
                onChange={(e) => onChangeBatchSize(Number(e.target.value) || 10000)}
                className="mt-1 w-32 rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-xs text-white"
              />
            </div>

            <div>
              <label className="block text-[11px] uppercase tracking-wider text-slate-400">
                Commit Every X Rows (0 = per table)
              </label>
              <input
                type="number"
                min={0}
                max={500000}
                step={1000}
                value={transferOptions.commit_every_rows ?? 0}
                onChange={(e) => {
                  const val = Number(e.target.value);
                  onChangeTransferOptions({
                    ...transferOptions,
                    commit_every_rows: val > 0 ? val : null,
                  });
                }}
                className="mt-1 w-40 rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-xs text-white"
              />
            </div>

            <label className="mt-4 flex cursor-pointer items-center gap-2 text-xs text-slate-200">
              <input
                type="checkbox"
                checked={dropExisting}
                onChange={(e) => onChangeDropExisting(e.target.checked)}
                className="h-4 w-4 rounded border-slate-600 bg-slate-900 text-indigo-600"
              />
              Drop existing target tables
            </label>
          </div>

          <button
            type="button"
            onClick={onStartMigration}
            disabled={starting}
            className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-indigo-500 disabled:opacity-50"
          >
            <Play className="h-3.5 w-3.5" />
            {starting ? "Starting Job..." : "Start Migration Job"}
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-5 border-t border-slate-800 pt-3 text-xs text-slate-200">
          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              checked={transferOptions.disable_foreign_keys}
              onChange={(e) =>
                onChangeTransferOptions({
                  ...transferOptions,
                  disable_foreign_keys: e.target.checked,
                })
              }
              className="h-4 w-4 rounded border-slate-600 bg-slate-900 text-indigo-600"
            />
            Disable Foreign Key Checks
          </label>

          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              checked={transferOptions.use_transaction}
              onChange={(e) =>
                onChangeTransferOptions({
                  ...transferOptions,
                  use_transaction: e.target.checked,
                })
              }
              className="h-4 w-4 rounded border-slate-600 bg-slate-900 text-indigo-600"
            />
            Use Explicit Transactions
          </label>

          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              checked={transferOptions.defer_constraints}
              onChange={(e) =>
                onChangeTransferOptions({
                  ...transferOptions,
                  defer_constraints: e.target.checked,
                })
              }
              className="h-4 w-4 rounded border-slate-600 bg-slate-900 text-indigo-600"
            />
            Defer Constraints (Postgres)
          </label>

          <label className="flex cursor-pointer items-center gap-2 text-indigo-300">
            <input
              type="checkbox"
              checked={transferOptions.transaction_check}
              onChange={(e) =>
                onChangeTransferOptions({
                  ...transferOptions,
                  transaction_check: e.target.checked,
                })
              }
              className="h-4 w-4 rounded border-slate-600 bg-slate-900 text-indigo-600"
            />
            Force Transaction Check on all tables (slower; overrides per-table setting)
          </label>
        </div>
      </div>

      {/* Warnings */}
      {plan.warnings.length > 0 && (
        <div className="space-y-1.5 rounded-xl border border-amber-500/40 bg-amber-500/10 p-4 text-xs text-amber-300">
          <div className="flex items-center gap-2 font-semibold">
            <AlertTriangle className="h-4 w-4" />
            Pre-Flight Planner Notices ({formatNumber(plan.warnings.length)})
          </div>
          <ul className="list-disc space-y-1 pl-5">
            {plan.warnings.map((w, i) => (
              <li key={i}>{w}</li>
            ))}
          </ul>
        </div>
      )}

      {/* Topological Load Order */}
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-slate-300">
          <CheckCircle2 className="h-4 w-4 text-emerald-400" />
          Topological Table Execution Order ({formatNumber(plan.ordered_tables.length)})
        </div>
        <div className="mt-2 flex flex-wrap gap-2">
          {plan.ordered_tables.map((t, i) => (
            <span
              key={t}
              className="rounded-md border border-slate-700 bg-slate-950 px-2.5 py-1 font-mono text-xs text-slate-200"
            >
              {i + 1}. {t}
            </span>
          ))}
        </div>
      </div>

      {/* Pre-Data & Post-Data DDL Preview */}
      <div className="grid gap-4 md:grid-cols-2">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <h4 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
            Pre-Data DDL (Tables & Primary Keys)
          </h4>
          <pre className="mt-2 max-h-72 overflow-auto rounded-lg border border-slate-800 bg-slate-950 p-3 font-mono text-[11px] text-emerald-300">
            {plan.pre_data_script || "-- No Pre-Data DDL"}
          </pre>
        </div>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <h4 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
            Post-Data DDL (Indexes & Foreign Keys)
          </h4>
          <pre className="mt-2 max-h-72 overflow-auto rounded-lg border border-slate-800 bg-slate-950 p-3 font-mono text-[11px] text-sky-300">
            {plan.post_data_script || "-- No Post-Data DDL"}
          </pre>
        </div>
      </div>
    </div>
  );
}
