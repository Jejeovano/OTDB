import { createContext, useContext, useEffect, useMemo, useRef, useState } from "react";
import { NavLink, Outlet, useNavigate } from "react-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  AlertTriangle,
  Archive,
  ArrowLeftRight,
  BarChart3,
  Copy,
  Database,
  GitBranch,
  GitCompare,
  Lock,
  Menu,
  PanelLeftClose,
  RotateCcw,
  ScanSearch,
  Settings,
  Sparkles,
  TerminalSquare,
  Users,
  WifiOff,
  Wrench,
  X,
} from "lucide-react";
import { api } from "../../lib/apiClient";
import { useAppLock } from "../../features/lock/LockContext";
import { LockScreenModal } from "../../features/lock/LockScreenModal";
import { LockSettingsModal } from "../../features/lock/LockSettingsModal";

const navItems = [
  { to: "/connections", label: "Connections", shortLabel: "Connect", icon: Database },
  { to: "/compare", label: "Compare", shortLabel: "Compare", icon: GitCompare },
  { to: "/query", label: "SQL Query", shortLabel: "SQL", icon: TerminalSquare },
  { to: "/magic-query", label: "Magic Query", shortLabel: "Magic", icon: Sparkles },
  { to: "/advanced-query", label: "Advanced SQL Query", shortLabel: "Adv SQL", icon: GitBranch },
  { to: "/copy", label: "Copy", shortLabel: "Copy", icon: Copy },
  { to: "/migrate", label: "Migrate", shortLabel: "Migrate", icon: ArrowLeftRight },
  { to: "/backup", label: "Backup", shortLabel: "Backup", icon: Archive },
  { to: "/restore", label: "Restore", shortLabel: "Restore", icon: RotateCcw },
  { to: "/analyze", label: "Analyze", shortLabel: "Analyze", icon: BarChart3 },
  { to: "/redundancy", label: "Redundancy", shortLabel: "Redundant", icon: ScanSearch },
  { to: "/optimize", label: "Optimize", shortLabel: "Optimize", icon: Wrench },
  { to: "/jobs", label: "Jobs & History", shortLabel: "Jobs", icon: Activity },
];

interface SidebarContextValue {
  collapsed: boolean;
  expandSidebar: () => void;
}

const SidebarContext = createContext<SidebarContextValue>({
  collapsed: false,
  expandSidebar: () => {},
});

export function useSidebar() {
  return useContext(SidebarContext);
}

