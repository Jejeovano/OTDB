import { useMutation, useQuery } from "@tanstack/react-query";
import { AlertTriangle, ArrowLeft, ArrowRight, ArrowLeftRight } from "lucide-react";
import { useState } from "react";
import { useNavigate } from "react-router";
import { PageHeader } from "../../components/layout/PageHeader";
import { api } from "../../lib/apiClient";
import type {
  MigrationPlanRequest,
  TableMigrationSpec,
  TransferOptions,
} from "../../types/api";
import { MappingAndSplitStep } from "./MappingAndSplitStep";
import { PlanReviewStep } from "./PlanReviewStep";
import { TableFilterStep } from "./TableFilterStep";

export function MigratePage() {
  const navigate = useNavigate();
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [sourceId, setSourceId] = useState("");
  const [targetId, setTargetId] = useState("");
  const [sourceDatabase, setSourceDatabase] = useState("");
  const [targetDatabase, setTargetDatabase] = useState("");
  const [presetId, setPresetId] = useState("");
  const [targetCharset, setTargetCharset] = useState("");
  const [targetCollation, setTargetCollation] = useState("");
  const [batchSize, setBatchSize] = useState(10000);
  const [dropExisting, setDropExisting] = useState(false);
  const [transferOptions, setTransferOptions] = useState<TransferOptions>({
    use_transaction: true,
    commit_every_rows: 10000,
    disable_foreign_keys: false,
    defer_constraints: true,
    transaction_check: false,
  });
  const [selectedTables, setSelectedTables] = useState<
    Record<string, TableMigrationSpec>
  >({});

  const connectionsQuery = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });

  const presetsQuery = useQuery({
    queryKey: ["presets"],
    queryFn: api.listPresets,
  });

  const schemaQuery = useQuery({
    queryKey: ["schema", sourceId, sourceDatabase],
    queryFn: () => api.getSchema(sourceId, sourceDatabase || null),
    enabled: Boolean(sourceId),
  });

  const targetSchemaQuery = useQuery({
    queryKey: ["schema", targetId, targetDatabase],
    queryFn: () => api.getSchema(targetId, targetDatabase || null),
    enabled: Boolean(targetId),
  });

  const buildPayload = (): MigrationPlanRequest => ({
    source_connection_id: sourceId,
    target_connection_id: targetId,
    source_database: sourceDatabase || null,
    target_database: targetDatabase || null,
    preset_id: presetId || null,
    target_charset: targetCharset || null,
    target_collation: targetCollation || null,
    batch_size: batchSize,
    drop_existing: dropExisting,
    transfer_options: transferOptions,
    tables: Object.values(selectedTables),
  });

  const planMutation = useMutation({
    mutationFn: () => api.buildMigrationPlan(buildPayload()),
  });

  const startMutation = useMutation({
    mutationFn: () => api.startMigrationJob(buildPayload()),
    onSuccess: (job) => {
      navigate(`/jobs?id=${encodeURIComponent(job.id)}`);
    },
  });

  const connections = connectionsQuery.data ?? [];
  const targetConn = connections.find((c) => c.id === targetId);
  const canProceedStep1 =
    Boolean(sourceId) &&
    Boolean(targetId) &&
    !targetConn?.is_read_only &&
    Object.keys(selectedTables).length > 0;

  const goToStep3 = () => {
    setStep(3);
    planMutation.mutate();
  };

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={ArrowLeftRight}
        title="Cross-Engine Migrate"
        subtitle="3-tier type mapping, optional column splitting & transforms, topological DDL, and checkpointed batch transfer"
      />

      {/* Not Tested Yet Alert */}
      <div className="mx-6 mt-4 flex items-center gap-2.5 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200">
        <AlertTriangle className="h-4 w-4 shrink-0 text-amber-400" />
        <span>
          <strong className="font-semibold text-amber-300">Not Tested Yet:</strong>{" "}
          Cross-engine migration has not been end-to-end tested against live databases yet. Please review the generated DDL and back up your target database before running.
        </span>
      </div>

      {/* Stepper Bar */}
      <div className="flex items-center justify-between border-b border-slate-800 bg-slate-900/40 px-6 py-3">
        <div className="flex items-center gap-3 text-xs">
          {[
            { num: 1, label: "1. Source, Target & Tables" },
            { num: 2, label: "2. Mapping, Splits & Merges" },
            { num: 3, label: "3. DDL Plan & Launch" },
          ].map((item) => (
            <button
              key={item.num}
              type="button"
              disabled={item.num > 1 && !canProceedStep1}
              onClick={() => {
                if (item.num === 3) goToStep3();
                else setStep(item.num as 1 | 2 | 3);
              }}
              className={`rounded-lg px-3 py-1.5 font-medium transition ${
                step === item.num
                  ? "bg-indigo-600 text-white"
                  : "bg-slate-800/70 text-slate-400 hover:text-white disabled:opacity-40"
              }`}
            >
              {item.label}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-2">
          {step > 1 && (
            <button
              type="button"
              onClick={() => setStep((s) => (s - 1) as 1 | 2 | 3)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 px-3 py-1.5 text-xs text-slate-200 hover:bg-slate-800"
            >
              <ArrowLeft className="h-3.5 w-3.5" /> Back
            </button>
          )}
          {step === 1 && (
            <button
              type="button"
              disabled={!canProceedStep1}
              onClick={() => setStep(2)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-40"
            >
              Next: Mapping, Splits & Merges <ArrowRight className="h-3.5 w-3.5" />
            </button>
          )}
          {step === 2 && (
            <button
              type="button"
              onClick={goToStep3}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
            >
              Build Plan & Review <ArrowRight className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {/* Step Body */}
      <div className="flex-1 overflow-y-auto p-6">
        {step === 1 && (
          <TableFilterStep
            connections={connections}
            sourceId={sourceId}
            targetId={targetId}
            sourceDatabase={sourceDatabase}
            targetDatabase={targetDatabase}
            onChangeSource={(id) => {
              setSourceId(id);
              setSourceDatabase("");
              setSelectedTables({});
            }}
            onChangeTarget={(id) => {
              setTargetId(id);
              setTargetDatabase("");
            }}
            onChangeSourceDatabase={(db) => {
              setSourceDatabase(db);
              setSelectedTables({});
            }}
            onChangeTargetDatabase={setTargetDatabase}
            sourceSchema={schemaQuery.data}
            targetSchema={targetSchemaQuery.data}
            schemaLoading={schemaQuery.isLoading}
            schemaError={schemaQuery.error ? schemaQuery.error.message : null}
            selectedTables={selectedTables}
            onChangeSelectedTables={setSelectedTables}
          />
        )}

        {step === 2 && (
          <MappingAndSplitStep
            sourceSchema={schemaQuery.data}
            targetSchema={targetSchemaQuery.data}
            targetEngine={targetConn?.engine}
            presets={presetsQuery.data ?? []}
            presetId={presetId}
            onChangePresetId={setPresetId}
            targetCharset={targetCharset}
            onChangeTargetCharset={setTargetCharset}
            targetCollation={targetCollation}
            onChangeTargetCollation={setTargetCollation}
            selectedTables={selectedTables}
            onChangeSelectedTables={setSelectedTables}
          />
        )}

        {step === 3 && (
          <PlanReviewStep
            plan={planMutation.data}
            loading={planMutation.isPending}
            error={
              planMutation.error ? planMutation.error.message : null
            }
            batchSize={batchSize}
            onChangeBatchSize={setBatchSize}
            dropExisting={dropExisting}
            onChangeDropExisting={setDropExisting}
            transferOptions={transferOptions}
            onChangeTransferOptions={setTransferOptions}
            onStartMigration={() => startMutation.mutate()}
            starting={startMutation.isPending}
          />
        )}
      </div>
    </div>
  );
}
