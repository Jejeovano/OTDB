import { useEffect, useMemo, useState, type FormEvent } from "react";
import {
  AlertTriangle,
  Check,
  Copy,
  KeyRound,
  Lock,
  Plus,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  UserPlus,
} from "lucide-react";
import { api, ApiError } from "../../lib/apiClient";
import { useAppLock } from "./LockContext";

function generateRandomBase64Key(): string {
  const bytes = new Uint8Array(32);
  window.crypto.getRandomValues(bytes);
  let bin = "";
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i] ?? 0);
  }
  return btoa(bin);
}

function getPinStrength(pin: string): { label: string; color: string } {
  if (pin.length === 0) return { label: "Minimum 6 characters or digits", color: "text-slate-400" };
  if (pin.length < 6) return { label: "Too short (min 6)", color: "text-rose-400" };
  const hasLower = /[a-z]/.test(pin);
  const hasUpper = /[A-Z]/.test(pin);
  const hasDigit = /\d/.test(pin);
  const hasSym = /[^A-Za-z0-9]/.test(pin);
  const variety = [hasLower, hasUpper, hasDigit, hasSym].filter(Boolean).length;
  if (pin.length >= 12 && variety >= 3) return { label: "Strong passphrase", color: "text-emerald-400" };
  if (pin.length >= 8 && variety >= 2) return { label: "Good", color: "text-indigo-400" };
  return { label: "Fair (longer passphrase recommended)", color: "text-amber-400" };
}