export function AppShell() {
  const {
    loading,
    activeProfile,
    bypassStarterLock,
    isLocked,
    lockWarningSecs,
    stayUnlocked,
    setSettingsOpen,
    setSwitchProfileMode,
    lockNow,
  } = useAppLock();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const seenAlertIdsRef = useRef<Set<string>>(new Set());

  const alertsQuery = useQuery({
    queryKey: ["connection-alerts"],
    queryFn: api.listConnectionAlerts,
    enabled: !loading && !isLocked,
    refetchInterval: 15_000,
    retry: false,
  });

  const dismissAlertMutation = useMutation({
    mutationFn: api.dismissConnectionAlert,
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["connection-alerts"] });
    },
  });

  const connectionAlerts = useMemo(
    () => alertsQuery.data ?? [],
    [alertsQuery.data]
  );

  useEffect(() => {
    const currentIds = new Set(connectionAlerts.map((a) => a.id));
    let hasNew = false;
    for (const id of currentIds) {
      if (!seenAlertIdsRef.current.has(id)) {
        hasNew = true;
        break;
      }
    }
    seenAlertIdsRef.current = currentIds;
    if (hasNew) {
      qc.invalidateQueries({ queryKey: ["connections"] });
    }
  }, [connectionAlerts, qc]);

  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
  const [collapsed, setCollapsed] = useState<boolean>(() => {
    try {
      return localStorage.getItem("otdb.sidebarCollapsed") === "true";
    } catch {
      return false;
    }
  });

  const setSidebarCollapsed = (next: boolean) => {
    setCollapsed(next);
    try {
      localStorage.setItem("otdb.sidebarCollapsed", String(next));
    } catch {
      // Ignore storage errors
    }
  };

  const toggleCollapsed = () => {
    setSidebarCollapsed(!collapsed);
  };

  const expandSidebar = () => {
    setSidebarCollapsed(false);
  };

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-slate-950 text-slate-100 md:flex-row">
      {/* Mobile Top Bar */}
      <div className="flex shrink-0 items-center justify-between border-b border-slate-800 bg-slate-900/90 px-3 py-2.5 md:hidden">
        <div className="flex items-center gap-2.5">
          <img
            src="/icon.png"
            alt="OTDB"
            className="h-8 w-8 shrink-0 rounded-lg object-cover shadow-sm shadow-indigo-500/30"
          />
          <div>
            <div className="text-sm font-semibold tracking-tight text-white">
              OTDB
            </div>
            <div className="text-[10px] leading-none text-slate-400">
              One Tool DB
            </div>
          </div>
        </div>
        <button
          type="button"
          onClick={() => setMobileMenuOpen((prev) => !prev)}
          aria-label={mobileMenuOpen ? "Close navigation menu" : "Open navigation menu"}
          className="rounded-md p-2 text-slate-300 hover:bg-slate-800 hover:text-white"
        >
          {mobileMenuOpen ? <X className="h-5 w-5" /> : <Menu className="h-5 w-5" />}
        </button>
      </div>

      {/* Mobile Backdrop */}
      {mobileMenuOpen && (
        <div
          aria-hidden="true"
          onClick={() => setMobileMenuOpen(false)}
          className="fixed inset-0 z-40 bg-slate-950/70 backdrop-blur-xs md:hidden"
        />
      )}

      {/* Primary Sidebar Navigation */}
      <aside
        className={`fixed inset-y-0 left-0 z-50 flex shrink-0 flex-col border-r border-slate-800 bg-slate-900/95 transition-[width,transform] duration-200 md:static md:translate-x-0 md:bg-slate-900/70 ${
          mobileMenuOpen ? "translate-x-0" : "-translate-x-full"
        } ${collapsed ? "w-60 md:w-20" : "w-60"}`}
      >
        <div
          className={`flex min-h-[69px] items-center border-b border-slate-800 ${
            collapsed
              ? "justify-between px-4 py-4 md:justify-center md:px-2"
              : "justify-between px-4 py-4"
          }`}
        >
          <div className="flex items-center gap-3">
            <img
              src="/icon.png"
              alt="OTDB"
              className="h-9 w-9 shrink-0 rounded-lg object-cover shadow-sm shadow-indigo-500/30"
            />
            <div className={collapsed ? "md:hidden" : ""}>
              <div className="text-sm font-semibold tracking-tight text-white">
                OTDB
              </div>
              <div className="text-[11px] text-slate-400">One Tool DB</div>
            </div>
          </div>
          {!collapsed && (
            <button
              type="button"
              onClick={toggleCollapsed}
              title="Collapse sidebar"
              aria-label="Collapse sidebar"
              className="hidden rounded-md p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-100 md:inline-flex"
            >
              <PanelLeftClose className="h-4 w-4" />
            </button>
          )}
          <button
            type="button"
            onClick={() => setMobileMenuOpen(false)}
            aria-label="Close navigation menu"
            className="rounded-md p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-100 md:hidden"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <nav className={`flex-1 space-y-1 overflow-y-auto ${collapsed ? "p-3 md:p-2" : "p-3"}`}>
          {navItems.map((item) => {
            const Icon = item.icon;
            return (
              <NavLink
                key={item.to}
                to={item.to}
                onClick={() => setMobileMenuOpen(false)}
                title={collapsed ? item.label : undefined}
                className={({ isActive }) =>
                  [
                    "flex rounded-lg font-medium transition-colors",
                    collapsed
                      ? "items-center gap-3 px-3 py-2.5 text-sm md:flex-col md:items-center md:justify-center md:gap-1 md:px-1.5 md:py-2.5 md:text-center"
                      : "items-center gap-3 px-3 py-2.5 text-sm",
                    isActive
                      ? "bg-indigo-600/20 text-indigo-300 ring-1 ring-inset ring-indigo-500/30"
                      : "text-slate-400 hover:bg-slate-800/70 hover:text-slate-100",
                  ].join(" ")
                }
              >
                <Icon className="h-4 w-4 shrink-0" />
                {collapsed ? (
                  <>
                    <span className="md:hidden">{item.label}</span>
                    <span className="hidden text-[10px] leading-tight md:inline">
                      {item.shortLabel}
                    </span>
                  </>
                ) : (
                  <span>{item.label}</span>
                )}
              </NavLink>
            );
          })}
        </nav>

        <div
          className={`border-t border-slate-800 text-xs text-slate-400 ${
            collapsed ? "p-4 md:flex md:flex-col md:items-center md:p-2.5" : "p-4"
          }`}
        >
          {bypassStarterLock && !activeProfile && (
            <div className={`mb-3 text-[11px] text-amber-300 ${collapsed ? "md:hidden" : ""}`}>
              Starter Lock Bypassed (<code className="font-mono">.env</code>)
            </div>
          )}

          {activeProfile && (
            <div
              className={`mb-3 space-y-1.5 ${
                collapsed ? "md:flex md:flex-col md:items-center" : ""
              }`}
            >
              <div
                className={`flex items-center justify-between gap-2 text-[11px] text-slate-300 ${
                  collapsed ? "md:hidden" : ""
                }`}
              >
                <span className="truncate font-medium">
                  Profile: <strong className="text-white">{activeProfile.username}</strong>
                </span>
                <span
                  className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
                    activeProfile.is_enabled
                      ? "bg-emerald-500/15 text-emerald-300"
                      : "bg-amber-500/15 text-amber-300"
                  }`}
                >
                  {activeProfile.is_enabled ? "Lock On" : "Lock Off"}
                </span>
              </div>

              <div
                className={`flex gap-1.5 ${
                  collapsed ? "md:flex-col md:items-center" : "flex-wrap"
                }`}
              >
                <button
                  type="button"
                  onClick={() => void lockNow()}
                  title="Lock Now"
                  className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800/80 px-2 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
                >
                  <Lock className="h-3 w-3 shrink-0" />
                  <span className={collapsed ? "md:hidden" : ""}>Lock</span>
                </button>
                <button
                  type="button"
                  onClick={() => setSwitchProfileMode(true)}
                  title="Switch Profile"
                  className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800/80 px-2 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
                >
                  <Users className="h-3 w-3 shrink-0" />
                  <span className={collapsed ? "md:hidden" : ""}>Switch</span>
                </button>
                <button
                  type="button"
                  onClick={() => setSettingsOpen(true)}
                  title="Lock & Vault Settings"
                  className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800/80 px-2 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
                >
                  <Settings className="h-3 w-3 shrink-0" />
                  <span className={collapsed ? "md:hidden" : ""}>Settings</span>
                </button>
              </div>
            </div>
          )}

          <div
            title="AES-256-GCM Vault Active"
            className={`flex items-center text-emerald-400 ${
              collapsed ? "gap-1.5 md:flex-col md:gap-1" : "gap-1.5"
            }`}
          >
            <Lock className="h-3.5 w-3.5 shrink-0" />
            <span className={collapsed ? "md:hidden" : ""}>
              AES-256-GCM Vault Active
            </span>
            {collapsed && (
              <span className="hidden text-[10px] md:inline">Vault</span>
            )}
          </div>
          <div className={`mt-1 text-[11px] text-slate-500 ${collapsed ? "md:hidden" : ""}`}>
            Apache 2.0 Open-Core
          </div>
        </div>
      </aside>

      {/* Main Content Workspace */}
      <main className="flex min-h-0 flex-1 flex-col overflow-hidden">
        <div className="min-h-0 flex-1 overflow-hidden">
          <SidebarContext.Provider value={{ collapsed, expandSidebar }}>
            {loading || isLocked ? (
              <div className="flex h-full items-center justify-center text-xs text-slate-500">
                {loading ? "Checking vault status..." : "Vault is locked."}
              </div>
            ) : (
              <Outlet />
            )}
          </SidebarContext.Provider>
        </div>

        {/* Compact Fixed Footer */}
        <footer className="flex h-7 shrink-0 items-center justify-between gap-3 border-t border-slate-800/80 bg-slate-900/50 px-3 text-[11px] text-slate-500 sm:px-5">
          <a
            href="https://github.com/Jejeovano/OTDB"
            target="_blank"
            rel="noopener noreferrer"
            className="min-w-0 truncate whitespace-nowrap font-medium text-slate-400 transition-colors hover:text-slate-200"
          >
            OTDB - One Tool Database
          </a>
          <div className="flex shrink-0 items-center gap-1.5 whitespace-nowrap">
            <span
              title={`Environment: ${import.meta.env.MODE}`}
              className={`inline-flex items-center gap-1.5 ${
                import.meta.env.DEV ? "text-amber-400/80" : "text-emerald-400/80"
              }`}
            >
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  import.meta.env.DEV ? "bg-amber-400" : "bg-emerald-400"
                }`}
                aria-hidden="true"
              />
              <span className="font-mono text-[10px]">
                {import.meta.env.DEV ? "dev" : "prod"}
              </span>
            </span>
            <span className="text-slate-600">·</span>
            <span className="font-mono text-[10px] text-slate-400">v0.1.0</span>
          </div>
        </footer>
      </main>

      <LockScreenModal />
      <LockSettingsModal />

      {((!isLocked && connectionAlerts.length > 0) ||
        (lockWarningSecs !== null && !isLocked)) && (
        <div className="fixed bottom-10 right-4 z-40 flex max-w-sm flex-col gap-2">
          {!isLocked &&
            connectionAlerts.map((alert) => (
              <div
                key={alert.id}
                role="alert"
                className="flex items-start gap-3 rounded-xl border border-rose-500/50 bg-slate-900/95 px-4 py-3 text-xs text-rose-100 shadow-2xl shadow-black/60 backdrop-blur-md"
              >
                <WifiOff className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
                <div className="min-w-0 flex-1">
                  <div className="font-semibold text-rose-200">
                    Connection Disconnected: {alert.connection_name}
                  </div>
                  <div className="mt-0.5 truncate text-[11px] text-slate-300">
                    {alert.engine.toUpperCase()}
                    {alert.host ? ` · ${alert.host}` : ""} — {alert.error}
                  </div>
                  <div className="mt-2 flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => {
                        dismissAlertMutation.mutate(alert.id);
                        navigate("/connections");
                      }}
                      className="rounded-md bg-rose-500 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-rose-400"
                    >
                      Connections
                    </button>
                    <button
                      type="button"
                      onClick={() => dismissAlertMutation.mutate(alert.id)}
                      className="rounded-md border border-slate-700 px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                    >
                      Dismiss
                    </button>
                  </div>
                </div>
              </div>
            ))}

          {lockWarningSecs !== null && !isLocked && (
            <div
              role="alert"
              className="flex items-center gap-3 rounded-xl border border-amber-500/50 bg-slate-900/95 px-4 py-3 text-xs text-amber-100 shadow-2xl shadow-black/60 backdrop-blur-md"
            >
              <AlertTriangle className="h-4 w-4 shrink-0 text-amber-400" />
              <div className="flex-1">
                <div className="font-semibold text-amber-200">
                  App Lock in {lockWarningSecs}s
                </div>
                <div className="text-[11px] text-slate-300">
                  No activity detected. Locking soon.
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                <button
                  type="button"
                  onClick={stayUnlocked}
                  className="rounded-md bg-amber-500 px-2.5 py-1 text-[11px] font-semibold text-slate-950 hover:bg-amber-400"
                >
                  Stay Unlocked
                </button>
                <button
                  type="button"
                  onClick={() => void lockNow()}
                  className="rounded-md border border-slate-700 px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                >
                  Lock
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
