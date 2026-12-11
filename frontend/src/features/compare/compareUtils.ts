import type {
  IndexDef,
  NormalizedColumn,
  NormalizedSchema,
  NormalizedTable,
} from "../../types/api";

export type CompareStatus =
  | "matched"
  | "modified"
  | "missing_in_target"
  | "extra_in_target";

export type ColumnDiffField =
  | "type"
  | "nullable"
  | "auto_increment"
  | "unsigned"
  | "default"
  | "length"
  | "precision"
  | "charset"
  | "collation";

export interface ColumnComparison {
  name: string;
  status: CompareStatus;
  source: NormalizedColumn | null;
  target: NormalizedColumn | null;
  diffs: ColumnDiffField[];
  sourceIndexes: IndexDef[];
  targetIndexes: IndexDef[];
}

export interface IndexComparison {
  name: string;
  status: CompareStatus;
  source: IndexDef | null;
  target: IndexDef | null;
  diffs: string[];
}

export interface TableComparison {
  key: string;
  tableName: string;
  sourceSchema: string | null;
  targetSchema: string | null;
  status: CompareStatus;
  source: NormalizedTable | null;
  target: NormalizedTable | null;
  sourceColCount: number | null;
  targetColCount: number | null;
  colCountDiff: boolean;
  sourceRowCount: number | null;
  targetRowCount: number | null;
  rowCountDiff: boolean;
  sourceAutoIncrement: number | null;
  targetAutoIncrement: number | null;
  autoIncrementDiff: boolean;
  sourceAutoIncrementCols: string[];
  targetAutoIncrementCols: string[];
  sourceIndexCount: number | null;
  targetIndexCount: number | null;
  indexDiff: boolean;
  columns: ColumnComparison[];
  indexes: IndexComparison[];
  diffReasons: string[];
}

export interface SchemaComparisonSummary {
  totalSourceTables: number;
  totalTargetTables: number;
  matchedCount: number;
  modifiedCount: number;
  missingInTargetCount: number;
  extraInTargetCount: number;
  totalSourceRows: number;
  totalTargetRows: number;
  tables: TableComparison[];
}

function buildTableMap(schema: NormalizedSchema): Map<string, NormalizedTable> {
  const allTables: NormalizedTable[] = [];
  for (const ns of schema.namespaces) {
    for (const t of ns.tables) {
      allTables.push(t);
    }
  }

  const nameCounts = new Map<string, number>();
  for (const t of allTables) {
    nameCounts.set(t.name, (nameCounts.get(t.name) ?? 0) + 1);
  }

  const map = new Map<string, NormalizedTable>();
  for (const t of allTables) {
    const hasDuplicates = (nameCounts.get(t.name) ?? 0) > 1;
    const key = hasDuplicates && t.schema ? `${t.schema}.${t.name}` : t.name;
    map.set(key, t);
  }
  return map;
}

function normalizeStr(val: string | null | undefined): string {
  return (val ?? "").trim().toLowerCase();
}

