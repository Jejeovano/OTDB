import { useState, type ChangeEvent, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ModalShell } from "../../components/ui/ModalShell";
import {
  CheckCircle2,
  Download,
  FileKey2,
  ShieldAlert,
  Upload,
  X,
} from "lucide-react";
import { api, ApiError } from "../../lib/apiClient";
import { formatNumber } from "../../lib/formatNumber";
import type { PreviewVaultResponse, VaultConflictMode } from "../../types/api";

interface ConnectionVaultBackupModalProps {
  onClose: () => void;
}

function arrayBufferToBase64(buf: ArrayBuffer): string {
  const bytes = new Uint8Array(buf);
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

export function ConnectionVaultBackupModal({ onClose }: ConnectionVaultBackupModalProps) {
  const queryClient = useQueryClient();
  const [tab, setTab] = useState<"export" | "restore">("export");

  // Export state
  const [pin, setPin] = useState("");
  const [exportPassphrase, setExportPassphrase] = useState("");
  const [confirmExportPassphrase, setConfirmExportPassphrase] = useState("");

  // Restore state
  const [fileName, setFileName] = useState<string | null>(null);
  const [fileBase64, setFileBase64] = useState<string | null>(null);
  const [restorePassphrase, setRestorePassphrase] = useState("");
  const [preview, setPreview] = useState<PreviewVaultResponse | null>(null);
  const [conflictMode, setConflictMode] = useState<VaultConflictMode>("skip");

  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  const handleExport = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);

    if (!pin) {
      setError("Enter your current App Lock PIN/passphrase to authorize export.");
      return;
    }
    if (exportPassphrase.length < 6) {
      setError("Backup passphrase must be at least 6 characters.");
      return;
    }
    if (exportPassphrase !== confirmExportPassphrase) {
      setError("Backup passphrase confirmation does not match.");
      return;
    }

    setBusy(true);
    try {
      const blob = await api.exportConnectionsVault(pin, exportPassphrase);
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `otdb-connections-${new Date().toISOString().slice(0, 10)}.otdb-vault`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      setPin("");
      setExportPassphrase("");
      setConfirmExportPassphrase("");
      setSuccess("Encrypted .otdb-vault backup downloaded.");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to export vault backup.");
    } finally {
      setBusy(false);
    }
  };

  const handleFileChange = async (e: ChangeEvent<HTMLInputElement>) => {
    setError(null);
    setSuccess(null);
    setPreview(null);
    const file = e.target.files?.[0];
    if (!file) {
      setFileName(null);
      setFileBase64(null);
      return;
    }
    setFileName(file.name);
    const buf = await file.arrayBuffer();
    setFileBase64(arrayBufferToBase64(buf));
  };

  const handlePreview = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);
    if (!fileBase64) {
      setError("Select an .otdb-vault file first.");
      return;
    }
    if (!restorePassphrase) {
      setError("Enter the backup passphrase.");
      return;
    }
    setBusy(true);
    try {
      const res = await api.previewConnectionsVault(restorePassphrase, fileBase64);
      setPreview(res);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to decrypt backup file.");
    } finally {
      setBusy(false);
    }
  };

  const handleRestore = async () => {
    if (!fileBase64) return;
    setError(null);
    setSuccess(null);
    setBusy(true);
    try {
      const res = await api.restoreConnectionsVault(
        restorePassphrase,
        fileBase64,
        conflictMode
      );
      await queryClient.invalidateQueries({ queryKey: ["connections"] });
      setPreview(null);
      setRestorePassphrase("");
      setSuccess(
        `Restore complete: ${formatNumber(res.imported_count)} imported, ${formatNumber(res.updated_count)} updated, ${formatNumber(res.skipped_count)} skipped.`
      );
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "Failed to restore connections.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <ModalShell
      onClose={onClose}
      ariaLabel="Encrypted Connection Vault Backup & Restore"
      className="fixed inset-0 z-50 flex items-center justify-center overflow-y-auto bg-slate-950/80 p-4 backdrop-blur-sm"
    >
      <div className="my-auto w-full max-w-lg rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 pb-4">
          <div className="flex items-center gap-2.5">
            <FileKey2 className="h-5 w-5 text-indigo-400" />
            <div>
              <h2 className="text-base font-semibold text-white">
                Encrypted Connection Vault
              </h2>
              <p className="text-xs text-slate-400">
                Portable AES-256-GCM .otdb-vault backup &amp; restore (no plaintext export).
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close vault backup modal"
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Tabs */}
        <div className="mt-4 flex gap-2 border-b border-slate-800 pb-3">
          <button
            type="button"
            onClick={() => {
              setTab("export");
              setError(null);
              setSuccess(null);
            }}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium ${
              tab === "export"
                ? "bg-indigo-600 text-white"
                : "bg-slate-800 text-slate-300 hover:bg-slate-700"
            }`}
          >
            <Download className="h-3.5 w-3.5" />
            Export Backup
          </button>
          <button
            type="button"
            onClick={() => {
              setTab("restore");
              setError(null);
              setSuccess(null);
            }}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium ${
              tab === "restore"
                ? "bg-indigo-600 text-white"
                : "bg-slate-800 text-slate-300 hover:bg-slate-700"
            }`}
          >
            <Upload className="h-3.5 w-3.5" />
            Restore Backup
          </button>
        </div>

        {error && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
            <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
            <span>{error}</span>
          </div>
        )}
        {success && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 p-3 text-xs text-emerald-200">
            <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
            <span>{success}</span>
          </div>
        )}

        {tab === "export" ? (
          <form onSubmit={handleExport} className="mt-4 space-y-3">
            <div>
              <label className="block text-xs font-medium text-slate-300">
                Confirm Current App Lock PIN / Passphrase
              </label>
              <input
                type="password"
                value={pin}
                onChange={(e) => setPin(e.target.value)}
                autoComplete="off"
                placeholder="Required to authorize export"
                className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white"
              />
            </div>

            <div>
              <label className="block text-xs font-medium text-slate-300">
                Backup Encryption Passphrase (min 6 chars)
              </label>
              <input
                type="password"
                value={exportPassphrase}
                onChange={(e) => setExportPassphrase(e.target.value)}
                autoComplete="new-password"
                placeholder="Independent passphrase for this .otdb-vault file"
                className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white"
              />
            </div>

            <div>
              <label className="block text-xs font-medium text-slate-300">
                Confirm Backup Passphrase
              </label>
              <input
                type="password"
                value={confirmExportPassphrase}
                onChange={(e) => setConfirmExportPassphrase(e.target.value)}
                autoComplete="new-password"
                placeholder="Re-enter backup passphrase"
                className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white"
              />
            </div>

            <div className="flex justify-end pt-2">
              <button
                type="submit"
                disabled={busy}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                <Download className="h-3.5 w-3.5" />
                {busy ? "Encrypting..." : "Download .otdb-vault"}
              </button>
            </div>
          </form>
        ) : (
          <div className="mt-4 space-y-4">
            <form onSubmit={handlePreview} className="space-y-3">
              <div>
                <label className="block text-xs font-medium text-slate-300">
                  Select <code className="font-mono">.otdb-vault</code> File
                </label>
                <input
                  type="file"
                  accept=".otdb-vault,application/octet-stream"
                  onChange={(e) => void handleFileChange(e)}
                  className="mt-1 block w-full text-xs text-slate-300 file:mr-3 file:rounded-lg file:border-0 file:bg-slate-800 file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-slate-200 hover:file:bg-slate-700"
                />
                {fileName && (
                  <p className="mt-1 text-[11px] text-slate-400">Selected: {fileName}</p>
                )}
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-300">
                  Backup Passphrase
                </label>
                <input
                  type="password"
                  value={restorePassphrase}
                  onChange={(e) => setRestorePassphrase(e.target.value)}
                  autoComplete="off"
                  placeholder="Enter passphrase used to encrypt this file"
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white"
                />
              </div>

              <div className="flex justify-end">
                <button
                  type="submit"
                  disabled={busy}
                  className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-700 disabled:opacity-50"
                >
                  {busy ? "Decrypting..." : "Decrypt & Preview"}
                </button>
              </div>
            </form>

            {preview && (
              <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/70 p-3.5 text-xs">
                <div className="flex items-center justify-between text-slate-300">
                  <span>
                    Found <strong>{formatNumber(preview.total_count)}</strong> connection(s) from{" "}
                    <strong>{preview.profile_username}</strong>
                  </span>
                  <span className="text-[11px] text-slate-500">
                    {new Date(preview.exported_at).toLocaleString()}
                  </span>
                </div>

                <div className="max-h-36 space-y-1 overflow-y-auto">
                  {preview.connections.map((c, idx) => (
                    <div
                      key={`${c.name}-${idx}`}
                      className="flex items-center justify-between rounded bg-slate-900 px-2.5 py-1.5 text-[11px]"
                    >
                      <span className="font-medium text-white">
                        {c.name}{" "}
                        <span className="text-slate-400">({c.engine})</span>
                      </span>
                      {c.already_exists && (
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-300">
                          Already exists
                        </span>
                      )}
                    </div>
                  ))}
                </div>

                <div>
                  <label className="block text-[11px] font-medium text-slate-300">
                    Duplicate Name Handling
                  </label>
                  <select
                    value={conflictMode}
                    onChange={(e) => setConflictMode(e.target.value as VaultConflictMode)}
                    className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-white"
                  >
                    <option value="skip">Skip existing connections</option>
                    <option value="overwrite">Overwrite existing connections</option>
                    <option value="copy">Import as copy (&ldquo;(restored)&rdquo;)</option>
                  </select>
                </div>

                <div className="flex justify-end">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleRestore()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
                  >
                    <Upload className="h-3.5 w-3.5" />
                    {busy ? "Restoring..." : "Confirm Restore"}
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    </ModalShell>
  );
}
