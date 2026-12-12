import type {
  EngineKind,
  ForeignKeyDef,
  NormalizedSchema,
  NormalizedTable,
} from "../../types/api";

export type JoinType = "INNER JOIN" | "LEFT JOIN" | "RIGHT JOIN";
export type SetOperator = "UNION" | "UNION ALL" | "INTERSECT" | "EXCEPT";
export type AggregateFunc = "" | "COUNT" | "SUM" | "AVG" | "MIN" | "MAX";

export interface ColumnConfig {
  aggregate: AggregateFunc;
  alias: string;
}

export interface FkEdge {
  id: string;
  direction: "outgoing" | "incoming";
  fkName: string;
  fromTable: NormalizedTable;
  toTable: NormalizedTable;
  fromColumns: string[];
  toColumns: string[];
}

export interface ConnectedTableOption {
  table: NormalizedTable;
  edges: FkEdge[];
}

export interface SelectedTableNode {
  id: string;
  alias: string;
  table: NormalizedTable;
  selectedColumns: string[];
  columnConfigs?: Record<string, ColumnConfig>;
  joinType: JoinType;
  edge: FkEdge | null;
}

export interface QueryBlockSpec {
  id: string;
  label: string;
  setOperator: SetOperator;
  nodes: SelectedTableNode[];
  distinct: boolean;
  whereClause: string;
  groupByClause: string;
  havingClause: string;
}

export interface SqlBuildOptions {
  whereClause?: string;
  orderByClause?: string;
  limit?: number;
}

export interface GlobalSqlOptions {
  orderByClause?: string;
  limit?: number;
}

export function tableKey(schema: string, name: string): string {
  return `${schema}.${name}`;
}

export function quoteIdent(engine: EngineKind, name: string): string {
  if (engine === "mysql" || engine === "mariadb") {
    return `\`${name.replace(/`/g, "``")}\``;
  }
  return `"${name.replace(/"/g, '""')}"`;
}

export function quoteTableRef(engine: EngineKind, table: NormalizedTable): string {
  if (table.schema && table.schema !== "main" && engine === "postgres") {
    return `${quoteIdent(engine, table.schema)}.${quoteIdent(engine, table.name)}`;
  }
  return quoteIdent(engine, table.name);
}

function fkMatchesTarget(fk: ForeignKeyDef, target: NormalizedTable): boolean {
  if (fk.referenced_table !== target.name) {
    return false;
  }
  if (fk.referenced_schema && target.schema) {
    return fk.referenced_schema === target.schema;
  }
  return true;
}

export function getAllTables(schema: NormalizedSchema | undefined): NormalizedTable[] {
  if (!schema) return [];
  return schema.namespaces.flatMap((ns) => ns.tables);
}

/**
 * Returns all unselected tables in `schema` that have at least one foreign key
 * connection (outgoing or incoming) to any table in `selectedNodes`.
 */
export function findConnectedTables(
  schema: NormalizedSchema | undefined,
  selectedNodes: SelectedTableNode[]
): ConnectedTableOption[] {
  if (!schema || selectedNodes.length === 0) {
    return [];
  }

  const allTables = getAllTables(schema);
  const selectedKeys = new Set(
    selectedNodes.map((n) => tableKey(n.table.schema, n.table.name))
  );

  const results: ConnectedTableOption[] = [];

  for (const candidate of allTables) {
    const candKey = tableKey(candidate.schema, candidate.name);
    if (selectedKeys.has(candKey)) {
      continue;
    }

    const edges: FkEdge[] = [];

    for (const sel of selectedNodes) {
      const selKey = tableKey(sel.table.schema, sel.table.name);

      // Outgoing FK: selected table -> candidate table
      for (const fk of sel.table.foreign_keys) {
        if (fkMatchesTarget(fk, candidate) && fk.columns.length > 0 && fk.columns.length === fk.referenced_columns.length) {
          edges.push({
            id: `out:${fk.name}:${selKey}->${candKey}:${fk.columns.join(",")}`,
            direction: "outgoing",
            fkName: fk.name,
            fromTable: sel.table,
            toTable: candidate,
            fromColumns: fk.columns,
            toColumns: fk.referenced_columns,
          });
        }
      }

      // Incoming FK: candidate table -> selected table
      for (const fk of candidate.foreign_keys) {
        if (fkMatchesTarget(fk, sel.table) && fk.columns.length > 0 && fk.columns.length === fk.referenced_columns.length) {
          edges.push({
            id: `in:${fk.name}:${candKey}->${selKey}:${fk.columns.join(",")}`,
            direction: "incoming",
            fkName: fk.name,
            fromTable: sel.table,
            toTable: candidate,
            fromColumns: fk.referenced_columns,
            toColumns: fk.columns,
          });
        }
      }
    }

    if (edges.length > 0) {
      results.push({ table: candidate, edges });
    }
  }

  return results;
}

/**
 * Removes the node at `removeIndex` and any downstream nodes whose FK edge
 * depended on a removed table, then re-assigns sequential aliases (t1, t2, ...).
 */
