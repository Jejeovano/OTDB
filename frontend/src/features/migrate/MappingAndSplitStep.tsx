import {
  AlertTriangle,
  ArrowRight,
  GitMerge,
  Plus,
  Scissors,
  Trash2,
} from "lucide-react";
import { Fragment, useState } from "react";
import { formatNumber } from "../../lib/formatNumber";
import type {
  ColumnMergeRule,
  ColumnSplitRule,
  EngineKind,
  MappingPreset,
  NormalizedSchema,
  TableMigrationSpec,
  ValueTransform,
} from "../../types/api";

const ALL_TRANSFORMS: { value: ValueTransform; label: string }[] = [
  { value: "trim", label: "Trim" },
  { value: "lower", label: "Lower" },
  { value: "upper", label: "Upper" },
  { value: "empty_to_null", label: "Empty → NULL" },
  { value: "strip_nul_bytes", label: "Strip NUL (0x00)" },
  { value: "zero_date_to_null", label: "Zero-Date → NULL" },
];

interface MappingAndSplitStepProps {
  sourceSchema: NormalizedSchema | undefined;
  targetSchema: NormalizedSchema | undefined;
  targetEngine: EngineKind | undefined;
  presets: MappingPreset[];
  presetId: string;
  onChangePresetId: (id: string) => void;
  targetCharset: string;
  onChangeTargetCharset: (cs: string) => void;
  targetCollation: string;
  onChangeTargetCollation: (coll: string) => void;
  selectedTables: Record<string, TableMigrationSpec>;
  onChangeSelectedTables: (next: Record<string, TableMigrationSpec>) => void;
}

