import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api } from "../../lib/apiClient";
import { useIdleLock } from "../../hooks/useIdleLock";
import type { LockStatusResponse, VaultProfileSummary } from "../../types/api";

const LOCK_CHANNEL_NAME = "otdb-lock-sync";

interface LockContextValue {
  loading: boolean;
  statusError: string | null;
  needsSetup: boolean;
  isLocked: boolean;
  frontendLocked: boolean;
  backendLocked: boolean;
  lockWarningSecs: number | null;
  secretKeyConfigured: boolean;
  bypassStarterLock: boolean;
  profiles: VaultProfileSummary[];
  activeProfile: VaultProfileSummary | null;
  settingsOpen: boolean;
  setSettingsOpen: (open: boolean) => void;
  switchProfileMode: boolean;
  setSwitchProfileMode: (open: boolean) => void;
  refreshStatus: () => Promise<void>;
  stayUnlocked: () => void;
  lockFrontendOnly: () => void;
  lockNow: () => Promise<void>;
  handleUnlocked: (profile: VaultProfileSummary) => void;
  handleWiped: () => Promise<void>;
}

const LockContext = createContext<LockContextValue | null>(null);

export function LockProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient();
  const [loading, setLoading] = useState(true);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [status, setStatus] = useState<LockStatusResponse | null>(null);
  const [frontendLocked, setFrontendLocked] = useState(false);
  const [lockWarningSecs, setLockWarningSecs] = useState<number | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [switchProfileMode, setSwitchProfileMode] = useState(false);
  const [hasActiveJobs, setHasActiveJobs] = useState(false);

  const refreshStatus = useCallback(async () => {
    try {
      const next = await api.lockStatus();
      setStatus(next);
      setStatusError(null);
      if (next.is_locked || next.needs_setup) {
        setFrontendLocked(false);
      }
    } catch (err) {
      setStatusError(
        err instanceof Error
          ? `Cannot reach OTDB backend (${err.message}).`
          : "Cannot reach OTDB backend."
      );
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refreshStatus();
  }, [refreshStatus]);

  // Poll active jobs only if activeProfile has pause_on_active_jobs enabled
  useEffect(() => {
    const profile = status?.active_profile;
    if (!profile || status?.is_locked || frontendLocked || !profile.pause_on_active_jobs) {
      setHasActiveJobs(false);
      return;
    }

    let cancelled = false;
    const checkJobs = async () => {
      try {
        const jobs = await api.listJobs(20);
        if (!cancelled) {
          setHasActiveJobs(
            jobs.some((j) => j.status === "running" || j.status === "queued")
          );
        }
      } catch {
        // ignore
      }
    };

    void checkJobs();
    const id = window.setInterval(() => void checkJobs(), 10_000);
    return () => {
      cancelled = true;
      window.clearInterval(id);
    };
  }, [status?.active_profile, status?.is_locked, frontendLocked]);

  // Listen for 423 Locked from apiClient
  useEffect(() => {
    const onBackendLocked = () => {
      setSettingsOpen(false);
      queryClient.clear();
      void refreshStatus();
    };
    window.addEventListener("otdb:backend-locked", onBackendLocked);
    return () => window.removeEventListener("otdb:backend-locked", onBackendLocked);
  }, [queryClient, refreshStatus]);

  // Cross-tab lock/unlock/wipe synchronization
  useEffect(() => {
    if (typeof BroadcastChannel === "undefined") return;
    const ch = new BroadcastChannel(LOCK_CHANNEL_NAME);
    ch.onmessage = (ev) => {
      if (ev.data?.type === "frontend_lock") {
        setSettingsOpen(false);
        setFrontendLocked(true);
      } else if (ev.data?.type === "unlocked") {
        setFrontendLocked(false);
        setSwitchProfileMode(false);
        setLockWarningSecs(null);
        void refreshStatus();
      } else if (ev.data?.type === "refresh") {
        void refreshStatus();
      } else if (ev.data?.type === "wiped") {
        setSettingsOpen(false);
        setFrontendLocked(false);
        queryClient.clear();
        void refreshStatus();
      }
    };
    return () => ch.close();
  }, [queryClient, refreshStatus]);

  const broadcast = useCallback((type: string) => {
    try {
      if (typeof BroadcastChannel !== "undefined") {
        const ch = new BroadcastChannel(LOCK_CHANNEL_NAME);
        ch.postMessage({ type });
        ch.close();
      }
    } catch {
      // ignore
    }
  }, []);

  const stayUnlocked = useCallback(() => {
    const ts = Date.now();
    setLockWarningSecs(null);
    try {
      localStorage.setItem("otdb.lastActiveAt", String(ts));
    } catch {
      // ignore
    }
    try {
      if (typeof BroadcastChannel !== "undefined") {
        const ch = new BroadcastChannel("otdb-idle-sync");
        ch.postMessage({ type: "activity", ts });
        ch.close();
      }
    } catch {
      // ignore
    }
  }, []);

  const lockFrontendOnly = useCallback(() => {
    setLockWarningSecs(null);
    setSettingsOpen(false);
    setFrontendLocked(true);
    broadcast("frontend_lock");
  }, [broadcast]);

  const lockNow = useCallback(async () => {
    setSettingsOpen(false);
    setSwitchProfileMode(false);
    setFrontendLocked(false);
    queryClient.clear();
    try {
      await api.lockNow();
    } catch {
      // ignore
    }
    broadcast("refresh");
    await refreshStatus();
  }, [broadcast, queryClient, refreshStatus]);

  const handleUnlocked = useCallback(
    (profile: VaultProfileSummary) => {
      setFrontendLocked(false);
      setSwitchProfileMode(false);
      setStatus((prev) => ({
        needs_setup: false,
        is_locked: false,
        secret_key_configured: prev?.secret_key_configured ?? true,
        bypass_starter_lock: false,
        profiles: prev
          ? prev.profiles.some((p) => p.id === profile.id)
            ? prev.profiles.map((p) => (p.id === profile.id ? profile : p))
            : [...prev.profiles, profile]
          : [profile],
        active_profile: profile,
      }));
      broadcast("unlocked");
      void queryClient.invalidateQueries();
    },
    [broadcast, queryClient]
  );

  const handleWiped = useCallback(async () => {
    setSettingsOpen(false);
    setSwitchProfileMode(false);
    setFrontendLocked(false);
    queryClient.clear();
    try {
      localStorage.removeItem("otdb.lastActiveAt");
    } catch {
      // ignore
    }
    broadcast("wiped");
    await refreshStatus();
  }, [broadcast, queryClient, refreshStatus]);

  const activeProfile = status?.active_profile ?? null;
  const backendLocked = status?.is_locked ?? true;
  const needsSetup = status?.needs_setup ?? false;
  const isLocked = needsSetup || backendLocked || frontendLocked || switchProfileMode;

  useIdleLock({
    enabled:
      Boolean(activeProfile?.is_enabled) &&
      !(activeProfile?.pause_on_active_jobs && hasActiveJobs),
    timeoutSecs: activeProfile?.frontend_timeout_secs ?? 900,
    isLocked,
    warningBeforeSecs: 60,
    onWarningChange: setLockWarningSecs,
    onLock: lockFrontendOnly,
  });

  const value = useMemo<LockContextValue>(
    () => ({
      loading,
      statusError,
      needsSetup,
      isLocked,
      frontendLocked,
      backendLocked,
      lockWarningSecs,
      secretKeyConfigured: status?.secret_key_configured ?? true,
      bypassStarterLock: status?.bypass_starter_lock ?? false,
      profiles: status?.profiles ?? [],
      activeProfile,
      settingsOpen,
      setSettingsOpen,
      switchProfileMode,
      setSwitchProfileMode,
      refreshStatus,
      stayUnlocked,
      lockFrontendOnly,
      lockNow,
      handleUnlocked,
      handleWiped,
    }),
    [
      loading,
      statusError,
      needsSetup,
      isLocked,
      frontendLocked,
      backendLocked,
      lockWarningSecs,
      status?.secret_key_configured,
      status?.bypass_starter_lock,
      status?.profiles,
      activeProfile,
      settingsOpen,
      switchProfileMode,
      refreshStatus,
      stayUnlocked,
      lockFrontendOnly,
      lockNow,
      handleUnlocked,
      handleWiped,
    ]
  );

  return <LockContext.Provider value={value}>{children}</LockContext.Provider>;
}

export function useAppLock() {
  const ctx = useContext(LockContext);
  if (!ctx) {
    throw new Error("useAppLock must be used inside LockProvider");
  }
  return ctx;
}
