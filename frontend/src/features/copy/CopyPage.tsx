import { useQuery } from "@tanstack/react-query";
import { Copy, GitCompare } from "lucide-react";
import { useState } from "react";
import { PageHeader } from "../../components/layout/PageHeader";
import { api } from "../../lib/apiClient";
import { SameEngineCloneWizard } from "./SameEngineCloneWizard";
import { SchemaDiffPanel } from "./SchemaDiffPanel";

export function CopyPage() {
  const [tab, setTab] = useState<"clone" | "diff">("clone");

  const connectionsQuery = useQuery({
    queryKey: ["connections", "tested"],
    queryFn: api.listTestedConnections,
  });
  const connections = connectionsQuery.data ?? [];

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={Copy}
        title="Same-Engine Copy & Schema Diff"
        subtitle="Clone databases within the same engine family or generate CREATE/ALTER synchronization scripts"
      />

      <div className="flex items-center gap-2 border-b border-slate-800 bg-slate-900/40 px-6 py-2.5">
        <button
          type="button"
          onClick={() => setTab("clone")}
          className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
            tab === "clone"
              ? "bg-indigo-600 text-white"
              : "bg-slate-800/70 text-slate-300 hover:text-white"
          }`}
        >
          <Copy className="h-3.5 w-3.5" />
          Same-Engine Clone
        </button>
        <button
          type="button"
          onClick={() => setTab("diff")}
          className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
            tab === "diff"
              ? "bg-indigo-600 text-white"
              : "bg-slate-800/70 text-slate-300 hover:text-white"
          }`}
        >
          <GitCompare className="h-3.5 w-3.5" />
          Schema Diff & Sync
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-6">
        {tab === "clone" ? (
          <SameEngineCloneWizard connections={connections} />
        ) : (
          <SchemaDiffPanel connections={connections} />
        )}
      </div>
    </div>
  );
}