export function MappingAndSplitStep({
  sourceSchema,
  targetSchema,
  targetEngine,
  presets,
  presetId,
  onChangePresetId,
  targetCharset,
  onChangeTargetCharset,
  targetCollation,
  onChangeTargetCollation,
  selectedTables,
  onChangeSelectedTables,
}: MappingAndSplitStepProps) {
  const tableNames = Object.keys(selectedTables);
  const [activeTable, setActiveTable] = useState<string>(tableNames[0] ?? "");
  const [sampleInput, setSampleInput] = useState("Doe, John");
  const [mergeSamples, setMergeSamples] = useState<Record<string, string>>({});
  const [mergeSelection, setMergeSelection] = useState<string[]>([]);
  const [enableRegexCapture, setEnableRegexCapture] = useState(false);

  const currentTableName = selectedTables[activeTable]
    ? activeTable
    : tableNames[0] ?? "";
  const spec = currentTableName ? selectedTables[currentTableName] : undefined;
  const srcTable = sourceSchema?.namespaces
    .flatMap((ns) => ns.tables)
    .find((t) => t.name === currentTableName);

  const allTargetTables =
    targetSchema?.namespaces.flatMap((ns) => ns.tables) ?? [];
  const effectiveTargetTableName =
    spec?.target_table_name?.trim() || currentTableName;
  const targetTableObj = allTargetTables.find(
    (t) => t.name === effectiveTargetTableName
  );
  const targetColMap = new Map(
    (targetTableObj?.columns ?? []).map((c) => [c.name, c])
  );

  const isNarrowCharset = ["latin1", "ascii", "sql_ascii", "cp1252"].includes(
    targetCharset.trim().toLowerCase()
  );

  const updateSpec = (patch: Partial<TableMigrationSpec>) => {
    if (!currentTableName || !spec) return;
    onChangeSelectedTables({
      ...selectedTables,
      [currentTableName]: { ...spec, ...patch },
    });
  };

  const activeSourceColumns = (srcTable?.columns ?? []).filter(
    (c) =>
      !spec ||
      spec.included_columns.length === 0 ||
      spec.included_columns.includes(c.name)
  );

  const splitMap = new Map(
    (spec?.split_rules ?? []).map((r) => [r.source_column, r])
  );
  const mergeRules = spec?.merge_rules ?? [];
  const droppedByMerge = new Set(
    mergeRules
      .filter((m) => !m.keep_source_columns)
      .flatMap((m) => m.source_columns)
  );

  const addSplitRule = (sourceCol: string) => {
    if (!spec) return;
    const rule: ColumnSplitRule = {
      source_column: sourceCol,
      strategy: enableRegexCapture
        ? { mode: "regex_capture", pattern: "^([^,]+),\\s*(.+)$" }
        : { mode: "delimiter", delimiter: ", " },
      outputs: [
        { name: `${sourceCol}_part1`, target_type: "TEXT", is_nullable: true },
        { name: `${sourceCol}_part2`, target_type: "TEXT", is_nullable: true },
      ],
      keep_source_column: true,
    };
    updateSpec({ split_rules: [...spec.split_rules, rule] });
  };

  const updateSplitRule = (idx: number, nextRule: ColumnSplitRule) => {
    if (!spec) return;
    const copy = [...spec.split_rules];
    copy[idx] = nextRule;
    updateSpec({ split_rules: copy });
  };

  const removeSplitRule = (idx: number) => {
    if (!spec) return;
    updateSpec({
      split_rules: spec.split_rules.filter((_, i) => i !== idx),
    });
  };

  const createMergeRule = (cols: string[]) => {
    if (!spec || cols.length < 2) return;
    const baseName = `${cols[0]}_${cols[1]}_merged`;
    const rule: ColumnMergeRule = {
      source_columns: cols,
      target_column: baseName,
      target_type: "TEXT",
      is_nullable: true,
      separator: " ",
      skip_null_or_empty: true,
      keep_source_columns: true,
    };
    updateSpec({ merge_rules: [...mergeRules, rule] });
    setMergeSelection([]);
  };

  const handleMergeColumnClick = (colName: string) => {
    if (mergeSelection.length >= 2 && mergeSelection.includes(colName)) {
      createMergeRule(mergeSelection);
      return;
    }
    const next = mergeSelection.includes(colName)
      ? mergeSelection.filter((c) => c !== colName)
      : [...mergeSelection, colName];
    if (next.length >= 2) {
      createMergeRule(next);
    } else {
      setMergeSelection(next);
    }
  };

  const updateMergeRule = (idx: number, nextRule: ColumnMergeRule) => {
    if (!spec) return;
    const copy = [...mergeRules];
    copy[idx] = nextRule;
    updateSpec({ merge_rules: copy });
  };

  const removeMergeRule = (idx: number) => {
    if (!spec) return;
    updateSpec({
      merge_rules: mergeRules.filter((_, i) => i !== idx),
    });
  };

  const computeLivePreview = (rule: ColumnSplitRule): string[] => {
    if (rule.strategy.mode === "delimiter") {
      return sampleInput
        .split(rule.strategy.delimiter || ",")
        .slice(0, rule.outputs.length);
    }
    if (rule.strategy.mode === "char_slice") {
      return rule.strategy.ranges.map((r) =>
        sampleInput.slice(r.start, r.end ?? undefined)
      );
    }
    try {
      const re = new RegExp(rule.strategy.pattern);
      const m = re.exec(sampleInput);
      return rule.outputs.map((_, i) => m?.[i + 1] ?? "(no match)");
    } catch {
      return ["(invalid regex)"];
    }
  };

  const computeMergePreview = (rule: ColumnMergeRule): string => {
    const vals = rule.source_columns.map(
      (col, i) => mergeSamples[col] ?? `val${i + 1}`
    );
    if (!rule.skip_null_or_empty) {
      return vals.join(rule.separator);
    }
    const nonEmpty = vals.filter((v) => v.length > 0);
    return nonEmpty.length > 0 ? nonEmpty.join(rule.separator) : "(NULL)";
  };

  const mappedTargetNames = new Set<string>();
  for (const col of activeSourceColumns) {
    const split = splitMap.get(col.name);
    const keepSource =
      (split ? split.keep_source_column : true) &&
      !droppedByMerge.has(col.name);
    if (keepSource) {
      mappedTargetNames.add(spec?.column_renames?.[col.name]?.trim() || col.name);
    }
    if (split) {
      for (const o of split.outputs) mappedTargetNames.add(o.name);
    }
  }
  for (const mr of mergeRules) {
    if (mr.target_column.trim()) mappedTargetNames.add(mr.target_column.trim());
  }
  const unmappedExistingTargetCols = (targetTableObj?.columns ?? []).filter(
    (c) => !mappedTargetNames.has(c.name)
  );

  return (
    <div className="space-y-4">
      {/* Preset & Target Charset */}
      <div className="grid gap-4 md:grid-cols-3">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Type Mapping Preset (Tier 2)
          </label>
          <select
            value={presetId}
            onChange={(e) => onChangePresetId(e.target.value)}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white"
          >
            <option value="">Built-in Defaults Only (Tier 1)</option>
            {presets
              .filter(
                (p) =>
                  !sourceSchema ||
                  !targetEngine ||
                  (p.source_engine === sourceSchema.engine &&
                    p.target_engine === targetEngine)
              )
              .map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
          </select>
        </div>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Target Charset
          </label>
          <input
            type="text"
            value={targetCharset}
            onChange={(e) => onChangeTargetCharset(e.target.value)}
            placeholder={targetEngine === "postgres" ? "UTF8" : "utf8mb4"}
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-white"
          />
        </div>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
          <label className="block text-xs font-semibold uppercase tracking-wider text-slate-400">
            Target Collation
          </label>
          <input
            type="text"
            value={targetCollation}
            onChange={(e) => onChangeTargetCollation(e.target.value)}
            placeholder="Optional (e.g. utf8mb4_unicode_ci)"
            className="mt-2 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-white"
          />
        </div>
      </div>

      {isNarrowCharset && (
        <div className="flex items-center gap-2 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-3 text-xs text-amber-300">
          <AlertTriangle className="h-4 w-4 shrink-0" />
          Target charset "{targetCharset}" is narrower than Unicode (UTF-8/utf8mb4) and may cause character loss.
        </div>
      )}

      {/* Per-table editor */}
      <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 pb-3">
          <div className="flex flex-wrap gap-1.5">
            {tableNames.map((t) => (
              <button
                key={t}
                type="button"
                onClick={() => {
                  setActiveTable(t);
                  setMergeSelection([]);
                }}
                className={`rounded-lg px-3 py-1.5 font-mono text-xs transition ${
                  currentTableName === t
                    ? "bg-indigo-600 text-white"
                    : "bg-slate-800 text-slate-300 hover:bg-slate-700"
                }`}
              >
                {t}
                {selectedTables[t]?.target_table_name &&
                  selectedTables[t].target_table_name !== t && (
                    <span className="ml-1.5 text-[10px] text-indigo-200">
                      → {selectedTables[t].target_table_name}
                    </span>
                  )}
              </button>
            ))}
          </div>

          <label className="flex cursor-pointer items-center gap-2 rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-xs text-slate-200">
            <input
              type="checkbox"
              checked={enableRegexCapture}
              onChange={(e) => setEnableRegexCapture(e.target.checked)}
              className="h-3.5 w-3.5 rounded border-slate-600 bg-slate-900 text-indigo-600"
            />
            <span>Enable RegexCapture splitting</span>
          </label>
        </div>

        {srcTable && spec && (
          <div className="mt-4 space-y-5">
            {/* Source Table -> Target Table Mapping Header */}
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-slate-800 bg-slate-950/70 px-4 py-3">
              <div className="flex items-center gap-2 text-xs">
                <span className="rounded bg-slate-800 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wider text-slate-400">
                  Source Table
                </span>
                <span className="font-mono font-semibold text-white">
                  {srcTable.name}
                </span>
                <span className="text-slate-500">
                  ({formatNumber(activeSourceColumns.length)} cols)
                </span>
              </div>

              <ArrowRight className="h-4 w-4 text-indigo-400" />

              <div className="flex flex-wrap items-center gap-2 text-xs">
                <span className="rounded bg-indigo-500/20 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wider text-indigo-300">
                  Target Table
                </span>
                <input
                  type="text"
                  list={allTargetTables.length > 0 ? "step2-target-tables" : undefined}
                  value={spec.target_table_name ?? currentTableName}
                  onChange={(e) =>
                    updateSpec({ target_table_name: e.target.value })
                  }
                  placeholder={currentTableName}
                  className="w-48 rounded border border-slate-700 bg-slate-900 px-2.5 py-1 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                />
                {allTargetTables.length > 0 && (
                  <>
                    <datalist id="step2-target-tables">
                      {allTargetTables.map((t) => (
                        <option key={t.name} value={t.name} />
                      ))}
                    </datalist>
                    <select
                      value={targetTableObj ? targetTableObj.name : ""}
                      onChange={(e) => {
                        if (e.target.value) {
                          updateSpec({ target_table_name: e.target.value });
                        }
                      }}
                      className="rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs text-slate-300"
                    >
                      <option value="">
                        {targetTableObj
                          ? "Matched in target DB"
                          : "Pick existing target table..."}
                      </option>
                      {allTargetTables.map((t) => (
                        <option key={t.name} value={t.name}>
                          {t.name} ({formatNumber(t.columns.length)} cols)
                        </option>
                      ))}
                    </select>
                  </>
                )}
              </div>
            </div>

            {targetTableObj && (
              <datalist id="step2-target-columns">
                {targetTableObj.columns.map((c) => (
                  <option key={c.name} value={c.name} />
                ))}
              </datalist>
            )}

            {/* Side-by-Side Source & Target Tables */}
            <div className="grid gap-4 lg:grid-cols-2">
              {/* LEFT: Source Table Columns */}
              <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-3">
                <div className="mb-2 flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 pb-2">
                  <div>
                    <h4 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                      Source: <span className="font-mono text-white">{srcTable.name}</span>
                    </h4>
                    <p className="text-[11px] text-slate-500">
                      Select transforms, Split 1→N, or check/click Merge N→1
                    </p>
                  </div>

                  {mergeSelection.length > 0 && (
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={mergeSelection.length < 2}
                        onClick={() => createMergeRule(mergeSelection)}
                        className="inline-flex items-center gap-1 rounded bg-emerald-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-500 disabled:opacity-40"
                      >
                        <GitMerge className="h-3 w-3" />
                        Merge ({formatNumber(mergeSelection.length)})
                      </button>
                      <button
                        type="button"
                        onClick={() => setMergeSelection([])}
                        className="rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                      >
                        Cancel
                      </button>
                    </div>
                  )}
                </div>

                <div className="overflow-x-auto">
                  <table className="w-full text-left text-xs">
                    <thead>
                      <tr className="border-b border-slate-800 text-slate-400">
                        <th className="w-7 py-1.5 pr-2" title="Select for Merge">
                          <GitMerge className="h-3 w-3 text-slate-500" />
                        </th>
                        <th className="py-1.5 pr-2">Column</th>
                        <th className="py-1.5 pr-2">Type</th>
                        <th className="py-1.5 pr-2">Transforms</th>
                        <th className="py-1.5 text-right">Actions</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-800/60">
                      {activeSourceColumns.map((col) => {
                        const colTransforms =
                          spec.column_transforms[col.name] ?? [];
                        const isCheckedForMerge = mergeSelection.includes(
                          col.name
                        );
                        return (
                          <tr
                            key={col.name}
                            className={
                              isCheckedForMerge ? "bg-emerald-950/20" : undefined
                            }
                          >
                            <td className="py-2 pr-2 align-top">
                              <input
                                type="checkbox"
                                checked={isCheckedForMerge}
                                onChange={() =>
                                  setMergeSelection((prev) =>
                                    prev.includes(col.name)
                                      ? prev.filter((c) => c !== col.name)
                                      : [...prev, col.name]
                                  )
                                }
                                title="Select column for merge"
                                className="mt-0.5 h-3.5 w-3.5 rounded border-slate-600 bg-slate-900 text-emerald-500"
                              />
                            </td>
                            <td className="py-2 pr-2 align-top font-mono text-white">
                              <div className="max-w-[130px] truncate" title={col.name}>
                                {col.name}
                              </div>
                            </td>
                            <td className="py-2 pr-2 align-top font-mono text-[11px] text-slate-400">
                              <div className="max-w-[190px] break-all whitespace-normal" title={col.native_type}>
                                {col.native_type}
                              </div>
                            </td>
                            <td className="py-2 pr-2">
                              <div className="flex flex-wrap gap-1">
                                {ALL_TRANSFORMS.map((tr) => {
                                  const active = colTransforms.includes(
                                    tr.value
                                  );
                                  return (
                                    <button
                                      key={tr.value}
                                      type="button"
                                      onClick={() => {
                                        const next = active
                                          ? colTransforms.filter(
                                              (x) => x !== tr.value
                                            )
                                          : [...colTransforms, tr.value];
                                        updateSpec({
                                          column_transforms: {
                                            ...spec.column_transforms,
                                            [col.name]: next,
                                          },
                                        });
                                      }}
                                      className={`rounded px-1.5 py-0.5 text-[10px] transition ${
                                        active
                                          ? "bg-indigo-600/30 text-indigo-300 ring-1 ring-indigo-500/50"
                                          : "bg-slate-800 text-slate-400 hover:text-slate-200"
                                      }`}
                                    >
                                      {tr.label}
                                    </button>
                                  );
                                })}
                              </div>
                            </td>
                            <td className="py-2 align-top text-right whitespace-nowrap">
                              <div className="flex flex-col items-end gap-1">
                                <button
                                  type="button"
                                  onClick={() => addSplitRule(col.name)}
                                  className="inline-flex items-center gap-1 rounded border border-slate-700 px-2 py-1 text-[11px] text-slate-200 hover:bg-slate-800"
                                >
                                  <Scissors className="h-3 w-3" />
                                  Split
                                </button>
                                <button
                                  type="button"
                                  onClick={() => handleMergeColumnClick(col.name)}
                                  className={`inline-flex items-center gap-1 rounded border px-2 py-1 text-[11px] transition ${
                                    isCheckedForMerge
                                      ? "border-emerald-500/60 bg-emerald-500/20 text-emerald-300"
                                      : "border-slate-700 text-slate-200 hover:bg-slate-800"
                                  }`}
                                >
                                  <GitMerge className="h-3 w-3" />
                                  Merge
                                </button>
                              </div>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              </div>

              {/* RIGHT: Target Table Columns (Side-by-Side) */}
              <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-3">
                <div className="mb-2 flex items-center justify-between border-b border-slate-800 pb-2">
                  <div>
                    <h4 className="text-xs font-semibold uppercase tracking-wider text-indigo-300">
                      Target:{" "}
                      <span className="font-mono text-white">
                        {effectiveTargetTableName}
                      </span>
                    </h4>
                    <p className="text-[11px] text-slate-500">
                      Rename target columns or override Tier 3 types
                    </p>
                  </div>
                  {targetTableObj && (
                    <span className="rounded bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-300">
                      Existing Table ({formatNumber(targetTableObj.columns.length)} cols)
                    </span>
                  )}
                </div>

                <div className="overflow-x-auto">
                  <table className="w-full text-left text-xs">
                    <thead>
                      <tr className="border-b border-slate-800 text-slate-400">
                        <th className="py-1.5 pr-2">From Source</th>
                        <th className="py-1.5 pr-2">Target Column</th>
                        <th className="py-1.5">Target Type Override</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-800/60">
                      {activeSourceColumns.map((col) => {
                        const split = splitMap.get(col.name);
                        const keepSource =
                          (split ? split.keep_source_column : true) &&
                          !droppedByMerge.has(col.name);
                        const renamedVal =
                          spec.column_renames?.[col.name] ?? "";
                        const effectiveTargetCol =
                          renamedVal.trim() || col.name;
                        const existingTargetCol =
                          targetColMap.get(effectiveTargetCol);

                        return (
                          <Fragment key={col.name}>
                            {keepSource && (
                              <tr>
                                <td className="py-2 pr-2 font-mono text-[11px] text-slate-400">
                                  {col.name} →
                                </td>
                                <td className="py-2 pr-2">
                                  <input
                                    type="text"
                                    list={
                                      targetTableObj
                                        ? "step2-target-columns"
                                        : undefined
                                    }
                                    value={renamedVal}
                                    onChange={(e) => {
                                      const nextRenames = {
                                        ...(spec.column_renames ?? {}),
                                      };
                                      if (e.target.value.trim()) {
                                        nextRenames[col.name] = e.target.value;
                                      } else {
                                        delete nextRenames[col.name];
                                      }
                                      updateSpec({
                                        column_renames: nextRenames,
                                      });
                                    }}
                                    placeholder={col.name}
                                    className="w-full min-w-[120px] rounded border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
                                  />
                                </td>
                                <td className="py-2">
                                  <input
                                    type="text"
                                    value={
                                      spec.column_type_overrides[col.name] ?? ""
                                    }
                                    onChange={(e) => {
                                      const nextOv = {
                                        ...spec.column_type_overrides,
                                      };
                                      if (e.target.value.trim()) {
                                        nextOv[col.name] = e.target.value;
                                      } else {
                                        delete nextOv[col.name];
                                      }
                                      updateSpec({
                                        column_type_overrides: nextOv,
                                      });
                                    }}
                                    placeholder={
                                      existingTargetCol
                                        ? existingTargetCol.native_type
                                        : "Auto"
                                    }
                                    className="w-full min-w-[100px] rounded border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
                                  />
                                </td>
                              </tr>
                            )}

                            {split?.outputs.map((outCol, oIdx) => (
                              <tr
                                key={`tgt-split-${col.name}-${oIdx}`}
                                className="bg-indigo-950/15"
                              >
                                <td className="py-1.5 pr-2 font-mono text-[11px] text-indigo-300">
                                  {col.name} (split)
                                </td>
                                <td className="py-1.5 pr-2 font-mono text-xs text-white">
                                  {outCol.name}
                                </td>
                                <td className="py-1.5 font-mono text-[11px] text-slate-300">
                                  {outCol.target_type}
                                </td>
                              </tr>
                            ))}
                          </Fragment>
                        );
                      })}

                      {mergeRules.map((mr, mIdx) => (
                        <tr
                          key={`tgt-merge-${mIdx}`}
                          className="bg-emerald-950/15"
                        >
                          <td className="py-1.5 pr-2 font-mono text-[11px] text-emerald-300">
                            {mr.source_columns.join(" + ")}
                          </td>
                          <td className="py-1.5 pr-2 font-mono text-xs font-semibold text-white">
                            {mr.target_column}
                          </td>
                          <td className="py-1.5 font-mono text-[11px] text-slate-300">
                            {mr.target_type}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>

                {unmappedExistingTargetCols.length > 0 && (
                  <div className="mt-3 border-t border-slate-800 pt-2">
                    <div className="text-[11px] text-slate-500">
                      Other columns in existing target table{" "}
                      <span className="font-mono text-slate-400">
                        {effectiveTargetTableName}
                      </span>
                      :
                    </div>
                    <div className="mt-1 flex flex-wrap gap-1.5">
                      {unmappedExistingTargetCols.map((c) => (
                        <span
                          key={c.name}
                          className="rounded border border-slate-800 bg-slate-900 px-2 py-0.5 font-mono text-[10px] text-slate-400"
                        >
                          {c.name} ({c.native_type})
                        </span>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            </div>

            {/* Active Split Rules */}
            {spec.split_rules.length > 0 && (
              <div className="space-y-3 border-t border-slate-800 pt-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h4 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                    Column Split Rules ({formatNumber(spec.split_rules.length)})
                  </h4>
                  <div className="flex items-center gap-2">
                    <span className="text-[11px] text-slate-400">
                      Sample Input:
                    </span>
                    <input
                      type="text"
                      value={sampleInput}
                      onChange={(e) => setSampleInput(e.target.value)}
                      className="rounded border border-slate-700 bg-slate-950 px-2 py-1 font-mono text-xs text-white"
                    />
                  </div>
                </div>

                {spec.split_rules.map((rule, idx) => {
                  const preview = computeLivePreview(rule);
                  return (
                    <div
                      key={`${rule.source_column}-${idx}`}
                      className="space-y-2.5 rounded-lg border border-slate-800 bg-slate-950/70 p-3"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-xs font-semibold text-indigo-300">
                            {rule.source_column}
                          </span>
                          <select
                            value={rule.strategy.mode}
                            onChange={(e) => {
                              const m = e.target.value;
                              if (m === "delimiter") {
                                updateSplitRule(idx, {
                                  ...rule,
                                  strategy: {
                                    mode: "delimiter",
                                    delimiter: ", ",
                                  },
                                });
                              } else if (m === "char_slice") {
                                updateSplitRule(idx, {
                                  ...rule,
                                  strategy: {
                                    mode: "char_slice",
                                    ranges: [
                                      { start: 0, end: 3 },
                                      { start: 3, end: null },
                                    ],
                                  },
                                });
                              } else if (m === "regex_capture") {
                                updateSplitRule(idx, {
                                  ...rule,
                                  strategy: {
                                    mode: "regex_capture",
                                    pattern: "^([^,]+),\\s*(.+)$",
                                  },
                                });
                              }
                            }}
                            className="rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs text-white"
                          >
                            <option value="delimiter">Delimiter</option>
                            <option value="char_slice">UTF-8 Char Slice</option>
                            {enableRegexCapture && (
                              <option value="regex_capture">RegexCapture</option>
                            )}
                          </select>

                          {rule.strategy.mode === "delimiter" && (
                            <input
                              type="text"
                              value={rule.strategy.delimiter}
                              onChange={(e) =>
                                updateSplitRule(idx, {
                                  ...rule,
                                  strategy: {
                                    mode: "delimiter",
                                    delimiter: e.target.value,
                                  },
                                })
                              }
                              placeholder="Delimiter"
                              className="w-28 rounded border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-white"
                            />
                          )}

                          {rule.strategy.mode === "regex_capture" && (
                            <input
                              type="text"
                              value={rule.strategy.pattern}
                              onChange={(e) =>
                                updateSplitRule(idx, {
                                  ...rule,
                                  strategy: {
                                    mode: "regex_capture",
                                    pattern: e.target.value,
                                  },
                                })
                              }
                              placeholder="Regex with (groups)"
                              className="w-60 rounded border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-white"
                            />
                          )}

                          <label className="flex items-center gap-1.5 text-[11px] text-slate-300">
                            <input
                              type="checkbox"
                              checked={rule.keep_source_column}
                              onChange={(e) =>
                                updateSplitRule(idx, {
                                  ...rule,
                                  keep_source_column: e.target.checked,
                                })
                              }
                            />
                            Keep source column
                          </label>
                        </div>

                        <button
                          type="button"
                          onClick={() => removeSplitRule(idx)}
                          className="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-rose-400"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      <div className="grid gap-2 md:grid-cols-2">
                        {rule.outputs.map((outCol, oIdx) => (
                          <div
                            key={oIdx}
                            className="flex items-center gap-2 rounded border border-slate-800 bg-slate-900/70 px-2.5 py-1.5"
                          >
                            <input
                              type="text"
                              value={outCol.name}
                              onChange={(e) => {
                                const outs = [...rule.outputs];
                                outs[oIdx] = {
                                  ...outCol,
                                  name: e.target.value,
                                };
                                updateSplitRule(idx, {
                                  ...rule,
                                  outputs: outs,
                                });
                              }}
                              className="w-32 rounded border border-slate-700 bg-slate-950 px-2 py-1 font-mono text-xs text-white"
                            />
                            <input
                              type="text"
                              value={outCol.target_type}
                              onChange={(e) => {
                                const outs = [...rule.outputs];
                                outs[oIdx] = {
                                  ...outCol,
                                  target_type: e.target.value,
                                };
                                updateSplitRule(idx, {
                                  ...rule,
                                  outputs: outs,
                                });
                              }}
                              className="w-24 rounded border border-slate-700 bg-slate-950 px-2 py-1 font-mono text-xs text-slate-200"
                            />
                            <span className="truncate font-mono text-[11px] text-emerald-400">
                              → "{preview[oIdx] ?? ""}"
                            </span>
                          </div>
                        ))}
                      </div>

                      <button
                        type="button"
                        onClick={() =>
                          updateSplitRule(idx, {
                            ...rule,
                            outputs: [
                              ...rule.outputs,
                              {
                                name: `${rule.source_column}_part${
                                  rule.outputs.length + 1
                                }`,
                                target_type: "TEXT",
                                is_nullable: true,
                              },
                            ],
                          })
                        }
                        className="inline-flex items-center gap-1 text-[11px] text-indigo-400 hover:text-indigo-300"
                      >
                        <Plus className="h-3 w-3" /> Add output column
                      </button>
                    </div>
                  );
                })}
              </div>
            )}

            {/* Active Merge Rules */}
            {mergeRules.length > 0 && (
              <div className="space-y-3 border-t border-slate-800 pt-4">
                <h4 className="text-xs font-semibold uppercase tracking-wider text-emerald-300">
                  Column Merge Rules ({formatNumber(mergeRules.length)})
                </h4>

                {mergeRules.map((rule, idx) => {
                  const preview = computeMergePreview(rule);
                  const availableToAdd = activeSourceColumns.filter(
                    (c) => !rule.source_columns.includes(c.name)
                  );
                  return (
                    <div
                      key={`merge-${idx}`}
                      className="space-y-2.5 rounded-lg border border-emerald-500/30 bg-slate-950/70 p-3"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-xs font-semibold text-emerald-300">
                            {rule.source_columns.join(" + ")}
                          </span>
                          <ArrowRight className="h-3.5 w-3.5 text-slate-500" />
                          <input
                            type="text"
                            list={
                              targetTableObj
                                ? "step2-target-columns"
                                : undefined
                            }
                            value={rule.target_column}
                            onChange={(e) =>
                              updateMergeRule(idx, {
                                ...rule,
                                target_column: e.target.value,
                              })
                            }
                            placeholder="Target column"
                            className="w-40 rounded border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-white"
                          />
                          <input
                            type="text"
                            value={rule.target_type}
                            onChange={(e) =>
                              updateMergeRule(idx, {
                                ...rule,
                                target_type: e.target.value,
                              })
                            }
                            placeholder="TEXT"
                            className="w-28 rounded border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-slate-200"
                          />
                          <input
                            type="text"
                            value={rule.separator}
                            onChange={(e) =>
                              updateMergeRule(idx, {
                                ...rule,
                                separator: e.target.value,
                              })
                            }
                            placeholder="Separator"
                            title="Separator between merged values"
                            className="w-24 rounded border border-slate-700 bg-slate-900 px-2 py-1 font-mono text-xs text-white"
                          />
                          <label className="flex items-center gap-1.5 text-[11px] text-slate-300">
                            <input
                              type="checkbox"
                              checked={rule.skip_null_or_empty}
                              onChange={(e) =>
                                updateMergeRule(idx, {
                                  ...rule,
                                  skip_null_or_empty: e.target.checked,
                                })
                              }
                            />
                            Skip NULL/empty
                          </label>
                          <label className="flex items-center gap-1.5 text-[11px] text-slate-300">
                            <input
                              type="checkbox"
                              checked={rule.keep_source_columns}
                              onChange={(e) =>
                                updateMergeRule(idx, {
                                  ...rule,
                                  keep_source_columns: e.target.checked,
                                })
                              }
                            />
                            Keep source columns
                          </label>
                        </div>

                        <button
                          type="button"
                          onClick={() => removeMergeRule(idx)}
                          className="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-rose-400"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      <div className="flex flex-wrap items-center gap-2">
                        {rule.source_columns.map((sc, sIdx) => (
                          <div
                            key={sc}
                            className="flex items-center gap-1.5 rounded border border-slate-800 bg-slate-900/70 px-2 py-1 text-[11px]"
                          >
                            <span className="font-mono text-slate-300">
                              {sc}:
                            </span>
                            <input
                              type="text"
                              value={mergeSamples[sc] ?? `val${sIdx + 1}`}
                              onChange={(e) =>
                                setMergeSamples((prev) => ({
                                  ...prev,
                                  [sc]: e.target.value,
                                }))
                              }
                              className="w-24 rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 font-mono text-[11px] text-white"
                            />
                            {rule.source_columns.length > 2 && (
                              <button
                                type="button"
                                onClick={() =>
                                  updateMergeRule(idx, {
                                    ...rule,
                                    source_columns: rule.source_columns.filter(
                                      (c) => c !== sc
                                    ),
                                  })
                                }
                                className="text-slate-500 hover:text-rose-400"
                                title="Remove column from merge"
                              >
                                ×
                              </button>
                            )}
                          </div>
                        ))}

                        {availableToAdd.length > 0 && (
                          <select
                            value=""
                            onChange={(e) => {
                              if (!e.target.value) return;
                              updateMergeRule(idx, {
                                ...rule,
                                source_columns: [
                                  ...rule.source_columns,
                                  e.target.value,
                                ],
                              });
                            }}
                            className="rounded border border-slate-700 bg-slate-900 px-2 py-1 text-[11px] text-indigo-300"
                          >
                            <option value="">+ Add column...</option>
                            {availableToAdd.map((c) => (
                              <option key={c.name} value={c.name}>
                                {c.name}
                              </option>
                            ))}
                          </select>
                        )}

                        <span className="ml-auto font-mono text-[11px] text-emerald-400">
                          → "{preview}"
                        </span>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
