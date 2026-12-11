import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { BrowserRouter, Navigate, Route, Routes } from "react-router";
import { AppShell } from "./components/layout/AppShell";
import { LockProvider } from "./features/lock/LockContext";
import { AnalyzePage } from "./features/analysis/AnalyzePage";
import { OptimizePage } from "./features/analysis/OptimizePage";
import { RedundancyPage } from "./features/analysis/RedundancyPage";
import { BackupPage } from "./features/backups/BackupPage";
import { RestorePage } from "./features/backups/RestorePage";
import { ConnectionsPage } from "./features/connections/ConnectionsPage";
import { ComparePage } from "./features/compare/ComparePage";
import { CopyPage } from "./features/copy/CopyPage";
import { JobsHistoryPage } from "./features/jobs/JobsHistoryPage";
import { MigratePage } from "./features/migrate/MigratePage";
import { AdvancedSqlQueryPage } from "./features/query/AdvancedSqlQueryPage";
import { MagicQueryPage } from "./features/query/MagicQueryPage";
import { SqlWorkspacePage } from "./features/query/SqlWorkspacePage";
import "./index.css";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 10_000,
      refetchOnWindowFocus: false,
    },
  },
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <LockProvider>
        <BrowserRouter>
        <Routes>
          <Route element={<AppShell />}>
            <Route index element={<Navigate to="/connections" replace />} />
            <Route path="/connections" element={<ConnectionsPage />} />
            <Route path="/compare" element={<ComparePage />} />
            <Route path="/query" element={<SqlWorkspacePage />} />
            <Route path="/magic-query" element={<MagicQueryPage />} />
            <Route path="/advanced-query" element={<AdvancedSqlQueryPage />} />
            <Route path="/migrate" element={<MigratePage />} />
            <Route path="/copy" element={<CopyPage />} />
            <Route path="/backup" element={<BackupPage />} />
            <Route path="/restore" element={<RestorePage />} />
            <Route path="/backups" element={<Navigate to="/backup" replace />} />
            <Route path="/analyze" element={<AnalyzePage />} />
            <Route path="/redundancy" element={<RedundancyPage />} />
            <Route path="/optimize" element={<OptimizePage />} />
            <Route path="/jobs" element={<JobsHistoryPage />} />
          </Route>
        </Routes>
      </BrowserRouter>
      </LockProvider>
    </QueryClientProvider>
  </StrictMode>
);