export function removeTableAndPrune(
  nodes: SelectedTableNode[],
  removeIndex: number
): SelectedTableNode[] {
  if (removeIndex <= 0) {
    return [];
  }

  const kept: SelectedTableNode[] = [];
  const keptKeys = new Set<string>();

  for (let i = 0; i < nodes.length; i++) {
    if (i === removeIndex) {
      continue;
    }
    const node = nodes[i]!;
    if (i === 0) {
      kept.push(node);
      keptKeys.add(tableKey(node.table.schema, node.table.name));
      continue;
    }

    if (
      node.edge &&
      keptKeys.has(tableKey(node.edge.fromTable.schema, node.edge.fromTable.name))
    ) {
      kept.push(node);
      keptKeys.add(tableKey(node.table.schema, node.table.name));
    }
  }

  return kept.map((node, idx) => ({
    ...node,
    alias: `t${idx + 1}`,
  }));
}

export function buildBlockSql(
  engine: EngineKind,
  block: Pick<
    QueryBlockSpec,
    "nodes" | "distinct" | "whereClause" | "groupByClause" | "havingClause"
  >
): string {
  const { nodes } = block;
  if (nodes.length === 0) {
    return "";
  }

  const aliasByTableKey = new Map<string, string>();
  for (const node of nodes) {
    aliasByTableKey.set(tableKey(node.table.schema, node.table.name), node.alias);
  }

  const selectCols: string[] = [];
  const usedOutputNames = new Set<string>();
  for (const node of nodes) {
    for (const col of node.selectedColumns) {
      const colRef = `${node.alias}.${quoteIdent(engine, col)}`;
      const cfg = node.columnConfigs?.[col];
      const expr = cfg?.aggregate ? `${cfg.aggregate}(${colRef})` : colRef;
      const explicitAlias = cfg?.alias?.trim();
      if (explicitAlias) {
        usedOutputNames.add(explicitAlias);
        selectCols.push(`${expr} AS ${quoteIdent(engine, explicitAlias)}`);
      } else if (!cfg?.aggregate && usedOutputNames.has(col)) {
        const autoAlias = `${node.alias}_${col}`;
        usedOutputNames.add(autoAlias);
        selectCols.push(`${expr} AS ${quoteIdent(engine, autoAlias)}`);
      } else {
        if (!cfg?.aggregate) {
          usedOutputNames.add(col);
        }
        selectCols.push(expr);
      }
    }
  }

  const selectClause =
    selectCols.length > 0 ? selectCols.join(",\n  ") : `${nodes[0]!.alias}.*`;
  const distinctKw = block.distinct ? " DISTINCT" : "";

  const base = nodes[0]!;
  const lines: string[] = [
    `SELECT${distinctKw}`,
    `  ${selectClause}`,
    `FROM ${quoteTableRef(engine, base.table)} AS ${base.alias}`,
  ];

  for (let i = 1; i < nodes.length; i++) {
    const node = nodes[i]!;
    if (!node.edge) continue;

    const fromKey = tableKey(node.edge.fromTable.schema, node.edge.fromTable.name);
    const fromAlias = aliasByTableKey.get(fromKey) ?? "t1";

    const onConditions = node.edge.fromColumns.map((fromCol, idx) => {
      const toCol = node.edge!.toColumns[idx]!;
      return `${fromAlias}.${quoteIdent(engine, fromCol)} = ${node.alias}.${quoteIdent(engine, toCol)}`;
    });

    lines.push(
      `${node.joinType} ${quoteTableRef(engine, node.table)} AS ${node.alias} ON ${onConditions.join(" AND ")}`
    );
  }

  const whereClause = block.whereClause.trim();
  if (whereClause) {
    lines.push(`WHERE ${whereClause}`);
  }

  const groupByClause = block.groupByClause.trim();
  if (groupByClause) {
    lines.push(`GROUP BY ${groupByClause}`);
  }

  const havingClause = block.havingClause.trim();
  if (havingClause) {
    lines.push(`HAVING ${havingClause}`);
  }

  return lines.join("\n");
}

export function buildMultiTableJoinSql(
  engine: EngineKind,
  nodes: SelectedTableNode[],
  options: SqlBuildOptions = {}
): string {
  const body = buildBlockSql(engine, {
    nodes,
    distinct: false,
    whereClause: options.whereClause ?? "",
    groupByClause: "",
    havingClause: "",
  });
  if (!body) return "";

  const lines = [body];
  const orderByClause = options.orderByClause?.trim();
  if (orderByClause) {
    lines.push(`ORDER BY ${orderByClause}`);
  }
  if (options.limit && options.limit > 0) {
    lines.push(`LIMIT ${options.limit}`);
  }
  return `${lines.join("\n")};`;
}

export function buildAdvancedSql(
  engine: EngineKind,
  blocks: QueryBlockSpec[],
  globalOptions: GlobalSqlOptions = {}
): string {
  const activeBlocks = blocks.filter((b) => b.nodes.length > 0);
  if (activeBlocks.length === 0) {
    return "";
  }

  const parts: string[] = [];
  activeBlocks.forEach((block, idx) => {
    const sql = buildBlockSql(engine, block);
    if (!sql) return;
    if (idx > 0) {
      parts.push(block.setOperator);
    }
    parts.push(sql);
  });

  const orderByClause = globalOptions.orderByClause?.trim();
  if (orderByClause) {
    parts.push(`ORDER BY ${orderByClause}`);
  }

  if (globalOptions.limit && globalOptions.limit > 0) {
    parts.push(`LIMIT ${globalOptions.limit}`);
  }

  return `${parts.join("\n")};`;
}