export function LockScreenModal() {
  const {
    loading,
    statusError,
    needsSetup,
    isLocked,
    frontendLocked,
    backendLocked,
    secretKeyConfigured,
    profiles,
    activeProfile,
    switchProfileMode,
    setSwitchProfileMode,
    refreshStatus,
    handleUnlocked,
    handleWiped,
  } = useAppLock();

  const [createMode, setCreateMode] = useState(false);
  const [forgotMode, setForgotMode] = useState(false);
  const [selectedProfileId, setSelectedProfileId] = useState<string>("");

  // Starter / Create form state
  const [username, setUsername] = useState("");
  const [pin, setPin] = useState("");
  const [confirmPin, setConfirmPin] = useState("");
  const [showAdvancedDefaults, setShowAdvancedDefaults] = useState(false);
  const [customFrontendMins, setCustomFrontendMins] = useState(15);
  const [customBackendMins, setCustomBackendMins] = useState(30);
  const [customMaxAttempts, setCustomMaxAttempts] = useState(10);

  // Unlock & Forgot state
  const [unlockPin, setUnlockPin] = useState("");
  const [forgotConfirmText, setForgotConfirmText] = useState("");
  const [recoveryCode, setRecoveryCode] = useState("");
  const [needsRecoveryCode, setNeedsRecoveryCode] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [remainingAttempts, setRemainingAttempts] = useState<number | null>(null);

  // Secret key generator state
  const [generatedEnvLine, setGeneratedEnvLine] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState(false);

  useEffect(() => {
    if (activeProfile && !selectedProfileId) {
      setSelectedProfileId(activeProfile.id);
    } else if (profiles[0] && !profiles.some((p) => p.id === selectedProfileId)) {
      setSelectedProfileId(profiles[0].id);
    }
  }, [activeProfile, profiles, selectedProfileId]);

  const selectedProfile = useMemo(
    () => profiles.find((p) => p.id === selectedProfileId) ?? profiles[0] ?? null,
    [profiles, selectedProfileId]
  );

  useEffect(() => {
    if (selectedProfile) {
      const rem = selectedProfile.max_attempts - selectedProfile.failed_attempts;
      setRemainingAttempts(selectedProfile.failed_attempts > 0 ? rem : null);
    }
  }, [selectedProfile]);

  if (loading || !isLocked) {
    return null;
  }

  const isStarter = needsSetup || createMode;
  const strength = getPinStrength(pin);

  const handleGenerateKey = () => {
    const b64 = generateRandomBase64Key();
    setGeneratedEnvLine(`OTDB_SECRET_KEY=${b64}`);
    setCopiedKey(false);
  };

  const handleCopyEnvLine = async () => {
    if (!generatedEnvLine) return;
    try {
      await navigator.clipboard.writeText(generatedEnvLine);
      setCopiedKey(true);
      window.setTimeout(() => setCopiedKey(false), 2000);
    } catch {
      // ignore clipboard errors
    }
  };

  const handleCreateSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);

    if (!username.trim()) {
      setError("Username is required.");
      return;
    }
    if (pin.length < 6) {
      setError("PIN or passphrase must be at least 6 characters.");
      return;
    }
    if (pin !== confirmPin) {
      setError("PIN/passphrase confirmation does not match.");
      return;
    }

    setSubmitting(true);
    try {
      const res = await api.createProfile({
        username: username.trim(),
        pin,
        is_enabled: true,
        frontend_timeout_secs: customFrontendMins * 60,
        backend_timeout_secs: customBackendMins * 60,
        max_attempts: customMaxAttempts,
        pause_on_active_jobs: false,
        recovery_code: recoveryCode.trim() || undefined,
      });
      setUsername("");
      setPin("");
      setConfirmPin("");
      setRecoveryCode("");
      setNeedsRecoveryCode(false);
      setCreateMode(false);
      handleUnlocked(res.profile);
    } catch (err) {
      if (err instanceof ApiError && err.code === "recovery_code_required") {
        setNeedsRecoveryCode(true);
      }
      setError(err instanceof ApiError ? err.message : "Failed to create profile.");
    } finally {
      setSubmitting(false);
    }
  };

  const handleUnlockSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedProfile) return;
    setError(null);
    setNotice(null);

    if (!unlockPin) {
      setError("Enter your PIN or passphrase.");
      return;
    }

    setSubmitting(true);
    try {
      const res = await api.unlockProfile(selectedProfile.id, unlockPin);
      setUnlockPin("");
      if (res.outcome === "unlocked") {
        setRemainingAttempts(null);
        handleUnlocked(res.profile);
      } else if (res.outcome === "wrong_pin") {
        setRemainingAttempts(res.remaining_attempts);
        setError(
          `Incorrect PIN or passphrase. ${res.remaining_attempts} attempt(s) remaining before permanent profile wipe.`
        );
      } else if (res.outcome === "wiped") {
        setRemainingAttempts(null);
        setNotice(
          `Profile '${res.username}' reached max failed attempts and was permanently wiped.`
        );
        await handleWiped();
      }
    } catch (err) {
      if (err instanceof ApiError && err.status === 429) {
        setError(
          err.message ||
            "Too many unlock attempts from your IP. Please wait a few minutes and try again."
        );
      } else {
        setError(err instanceof ApiError ? err.message : "Unlock failed.");
      }
    } finally {
      setSubmitting(false);
    }
  };

  const handleForgotWipe = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedProfile) return;
    setError(null);
    setSubmitting(true);
    try {
      const res = await api.forgotWipeProfile(
        selectedProfile.id,
        forgotConfirmText,
        recoveryCode.trim() || undefined
      );
      setForgotMode(false);
      setForgotConfirmText("");
      setRecoveryCode("");
      setNeedsRecoveryCode(false);
      setUnlockPin("");
      setNotice(
        `Profile '${res.wiped_username}' was permanently wiped. You can now set up a new profile.`
      );
      await handleWiped();
    } catch (err) {
      if (err instanceof ApiError && err.code === "recovery_code_required") {
        setNeedsRecoveryCode(true);
      }
      setError(err instanceof ApiError ? err.message : "Failed to wipe profile.");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="OTDB Application Lock"
      className="fixed inset-0 z-[100] flex items-center justify-center overflow-y-auto bg-slate-950/95 p-4 backdrop-blur-xl"
    >
      <div className="my-auto w-full max-w-lg rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl shadow-black/60">
        {/* Header */}
        <div className="flex items-center justify-between gap-3 border-b border-slate-800 pb-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-indigo-600/20 text-indigo-400 ring-1 ring-indigo-500/30">
              {isStarter ? <UserPlus className="h-5 w-5" /> : <Lock className="h-5 w-5" />}
            </div>
            <div>
              <h2 className="text-base font-semibold text-white">
                {isStarter
                  ? needsSetup
                    ? "OTDB Vault Starter Setup"
                    : "Create New Profile Vault"
                  : forgotMode
                  ? "Forgot PIN — Permanent Profile Wipe"
                  : switchProfileMode
                  ? "Switch Vault Profile"
                  : "OTDB Vault Locked"}
              </h2>
              <p className="text-xs text-slate-400">
                {isStarter
                  ? "Protect connections, history, and otdb_meta.db with a personal encrypted vault."
                  : frontendLocked && !backendLocked
                  ? "UI locked due to inactivity or hidden tab."
                  : "Enter your PIN or passphrase to unlock your vault."}
              </p>
            </div>
          </div>

          {switchProfileMode && !needsSetup && !createMode && !forgotMode && (
            <button
              type="button"
              onClick={() => setSwitchProfileMode(false)}
              className="rounded-lg border border-slate-700 px-2.5 py-1 text-xs text-slate-300 hover:bg-slate-800"
            >
              Cancel
            </button>
          )}
        </div>

        {/* OTDB_SECRET_KEY Unset Warning Banner */}
        {!secretKeyConfigured && (
          <div className="mt-4 rounded-xl border border-amber-500/40 bg-amber-500/10 p-3.5 text-xs text-amber-200">
            <div className="flex items-start gap-2.5">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
              <div className="flex-1 space-y-2">
                <p className="font-medium text-amber-300">
                  Warning: <code className="rounded bg-amber-950/60 px-1">OTDB_SECRET_KEY</code> is not set
                </p>
                <p className="text-amber-200/90">
                  The server is using a fallback development key. Set a 32-byte{" "}
                  <code className="rounded bg-amber-950/60 px-1">OTDB_SECRET_KEY</code> in{" "}
                  <code className="rounded bg-amber-950/60 px-1">.env</code> before production use.
                </p>
                {isStarter && (
                  <div className="space-y-2 pt-1">
                    <button
                      type="button"
                      onClick={handleGenerateKey}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-amber-400/40 bg-amber-500/20 px-2.5 py-1.5 text-xs font-medium text-amber-100 hover:bg-amber-500/30"
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      Generate OTDB_SECRET_KEY
                    </button>
                    {generatedEnvLine && (
                      <div className="space-y-1.5 rounded-lg border border-amber-500/30 bg-slate-950/80 p-2.5">
                        <div className="flex items-center justify-between gap-2">
                          <code className="truncate font-mono text-[11px] text-emerald-300">
                            {generatedEnvLine}
                          </code>
                          <button
                            type="button"
                            onClick={handleCopyEnvLine}
                            className="inline-flex shrink-0 items-center gap-1 rounded bg-slate-800 px-2 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
                          >
                            {copiedKey ? (
                              <>
                                <Check className="h-3 w-3 text-emerald-400" />
                                Copied
                              </>
                            ) : (
                              <>
                                <Copy className="h-3 w-3" />
                                Copy .env line
                              </>
                            )}
                          </button>
                        </div>
                        <p className="text-[11px] text-amber-300/80">
                          Paste this into your backend <code className="font-mono">.env</code> file and restart the backend server. (Not saved or logged.)
                        </p>
                      </div>
                    )}
                  </div>
                )}
              </div>
            </div>
          </div>
        )}

        {statusError && profiles.length === 0 && (
          <div className="mt-4 flex items-center justify-between gap-3 rounded-xl border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-200">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
              <span>{statusError} Start or restart the backend server and retry.</span>
            </div>
            <button
              type="button"
              onClick={() => void refreshStatus()}
              className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-amber-400/40 bg-amber-500/20 px-2.5 py-1 text-xs font-medium text-amber-100 hover:bg-amber-500/30"
            >
              <RefreshCw className="h-3 w-3" />
              Retry
            </button>
          </div>
        )}

        {error && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
            <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
            <span>{error}</span>
          </div>
        )}

        {notice && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-indigo-500/40 bg-indigo-500/10 p-3 text-xs text-indigo-200">
            <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-indigo-400" />
            <span>{notice}</span>
          </div>
        )}

        {/* Mode 1: Starter Setup / Create Profile Form */}
        {isStarter ? (
          <form onSubmit={handleCreateSubmit} className="mt-4 space-y-4">
            <div>
              <label className="block text-xs font-medium text-slate-300">
                Profile Username
              </label>
              <input
                type="text"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                placeholder="e.g. alice"
                autoComplete="off"
                maxLength={48}
                className="mt-1.5 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
              />
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label className="block text-xs font-medium text-slate-300">
                  PIN / Passphrase
                </label>
                <input
                  type="password"
                  value={pin}
                  onChange={(e) => setPin(e.target.value)}
                  placeholder="Min 6 chars/digits"
                  autoComplete="new-password"
                  className="mt-1.5 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
                />
                <div className={`mt-1 text-[11px] ${strength.color}`}>{strength.label}</div>
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-300">
                  Confirm PIN / Passphrase
                </label>
                <input
                  type="password"
                  value={confirmPin}
                  onChange={(e) => setConfirmPin(e.target.value)}
                  placeholder="Re-enter PIN/passphrase"
                  autoComplete="new-password"
                  className="mt-1.5 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
                />
              </div>
            </div>

            {/* Visible Defaults Summary */}
            <div className="rounded-xl border border-slate-800 bg-slate-950/70 p-3 text-xs">
              <div className="flex items-center justify-between">
                <span className="font-medium text-slate-200">
                  Default Security Settings (editable in Lock Settings)
                </span>
                <button
                  type="button"
                  onClick={() => setShowAdvancedDefaults((v) => !v)}
                  className="text-[11px] text-indigo-400 hover:text-indigo-300"
                >
                  {showAdvancedDefaults ? "Hide customize" : "Customize"}
                </button>
              </div>
              <div className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1 text-[11px] text-slate-400">
                <span>App Lock: <strong className="text-emerald-400">On</strong></span>
                <span>Max Wrong Attempts: <strong className="text-slate-200">{customMaxAttempts}</strong></span>
                <span>Frontend Idle/Tab Lock: <strong className="text-slate-200">{customFrontendMins} min</strong></span>
                <span>Backend Session Lock: <strong className="text-slate-200">{customBackendMins} min</strong></span>
                <span className="col-span-2">Pause Auto-Lock on Active Jobs: <strong className="text-slate-200">Off</strong></span>
              </div>

              {showAdvancedDefaults && (
                <div className="mt-3 grid grid-cols-3 gap-2 border-t border-slate-800 pt-3">
                  <div>
                    <label className="block text-[11px] text-slate-400">Frontend (min)</label>
                    <input
                      type="number"
                      min={1}
                      max={1440}
                      value={customFrontendMins}
                      onChange={(e) => setCustomFrontendMins(Number(e.target.value) || 5)}
                      className="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs text-white"
                    />
                  </div>
                  <div>
                    <label className="block text-[11px] text-slate-400">Backend (min)</label>
                    <input
                      type="number"
                      min={1}
                      max={1440}
                      value={customBackendMins}
                      onChange={(e) => setCustomBackendMins(Number(e.target.value) || 15)}
                      className="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs text-white"
                    />
                  </div>
                  <div>
                    <label className="block text-[11px] text-slate-400">Max Attempts</label>
                    <input
                      type="number"
                      min={3}
                      max={20}
                      value={customMaxAttempts}
                      onChange={(e) => setCustomMaxAttempts(Number(e.target.value) || 10)}
                      className="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs text-white"
                    />
                  </div>
                </div>
              )}
            </div>

            {/* Consequence Notice */}
            <div className="rounded-xl border border-slate-800 bg-slate-800/40 p-3 text-[11px] text-slate-300">
              <strong>Important:</strong> Remember your PIN/passphrase. Entering it wrong{" "}
              <span className="text-rose-300">{customMaxAttempts} times</span> or clicking{" "}
              <span className="text-rose-300">Forgot PIN</span> permanently wipes all connections,
              history, snippets, and jobs for this profile.
            </div>

            {needsRecoveryCode && (
              <div>
                <label className="block text-xs font-medium text-amber-300">
                  Recovery Code (shown in server console)
                </label>
                <input
                  type="text"
                  value={recoveryCode}
                  onChange={(e) => setRecoveryCode(e.target.value)}
                  autoComplete="off"
                  placeholder="Paste recovery code from server logs"
                  className="mt-1.5 w-full rounded-lg border border-amber-500/40 bg-slate-950 px-3 py-2 font-mono text-xs text-white placeholder-slate-500 focus:border-amber-500 focus:outline-none"
                />
              </div>
            )}

            <div className="flex items-center justify-end gap-2 pt-1">
              {!needsSetup && (
                <button
                  type="button"
                  onClick={() => {
                    setCreateMode(false);
                    setNeedsRecoveryCode(false);
                    setRecoveryCode("");
                    setError(null);
                  }}
                  className="rounded-lg border border-slate-700 px-3 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
                >
                  Back to Unlock
                </button>
              )}
              <button
                type="submit"
                disabled={submitting}
                className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                <KeyRound className="h-3.5 w-3.5" />
                {submitting ? "Creating Vault..." : "Create Profile & Unlock"}
              </button>
            </div>
          </form>
        ) : forgotMode && selectedProfile ? (
          /* Mode 2: Forgot PIN / Wipe Confirmation */
          <form onSubmit={handleForgotWipe} className="mt-4 space-y-4">
            <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3.5 text-xs text-rose-200">
              <p className="font-semibold text-rose-300">
                Permanent Data Wipe for &ldquo;{selectedProfile.username}&rdquo;
              </p>
              <p className="mt-1">
                This will permanently erase all saved connections, SQL query history, snippets,
                jobs, and logs belonging to <strong>{selectedProfile.username}</strong>. Other
                profiles on this device will not be affected.
              </p>
            </div>

            <div>
              <label className="block text-xs font-medium text-slate-300">
                Type <code className="rounded bg-slate-800 px-1 text-rose-300">{selectedProfile.username}</code> or{" "}
                <code className="rounded bg-slate-800 px-1 text-rose-300">RESET</code> to confirm
              </label>
              <input
                type="text"
                value={forgotConfirmText}
                onChange={(e) => setForgotConfirmText(e.target.value)}
                autoComplete="off"
                placeholder={selectedProfile.username}
                className="mt-1.5 w-full rounded-lg border border-rose-500/40 bg-slate-950 px-3 py-2 text-sm text-white placeholder-slate-500 focus:border-rose-500 focus:outline-none"
              />
            </div>

            {needsRecoveryCode && (
              <div>
                <label className="block text-xs font-medium text-amber-300">
                  Recovery Code (shown in server console)
                </label>
                <input
                  type="text"
                  value={recoveryCode}
                  onChange={(e) => setRecoveryCode(e.target.value)}
                  autoComplete="off"
                  placeholder="Paste recovery code from server logs"
                  className="mt-1.5 w-full rounded-lg border border-amber-500/40 bg-slate-950 px-3 py-2 font-mono text-xs text-white placeholder-slate-500 focus:border-amber-500 focus:outline-none"
                />
              </div>
            )}

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => {
                  setForgotMode(false);
                  setForgotConfirmText("");
                  setRecoveryCode("");
                  setNeedsRecoveryCode(false);
                  setError(null);
                }}
                className="rounded-lg border border-slate-700 px-3 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={submitting}
                className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-4 py-2 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
              >
                <Trash2 className="h-3.5 w-3.5" />
                {submitting ? "Wiping..." : "Confirm Permanent Wipe"}
              </button>
            </div>
          </form>
        ) : (
          /* Mode 3: Unlock Profile Screen */
          <form onSubmit={handleUnlockSubmit} className="mt-4 space-y-4">
            {profiles.length > 0 && (
              <div>
                <label className="block text-xs font-medium text-slate-300">
                  Vault Profile
                </label>
                <select
                  value={selectedProfile?.id ?? ""}
                  onChange={(e) => {
                    setSelectedProfileId(e.target.value);
                    setError(null);
                    setUnlockPin("");
                  }}
                  className="mt-1.5 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
                >
                  {profiles.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.username}
                    </option>
                  ))}
                </select>
              </div>
            )}

            <div>
              <label className="block text-xs font-medium text-slate-300">
                PIN / Passphrase
              </label>
              <input
                type="password"
                value={unlockPin}
                onChange={(e) => setUnlockPin(e.target.value)}
                placeholder="Enter PIN or passphrase"
                autoComplete="off"
                autoFocus
                className="mt-1.5 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white placeholder-slate-500 focus:border-indigo-500 focus:outline-none"
              />
              {remainingAttempts !== null && (
                <p className="mt-1 text-[11px] text-amber-300">
                  {remainingAttempts} attempt(s) remaining before automatic profile wipe.
                </p>
              )}
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
              <div className="flex items-center gap-3">
                <button
                  type="button"
                  onClick={() => {
                    setForgotMode(true);
                    setError(null);
                  }}
                  className="text-xs font-medium text-rose-400 hover:text-rose-300"
                >
                  Forgot PIN?
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setCreateMode(true);
                    setError(null);
                  }}
                  className="inline-flex items-center gap-1 text-xs font-medium text-indigo-400 hover:text-indigo-300"
                >
                  <Plus className="h-3.5 w-3.5" />
                  New Profile
                </button>
              </div>

              <button
                type="submit"
                disabled={submitting || !selectedProfile}
                className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                <KeyRound className="h-3.5 w-3.5" />
                {submitting ? "Unlocking..." : "Unlock Vault"}
              </button>
            </div>
          </form>
        )}
      </div>
    </div>
  );
}
