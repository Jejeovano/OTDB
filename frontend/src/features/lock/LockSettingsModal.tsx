import { useEffect, useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  KeyRound,
  Lock,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { api, ApiError } from "../../lib/apiClient";
import { useAppLock } from "./LockContext";

export function LockSettingsModal() {
  const queryClient = useQueryClient();
  const {
    activeProfile,
    secretKeyConfigured,
    settingsOpen,
    setSettingsOpen,
    lockNow,
    refreshStatus,
  } = useAppLock();

  const [isEnabled, setIsEnabled] = useState(true);
  const [frontendMins, setFrontendMins] = useState(15);
  const [backendMins, setBackendMins] = useState(30);
  const [maxAttempts, setMaxAttempts] = useState(10);
  const [pauseOnActiveJobs, setPauseOnActiveJobs] = useState(false);
  const [confirmCurrentPin, setConfirmCurrentPin] = useState("");
  const [pendingWarning, setPendingWarning] = useState<"disable_lock" | "pause_jobs" | null>(
    null
  );

  // Change PIN state
  const [oldPin, setOldPin] = useState("");
  const [newPin, setNewPin] = useState("");
  const [confirmNewPin, setConfirmNewPin] = useState("");

  // History cleanup confirmations
  const [confirmClearJobs, setConfirmClearJobs] = useState(false);
  const [confirmClearHistory, setConfirmClearHistory] = useState(false);

  const [savingSettings, setSavingSettings] = useState(false);
  const [savingPin, setSavingPin] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  useEffect(() => {
    if (activeProfile && settingsOpen) {
      setIsEnabled(activeProfile.is_enabled);
      setFrontendMins(Math.round(activeProfile.frontend_timeout_secs / 60));
      setBackendMins(Math.round(activeProfile.backend_timeout_secs / 60));
      setMaxAttempts(activeProfile.max_attempts);
      setPauseOnActiveJobs(activeProfile.pause_on_active_jobs);
      setConfirmCurrentPin("");
      setPendingWarning(null);
      setConfirmClearJobs(false);
      setConfirmClearHistory(false);
      setError(null);
      setSuccess(null);
    }
  }, [activeProfile, settingsOpen]);

  if (!settingsOpen || !activeProfile) {
    return null;
  }

  const nextFrontendSecs = Math.max(0, frontendMins) * 60;
  const nextBackendSecs = Math.max(0, backendMins) * 60;
  const isWeakening =
    (!isEnabled && activeProfile.is_enabled) ||
    maxAttempts > activeProfile.max_attempts ||
    nextFrontendSecs > activeProfile.frontend_timeout_secs ||
    (nextFrontendSecs === 0 && activeProfile.frontend_timeout_secs > 0) ||
    nextBackendSecs > activeProfile.backend_timeout_secs ||
    (nextBackendSecs === 0 && activeProfile.backend_timeout_secs > 0) ||
    (pauseOnActiveJobs && !activeProfile.pause_on_active_jobs);

  const handleToggleAppLock = (next: boolean) => {
    setError(null);
    setSuccess(null);
    if (!next && isEnabled) {
      setPendingWarning("disable_lock");
      return;
    }
    setIsEnabled(next);
  };

  const handleTogglePauseJobs = (next: boolean) => {
    setError(null);
    setSuccess(null);
    if (next && !pauseOnActiveJobs) {
      setPendingWarning("pause_jobs");
      return;
    }
    setPauseOnActiveJobs(next);
  };

  const handleSaveSettings = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);

    if (isWeakening && !confirmCurrentPin) {
      setError("Enter your current PIN/passphrase to confirm security-weakening changes.");
      return;
    }

    setSavingSettings(true);
    try {
      await api.updateLockSettings({
        current_pin: isWeakening ? confirmCurrentPin : undefined,
        is_enabled: isEnabled,
        frontend_timeout_secs: nextFrontendSecs,
        backend_timeout_secs: nextBackendSecs,
        max_attempts: maxAttempts,
        pause_on_active_jobs: pauseOnActiveJobs,
      });
      setConfirmCurrentPin("");
      await refreshStatus();
      setSuccess("Lock settings updated.");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to update lock settings.");
    } finally {
      setSavingSettings(false);
    }
  };

  const handleChangePin = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);

    if (!oldPin) {
      setError("Enter your current PIN or passphrase.");
      return;
    }
    if (newPin.length < 6) {
      setError("New PIN or passphrase must be at least 6 characters.");
      return;
    }
    if (newPin !== confirmNewPin) {
      setError("New PIN/passphrase confirmation does not match.");
      return;
    }

    setSavingPin(true);
    try {
      await api.changePin({ current_pin: oldPin, new_pin: newPin });
      setOldPin("");
      setNewPin("");
      setConfirmNewPin("");
      setSuccess("PIN/passphrase changed successfully. Existing data preserved.");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to change PIN.");
    } finally {
      setSavingPin(false);
    }
  };

  const handleClearJobs = async () => {
    setError(null);
    setSuccess(null);
    setCleaning(true);
    try {
      const res = await api.clearJobsHistory();
      setConfirmClearJobs(false);
      await queryClient.invalidateQueries({ queryKey: ["jobs"] });
      await queryClient.invalidateQueries({ queryKey: ["job-detail"] });
      setSuccess(`Cleared ${res.deleted_count} terminal job(s) and their logs.`);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to clear jobs history.");
    } finally {
      setCleaning(false);
    }
  };

  const handleClearQueryHistory = async () => {
    setError(null);
    setSuccess(null);
    setCleaning(true);
    try {
      const res = await api.clearQueryHistory();
      setConfirmClearHistory(false);
      await queryClient.invalidateQueries({ queryKey: ["query-history"] });
      setSuccess(`Cleared ${res.deleted_count} SQL query history entry/entries.`);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to clear SQL query history.");
    } finally {
      setCleaning(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Lock & Vault Settings"
      className="fixed inset-0 z-50 flex items-center justify-center overflow-y-auto bg-slate-950/80 p-4 backdrop-blur-sm"
    >
      <div className="my-auto w-full max-w-2xl rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-slate-800 pb-4">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-indigo-600/20 text-indigo-400">
              <Lock className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-base font-semibold text-white">
                Lock &amp; Vault Settings ({activeProfile.username})
              </h2>
              <p className="text-xs text-slate-400">
                Configure two-stage auto-lock timers, PIN protection, and history cleanup.
              </p>
            </div>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void lockNow()}
              className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
            >
              Lock Now
            </button>
            <button
              type="button"
              onClick={() => setSettingsOpen(false)}
              aria-label="Close settings"
              className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <div className="mt-4 max-h-[75vh] space-y-5 overflow-y-auto pr-1">
          {!secretKeyConfigured && (
            <div className="flex items-start gap-2.5 rounded-xl border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-200">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
              <span>
                <strong>Warning:</strong> <code className="font-mono">OTDB_SECRET_KEY</code> is not set in the backend environment. Configure it in <code className="font-mono">.env</code> before production use.
              </span>
            </div>
          )}

          {/* Backup Reminder */}
          <div className="flex items-start gap-2.5 rounded-xl border border-indigo-500/30 bg-indigo-500/10 p-3 text-xs text-indigo-200">
            <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-indigo-400" />
            <span>
              <strong>Backup Reminder:</strong> Export an encrypted{" "}
              <code className="font-mono">.otdb-vault</code> backup from the Connections page so
              you can restore your connections after a PIN reset or 10-attempt wipe.
            </span>
          </div>

          {error && (
            <div className="flex items-start gap-2 rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
              <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
              <span>{error}</span>
            </div>
          )}
          {success && (
            <div className="flex items-start gap-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 p-3 text-xs text-emerald-200">
              <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
              <span>{success}</span>
            </div>
          )}

          {/* Warning Confirmation Overlay for Security-Weakening Toggles */}
          {pendingWarning && (
            <div className="rounded-xl border border-amber-500/50 bg-amber-500/15 p-4 text-xs text-amber-100">
              <p className="font-semibold text-amber-300">
                {pendingWarning === "disable_lock"
                  ? "Warning: Turn Off App Lock?"
                  : "Warning: Pause Auto-Lock While Watching Active Jobs?"}
              </p>
              <p className="mt-1 text-amber-200/90">
                {pendingWarning === "disable_lock"
                  ? "Disabling App Lock stops idle mouse/keyboard, hidden-tab, and backend session auto-locking. Anyone with access to your open browser can use OTDB. (Note: Restarting the backend server will still require your PIN once to decrypt otdb_meta.db.)"
                  : "Enabling this keeps OTDB unlocked while any migration or copy job is running, even if you step away from your screen."}
              </p>
              <div className="mt-3 flex items-center justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setPendingWarning(null)}
                  className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
                >
                  Keep Safe Setting
                </button>
                <button
                  type="button"
                  onClick={() => {
                    if (pendingWarning === "disable_lock") setIsEnabled(false);
                    if (pendingWarning === "pause_jobs") setPauseOnActiveJobs(true);
                    setPendingWarning(null);
                  }}
                  className="rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-amber-500"
                >
                  I Understand, Continue
                </button>
              </div>
            </div>
          )}

          {/* Section 1: Two-Stage Auto-Lock Settings */}
          <form
            onSubmit={handleSaveSettings}
            className="space-y-4 rounded-xl border border-slate-800 bg-slate-950/60 p-4"
          >
            <div className="flex items-center justify-between">
              <div>
                <h3 className="text-sm font-semibold text-white">App Lock &amp; Timers</h3>
                <p className="text-[11px] text-slate-400">
                  Stage 1 locks the UI; Stage 2 locks the backend session.
                </p>
              </div>
              <label className="inline-flex cursor-pointer items-center gap-2 text-xs font-medium text-slate-200">
                <input
                  type="checkbox"
                  checked={isEnabled}
                  onChange={(e) => handleToggleAppLock(e.target.checked)}
                  className="h-4 w-4 rounded border-slate-700 bg-slate-900 text-indigo-600"
                />
                <span>{isEnabled ? "Enabled (On)" : "Disabled (Off)"}</span>
              </label>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <div>
                <label className="block text-[11px] font-medium text-slate-300">
                  Frontend Idle / Tab Lock (min, 0=off)
                </label>
                <input
                  type="number"
                  min={0}
                  max={1440}
                  value={frontendMins}
                  onChange={(e) => setFrontendMins(Number(e.target.value) || 0)}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-white"
                />
              </div>

              <div>
                <label className="block text-[11px] font-medium text-slate-300">
                  Backend Session Lock (min, 0=off)
                </label>
                <input
                  type="number"
                  min={0}
                  max={1440}
                  value={backendMins}
                  onChange={(e) => setBackendMins(Number(e.target.value) || 0)}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-white"
                />
              </div>

              <div>
                <label className="block text-[11px] font-medium text-slate-300">
                  Max Failed Attempts (3–20)
                </label>
                <input
                  type="number"
                  min={3}
                  max={20}
                  value={maxAttempts}
                  onChange={(e) => setMaxAttempts(Number(e.target.value) || 10)}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-white"
                />
              </div>
            </div>

            <label className="flex cursor-pointer items-center gap-2 text-xs text-slate-300">
              <input
                type="checkbox"
                checked={pauseOnActiveJobs}
                onChange={(e) => handleTogglePauseJobs(e.target.checked)}
                className="h-4 w-4 rounded border-slate-700 bg-slate-900 text-indigo-600"
              />
              <span>Pause frontend auto-lock while watching active jobs (default: Off)</span>
            </label>

            {isWeakening && (
              <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 p-3">
                <label className="block text-xs font-medium text-amber-200">
                  Confirm Current PIN / Passphrase (required to weaken security settings)
                </label>
                <input
                  type="password"
                  value={confirmCurrentPin}
                  onChange={(e) => setConfirmCurrentPin(e.target.value)}
                  autoComplete="off"
                  placeholder="Enter current PIN or passphrase"
                  className="mt-1.5 w-full rounded-lg border border-amber-500/40 bg-slate-950 px-3 py-1.5 text-xs text-white"
                />
              </div>
            )}

            <div className="flex justify-end">
              <button
                type="submit"
                disabled={savingSettings}
                className="rounded-lg bg-indigo-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                {savingSettings ? "Saving..." : "Save Lock Settings"}
              </button>
            </div>
          </form>

          {/* Section 2: Change PIN / Passphrase */}
          <form
            onSubmit={handleChangePin}
            className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4"
          >
            <div className="flex items-center gap-2">
              <KeyRound className="h-4 w-4 text-indigo-400" />
              <h3 className="text-sm font-semibold text-white">Change PIN / Passphrase</h3>
            </div>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <input
                type="password"
                value={oldPin}
                onChange={(e) => setOldPin(e.target.value)}
                autoComplete="off"
                placeholder="Current PIN/passphrase"
                className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-white"
              />
              <input
                type="password"
                value={newPin}
                onChange={(e) => setNewPin(e.target.value)}
                autoComplete="new-password"
                placeholder="New PIN (min 6 chars)"
                className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-white"
              />
              <input
                type="password"
                value={confirmNewPin}
                onChange={(e) => setConfirmNewPin(e.target.value)}
                autoComplete="new-password"
                placeholder="Confirm new PIN"
                className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-white"
              />
            </div>
            <div className="flex justify-end">
              <button
                type="submit"
                disabled={savingPin}
                className="rounded-lg border border-slate-700 bg-slate-800 px-4 py-1.5 text-xs font-semibold text-white hover:bg-slate-700 disabled:opacity-50"
              >
                {savingPin ? "Updating..." : "Update PIN / Passphrase"}
              </button>
            </div>
          </form>

          {/* Section 3: Data & History Cleanup */}
          <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4">
            <h3 className="text-sm font-semibold text-white">Data &amp; History Cleanup</h3>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div className="rounded-lg border border-slate-800 bg-slate-900/70 p-3">
                <p className="text-xs font-medium text-slate-200">Clear Jobs &amp; History</p>
                <p className="mt-1 text-[11px] text-slate-400">
                  Deletes completed, failed, and cancelled jobs and their logs. Active or paused
                  jobs stay untouched.
                </p>
                {!confirmClearJobs ? (
                  <button
                    type="button"
                    onClick={() => setConfirmClearJobs(true)}
                    className="mt-2.5 inline-flex items-center gap-1.5 rounded-lg border border-rose-500/40 px-3 py-1 text-[11px] font-medium text-rose-300 hover:bg-rose-500/10"
                  >
                    <Trash2 className="h-3 w-3" />
                    Clear Jobs &amp; History
                  </button>
                ) : (
                  <div className="mt-2.5 flex items-center gap-2">
                    <button
                      type="button"
                      disabled={cleaning}
                      onClick={() => void handleClearJobs()}
                      className="rounded bg-rose-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-rose-500"
                    >
                      Confirm Clear
                    </button>
                    <button
                      type="button"
                      onClick={() => setConfirmClearJobs(false)}
                      className="rounded border border-slate-700 px-2.5 py-1 text-[11px] text-slate-300"
                    >
                      Cancel
                    </button>
                  </div>
                )}
              </div>

              <div className="rounded-lg border border-slate-800 bg-slate-900/70 p-3">
                <p className="text-xs font-medium text-slate-200">Clear SQL Query History</p>
                <p className="mt-1 text-[11px] text-slate-400">
                  Deletes executed SQL history for this profile while keeping your Saved Snippets.
                </p>
                {!confirmClearHistory ? (
                  <button
                    type="button"
                    onClick={() => setConfirmClearHistory(true)}
                    className="mt-2.5 inline-flex items-center gap-1.5 rounded-lg border border-rose-500/40 px-3 py-1 text-[11px] font-medium text-rose-300 hover:bg-rose-500/10"
                  >
                    <Trash2 className="h-3 w-3" />
                    Clear SQL Query History
                  </button>
                ) : (
                  <div className="mt-2.5 flex items-center gap-2">
                    <button
                      type="button"
                      disabled={cleaning}
                      onClick={() => void handleClearQueryHistory()}
                      className="rounded bg-rose-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-rose-500"
                    >
                      Confirm Clear
                    </button>
                    <button
                      type="button"
                      onClick={() => setConfirmClearHistory(false)}
                      className="rounded border border-slate-700 px-2.5 py-1 text-[11px] text-slate-300"
                    >
                      Cancel
                    </button>
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
