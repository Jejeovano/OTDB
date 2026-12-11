import { useMemo } from "react";
import CodeMirror from "@uiw/react-codemirror";
import { MySQL, PostgreSQL, SQLite, sql } from "@codemirror/lang-sql";
import { keymap } from "@codemirror/view";
import { Prec } from "@codemirror/state";
import type { EngineKind, NormalizedSchema } from "../../types/api";

interface SqlCodeEditorProps {
  value: string;
  onChange: (value: string) => void;
  onSelectionChange: (selectedText: string) => void;
  onExecute: (selectedOnly: boolean) => void;
  engine: EngineKind;
  schema: NormalizedSchema | undefined;
}

export function SqlCodeEditor({
  value,
  onChange,
  onSelectionChange,
  onExecute,
  engine,
  schema,
}: SqlCodeEditorProps) {
  const sqlExtension = useMemo(() => {
    const dialect =
      engine === "postgres"
        ? PostgreSQL
        : engine === "sqlite"
          ? SQLite
          : MySQL;

    const schemaMap: Record<string, string[]> = {};
    if (schema) {
      for (const ns of schema.namespaces) {
        for (const tbl of ns.tables) {
          const colNames = tbl.columns.map((c) => c.name);
          schemaMap[tbl.name] = colNames;
          if (ns.name) {
            schemaMap[`${ns.name}.${tbl.name}`] = colNames;
          }
        }
      }
    }

    return sql({
      dialect,
      schema: schemaMap,
      upperCaseKeywords: true,
    });
  }, [engine, schema]);

  const runKeymap = useMemo(
    () =>
      Prec.highest(
        keymap.of([
          {
            key: "Mod-Enter",
            run: (view) => {
              const sel = view.state.selection.main;
              const hasSelection = sel.from !== sel.to;
              onExecute(hasSelection);
              return true;
            },
          },
        ])
      ),
    [onExecute]
  );

  return (
    <div className="h-full w-full overflow-hidden rounded-lg border border-slate-800 bg-slate-950">
      <CodeMirror
        value={value}
        height="100%"
        theme="dark"
        extensions={[sqlExtension, runKeymap]}
        onChange={onChange}
        onUpdate={(update) => {
          if (update.selectionSet || update.docChanged) {
            const sel = update.state.selection.main;
            const text =
              sel.from !== sel.to
                ? update.state.sliceDoc(sel.from, sel.to)
                : "";
            onSelectionChange(text);
          }
        }}
        basicSetup={{
          lineNumbers: true,
          highlightActiveLine: true,
          autocompletion: true,
          bracketMatching: true,
          foldGutter: true,
        }}
        className="h-full text-[13px]"
      />
    </div>
  );
}