function compareColumnPair(
  src: NormalizedColumn | null,
  dst: NormalizedColumn | null,
  srcIndexes: IndexDef[],
  dstIndexes: IndexDef[]
): ColumnComparison {
  if (src && !dst) {
    return {
      name: src.name,
      status: "missing_in_target",
      source: src,
      target: null,
      diffs: [],
      sourceIndexes: srcIndexes,
      targetIndexes: [],
    };
  }
  if (!src && dst) {
    return {
      name: dst.name,
      status: "extra_in_target",
      source: null,
      target: dst,
      diffs: [],
      sourceIndexes: [],
      targetIndexes: dstIndexes,
    };
  }

  const s = src!;
  const d = dst!;
  const diffs: ColumnDiffField[] = [];

  if (normalizeStr(s.native_type) !== normalizeStr(d.native_type)) {
    diffs.push("type");
  }
  if (s.is_nullable !== d.is_nullable) {
    diffs.push("nullable");
  }
  if (s.is_auto_increment !== d.is_auto_increment) {
    diffs.push("auto_increment");
  }
  if (s.is_unsigned !== d.is_unsigned) {
    diffs.push("unsigned");
  }
  if (normalizeStr(s.default_expr) !== normalizeStr(d.default_expr)) {
    diffs.push("default");
  }
  if ((s.max_length ?? null) !== (d.max_length ?? null)) {
    diffs.push("length");
  }
  if (
    (s.numeric_precision ?? null) !== (d.numeric_precision ?? null) ||
    (s.numeric_scale ?? null) !== (d.numeric_scale ?? null)
  ) {
    diffs.push("precision");
  }
  if (normalizeStr(s.charset) !== normalizeStr(d.charset)) {
    diffs.push("charset");
  }
  if (normalizeStr(s.collation) !== normalizeStr(d.collation)) {
    diffs.push("collation");
  }

  return {
    name: s.name,
    status: diffs.length > 0 ? "modified" : "matched",
    source: s,
    target: d,
    diffs,
    sourceIndexes: srcIndexes,
    targetIndexes: dstIndexes,
  };
}

function compareIndexes(
  srcIndexes: IndexDef[],
  dstIndexes: IndexDef[]
): IndexComparison[] {
  const srcMap = new Map(srcIndexes.map((idx) => [idx.name, idx]));
  const dstMap = new Map(dstIndexes.map((idx) => [idx.name, idx]));
  const allNames = Array.from(
    new Set([...srcIndexes.map((i) => i.name), ...dstIndexes.map((i) => i.name)])
  ).sort();

  return allNames.map((name) => {
    const s = srcMap.get(name) ?? null;
    const d = dstMap.get(name) ?? null;
    if (s && !d) {
      return {
        name,
        status: "missing_in_target",
        source: s,
        target: null,
        diffs: ["Missing in target"],
      };
    }
    if (!s && d) {
      return {
        name,
        status: "extra_in_target",
        source: null,
        target: d,
        diffs: ["Extra in target"],
      };
    }
    const diffs: string[] = [];
    if (s!.columns.join(",") !== d!.columns.join(",")) {
      diffs.push("Columns differ");
    }
    if (s!.is_unique !== d!.is_unique) {
      diffs.push("Uniqueness differs");
    }
    if (s!.is_primary !== d!.is_primary) {
      diffs.push("Primary flag differs");
    }
    if (normalizeStr(s!.index_type) !== normalizeStr(d!.index_type)) {
      diffs.push("Index type differs");
    }
    return {
      name,
      status: diffs.length > 0 ? "modified" : "matched",
      source: s,
      target: d,
      diffs,
    };
  });
}

function indexesForColumn(indexes: IndexDef[], colName: string): IndexDef[] {
  return indexes.filter((idx) => idx.columns.includes(colName));
}

/**
 * Compares two NormalizedSchema objects side-by-side across tables, columns,
 * row count estimates, auto-increment state, and indexes.
 */
