import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { BrowserRouter, Navigate, Route, Routes } from "react-router";
import { AppShell } from "./components/layout/AppShell";
import { LockProvider } from "./features/lock/LockContext";
import "./index.css";

const AnalyzePage = lazy(() =>
  import("./features/analysis/AnalyzePage").then((m) => ({ default: m.AnalyzePage }))
);
const OptimizePage = lazy(() =>
  import("./features/analysis/OptimizePage").then((m) => ({ default: m.OptimizePage }))
);
const RedundancyPage = lazy(() =>
  import("./features/analysis/RedundancyPage").then((m) => ({ default: m.RedundancyPage }))
);
const BackupPage = lazy(() =>
  import("./features/backups/BackupPage").then((m) => ({ default: m.BackupPage }))
);
const RestorePage = lazy(() =>
  import("./features/backups/RestorePage").then((m) => ({ default: m.RestorePage }))
);
const ConnectionsPage = lazy(() =>
  import("./features/connections/ConnectionsPage").then((m) => ({ default: m.ConnectionsPage }))
);
const ComparePage = lazy(() =>
  import("./features/compare/ComparePage").then((m) => ({ default: m.ComparePage }))
);
const CopyPage = lazy(() =>
  import("./features/copy/CopyPage").then((m) => ({ default: m.CopyPage }))
);
const JobsHistoryPage = lazy(() =>
  import("./features/jobs/JobsHistoryPage").then((m) => ({ default: m.JobsHistoryPage }))
);
const MigratePage = lazy(() =>
  import("./features/migrate/MigratePage").then((m) => ({ default: m.MigratePage }))
);
const AdvancedSqlQueryPage = lazy(() =>
  import("./features/query/AdvancedSqlQueryPage").then((m) => ({
    default: m.AdvancedSqlQueryPage,
  }))
);
const MagicQueryPage = lazy(() =>
  import("./features/query/MagicQueryPage").then((m) => ({ default: m.MagicQueryPage }))
);
const SqlWorkspacePage = lazy(() =>
  import("./features/query/SqlWorkspacePage").then((m) => ({ default: m.SqlWorkspacePage }))
);

const routeFallback = (
  <div className="flex h-full items-center justify-center text-xs text-slate-400">
    Loading workspace...
  </div>
);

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
          <Suspense fallback={routeFallback}>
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
          </Suspense>
        </BrowserRouter>
      </LockProvider>
    </QueryClientProvider>
  </StrictMode>
);