export function compareSchemas(
  source: NormalizedSchema,
  target: NormalizedSchema
): SchemaComparisonSummary {
  const srcMap = buildTableMap(source);
  const dstMap = buildTableMap(target);

  const allKeys = Array.from(new Set([...srcMap.keys(), ...dstMap.keys()])).sort();

  let matchedCount = 0;
  let modifiedCount = 0;
  let missingInTargetCount = 0;
  let extraInTargetCount = 0;
  let totalSourceRows = 0;
  let totalTargetRows = 0;

  const tables: TableComparison[] = allKeys.map((key) => {
    const src = srcMap.get(key) ?? null;
    const dst = dstMap.get(key) ?? null;

    if (src?.row_count_estimate != null) {
      totalSourceRows += src.row_count_estimate;
    }
    if (dst?.row_count_estimate != null) {
      totalTargetRows += dst.row_count_estimate;
    }

    const srcCols = src?.columns ?? [];
    const dstCols = dst?.columns ?? [];
    const srcIdx = src?.indexes ?? [];
    const dstIdx = dst?.indexes ?? [];

    const srcColMap = new Map(srcCols.map((c) => [c.name, c]));
    const dstColMap = new Map(dstCols.map((c) => [c.name, c]));

    const orderedColNames = [
      ...srcCols.map((c) => c.name),
      ...dstCols.filter((c) => !srcColMap.has(c.name)).map((c) => c.name),
    ];

    const columns = orderedColNames.map((colName) =>
      compareColumnPair(
        srcColMap.get(colName) ?? null,
        dstColMap.get(colName) ?? null,
        indexesForColumn(srcIdx, colName),
        indexesForColumn(dstIdx, colName)
      )
    );

    const indexes = compareIndexes(srcIdx, dstIdx);

    const sourceColCount = src ? srcCols.length : null;
    const targetColCount = dst ? dstCols.length : null;
    const colCountDiff =
      sourceColCount !== null &&
      targetColCount !== null &&
      sourceColCount !== targetColCount;

    const sourceRowCount = src?.row_count_estimate ?? null;
    const targetRowCount = dst?.row_count_estimate ?? null;
    const rowCountDiff =
      sourceRowCount !== null &&
      targetRowCount !== null &&
      sourceRowCount !== targetRowCount;

    const sourceAutoIncrement = src?.auto_increment_value ?? null;
    const targetAutoIncrement = dst?.auto_increment_value ?? null;
    const sourceAutoIncrementCols = srcCols
      .filter((c) => c.is_auto_increment)
      .map((c) => c.name);
    const targetAutoIncrementCols = dstCols
      .filter((c) => c.is_auto_increment)
      .map((c) => c.name);

    const autoIncrementDiff =
      (sourceAutoIncrement !== null &&
        targetAutoIncrement !== null &&
        sourceAutoIncrement !== targetAutoIncrement) ||
      (src !== null &&
        dst !== null &&
        sourceAutoIncrementCols.join(",") !== targetAutoIncrementCols.join(","));

    const sourceIndexCount = src ? srcIdx.length : null;
    const targetIndexCount = dst ? dstIdx.length : null;
    const indexDiff = indexes.some((i) => i.status !== "matched");

    const diffReasons: string[] = [];
    let status: CompareStatus;

    if (src && !dst) {
      status = "missing_in_target";
      missingInTargetCount++;
      diffReasons.push("Table missing in target");
    } else if (!src && dst) {
      status = "extra_in_target";
      extraInTargetCount++;
      diffReasons.push("Extra table in target");
    } else {
      const hasColDiff = columns.some((c) => c.status !== "matched");
      if (colCountDiff) diffReasons.push("Column count");
      if (hasColDiff) diffReasons.push("Column definitions");
      if (rowCountDiff) diffReasons.push("Row count");
      if (autoIncrementDiff) diffReasons.push("Auto increment");
      if (indexDiff) diffReasons.push("Indexes");

      if (diffReasons.length > 0) {
        status = "modified";
        modifiedCount++;
      } else {
        status = "matched";
        matchedCount++;
      }
    }

    return {
      key,
      tableName: src?.name ?? dst?.name ?? key,
      sourceSchema: src?.schema ?? null,
      targetSchema: dst?.schema ?? null,
      status,
      source: src,
      target: dst,
      sourceColCount,
      targetColCount,
      colCountDiff,
      sourceRowCount,
      targetRowCount,
      rowCountDiff,
      sourceAutoIncrement,
      targetAutoIncrement,
      autoIncrementDiff,
      sourceAutoIncrementCols,
      targetAutoIncrementCols,
      sourceIndexCount,
      targetIndexCount,
      indexDiff,
      columns,
      indexes,
      diffReasons,
    };
  });

  return {
    totalSourceTables: srcMap.size,
    totalTargetTables: dstMap.size,
    matchedCount,
    modifiedCount,
    missingInTargetCount,
    extraInTargetCount,
    totalSourceRows,
    totalTargetRows,
    tables,
  };
}
