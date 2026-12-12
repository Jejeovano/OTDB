import { useState } from "react";
import { AlertTriangle, Clock, Lock, Shield, Terminal, X } from "lucide-react";
import { ModalShell } from "../../components/ui/ModalShell";
import type {
  ConnectionFormPayload,
  ConnectionPublic,
  EngineKind,
} from "../../types/api";

interface Props {
  initial?: ConnectionPublic | null;
  onClose: () => void;
  onSave: (payload: ConnectionFormPayload) => Promise<void>;
}

type ModalTab = "general" | "ssl" | "ssh";

const DEFAULT_PORTS: Record<EngineKind, number | null> = {
  postgres: 5432,
  mysql: 3306,
  mariadb: 3306,
  sqlite: null,
};

export function ConnectionFormModal({ initial, onClose, onSave }: Props) {
  const isEdit = Boolean(initial);
  const [tab, setTab] = useState<ModalTab>("general");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [name, setName] = useState(initial?.name ?? "");
  const [engine, setEngine] = useState<EngineKind>(initial?.engine ?? "postgres");
  const [host, setHost] = useState(initial?.host ?? "localhost");
  const [port, setPort] = useState<string>(
    initial?.port?.toString() ?? DEFAULT_PORTS[initial?.engine ?? "postgres"]?.toString() ?? ""
  );
  const [databaseName, setDatabaseName] = useState(initial?.database_name ?? "");
  const [sqlitePath, setSqlitePath] = useState(initial?.sqlite_path ?? "");
  const [username, setUsername] = useState(initial?.username ?? "");
  const [password, setPassword] = useState("");
  const [clearPassword, setClearPassword] = useState(false);
  const [isReadOnly, setIsReadOnly] = useState(initial?.is_read_only ?? false);
  const [timezone, setTimezone] = useState(initial?.timezone ?? "");

  const [sslMode, setSslMode] = useState(initial?.ssl_mode ?? "prefer");
  const [sslCaPem, setSslCaPem] = useState(initial?.ssl_ca_pem ?? "");
  const [sslClientCertPem, setSslClientCertPem] = useState(
    initial?.ssl_client_cert_pem ?? ""
  );
  const [sslClientKeyPem, setSslClientKeyPem] = useState("");

  const [sshEnabled, setSshEnabled] = useState(initial?.ssh_enabled ?? false);
  const [sshHost, setSshHost] = useState(initial?.ssh_host ?? "");
  const [sshPort, setSshPort] = useState(initial?.ssh_port?.toString() ?? "22");
  const [sshUsername, setSshUsername] = useState(initial?.ssh_username ?? "");
  const [sshAuthKind, setSshAuthKind] = useState<"password" | "private_key">(
    initial?.ssh_auth_kind === "private_key" ? "private_key" : "password"
  );
  const [sshPassword, setSshPassword] = useState("");
  const [sshPrivateKey, setSshPrivateKey] = useState("");
  const [sshPassphrase, setSshPassphrase] = useState("");
  const [clearSshHostKey, setClearSshHostKey] = useState(false);

  const handleEngineChange = (next: EngineKind) => {
    setEngine(next);
    if (!isEdit) {
      const def = DEFAULT_PORTS[next];
      setPort(def ? String(def) : "");
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setSubmitting(true);

    try {
      const payload: ConnectionFormPayload = {
        name: name.trim(),
        engine,
        host: engine === "sqlite" ? null : host.trim() || null,
        port: engine === "sqlite" || !port ? null : Number(port),
        database_name: engine === "sqlite" ? null : databaseName.trim() || null,
        sqlite_path: engine === "sqlite" ? sqlitePath.trim() || null : null,
        username: engine === "sqlite" ? null : username.trim() || null,
        password: clearPassword ? undefined : password || undefined,
        clear_password: isEdit && clearPassword ? true : undefined,
        ssl_mode: sslMode,
        ssl_ca_pem: sslCaPem.trim() || null,
        ssl_client_cert_pem: sslClientCertPem.trim() || null,
        ssl_client_key_pem: sslClientKeyPem || undefined,
        ssh_enabled: engine === "sqlite" ? false : sshEnabled,
        ssh_host: sshEnabled ? sshHost.trim() || null : null,
        ssh_port: sshEnabled && sshPort ? Number(sshPort) : null,
        ssh_username: sshEnabled ? sshUsername.trim() || null : null,
        ssh_auth_kind: sshEnabled ? sshAuthKind : null,
        ssh_password: sshEnabled && sshPassword ? sshPassword : undefined,
        ssh_private_key: sshEnabled && sshPrivateKey ? sshPrivateKey : undefined,
        ssh_passphrase: sshEnabled && sshPassphrase ? sshPassphrase : undefined,
        clear_ssh_host_key: isEdit && clearSshHostKey ? true : undefined,
        is_read_only: isReadOnly,
        timezone: engine === "sqlite" ? null : timezone.trim() || null,
      };
      await onSave(payload);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to save connection");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <ModalShell
      onClose={onClose}
      ariaLabel={isEdit ? `Edit Connection: ${initial?.name}` : "New Database Connection"}
    >
      <div className="flex max-h-[90vh] w-full max-w-2xl flex-col overflow-hidden rounded-xl border border-slate-800 bg-slate-900 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 px-6 py-4">
          <h2 className="text-base font-semibold text-white">
            {isEdit ? `Edit Connection: ${initial?.name}` : "New Database Connection"}
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
            className="rounded-md p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="flex gap-1 border-b border-slate-800 bg-slate-950/50 px-6 pt-3">
          {(
            [
              { id: "general", label: "General" },
              { id: "ssl", label: "SSL / TLS" },
              { id: "ssh", label: "SSH Tunnel" },
            ] as const
          ).map((t) => (
            <button
              key={t.id}
              type="button"
              disabled={engine === "sqlite" && t.id !== "general"}
              onClick={() => setTab(t.id)}
              className={[
                "rounded-t-md px-4 py-2 text-xs font-medium transition-colors disabled:opacity-40",
                tab === t.id
                  ? "border-b-2 border-indigo-500 bg-slate-900 text-indigo-300"
                  : "text-slate-400 hover:text-slate-200",
              ].join(" ")}
            >
              {t.label}
            </button>
          ))}
        </div>

        <form onSubmit={handleSubmit} className="flex-1 space-y-4 overflow-y-auto p-6">
          {error && (
            <div className="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-2.5 text-xs text-rose-200">
              {error}
            </div>
          )}

          {tab === "general" && (
            <div className="space-y-4">
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    Connection Name
                  </label>
                  <input
                    required
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="e.g. Prod PostgreSQL"
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    Engine
                  </label>
                  <select
                    value={engine}
                    onChange={(e) => handleEngineChange(e.target.value as EngineKind)}
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
                  >
                    <option value="postgres">PostgreSQL</option>
                    <option value="mysql">MySQL</option>
                    <option value="mariadb">MariaDB</option>
                    <option value="sqlite">SQLite (File)</option>
                  </select>
                </div>
              </div>

              {engine === "sqlite" ? (
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    SQLite File Path
                  </label>
                  <input
                    required
                    value={sqlitePath}
                    onChange={(e) => setSqlitePath(e.target.value)}
                    placeholder="/data/app.db"
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                  />
                </div>
              ) : (
                <>
                  <div className="grid grid-cols-3 gap-4">
                    <div className="col-span-2">
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        Host
                      </label>
                      <input
                        required
                        value={host}
                        onChange={(e) => setHost(e.target.value)}
                        placeholder="host.docker.internal or db.example.com"
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        Port
                      </label>
                      <input
                        type="number"
                        value={port}
                        onChange={(e) => setPort(e.target.value)}
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                  </div>

                  <div className="grid grid-cols-3 gap-4">
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        Database
                      </label>
                      <input
                        value={databaseName}
                        onChange={(e) => setDatabaseName(e.target.value)}
                        placeholder="postgres"
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        Username
                      </label>
                      <input
                        value={username}
                        onChange={(e) => setUsername(e.target.value)}
                        placeholder="postgres"
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        Password
                      </label>
                      <input
                        type="password"
                        autoComplete="new-password"
                        disabled={clearPassword}
                        value={password}
                        onChange={(e) => setPassword(e.target.value)}
                        placeholder={
                          clearPassword
                            ? "Password will be cleared"
                            : isEdit && initial?.has_password
                              ? "•••••••• (unchanged)"
                              : "Optional"
                        }
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none disabled:opacity-50"
                      />
                      {isEdit && initial?.has_password && (
                        <label className="mt-1.5 flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-400">
                          <input
                            type="checkbox"
                            checked={clearPassword}
                            onChange={(e) => {
                              setClearPassword(e.target.checked);
                              if (e.target.checked) setPassword("");
                            }}
                            className="h-3 w-3 rounded border-slate-600 bg-slate-900 text-rose-500"
                          />
                          Clear saved password
                        </label>
                      )}
                    </div>
                  </div>
                </>
              )}

              {engine !== "sqlite" && (
                <div>
                  <label className="mb-1 flex items-center gap-1.5 text-xs font-medium text-slate-300">
                    <Clock className="h-3.5 w-3.5 text-indigo-400" />
                    Session Timezone (Optional)
                  </label>
                  <input
                    list="otdb-timezone-presets"
                    value={timezone}
                    onChange={(e) => setTimezone(e.target.value)}
                    placeholder="Server default (e.g. UTC, Asia/Jakarta, +07:00)"
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                  />
                  <datalist id="otdb-timezone-presets">
                    <option value="UTC" />
                    <option value="Asia/Jakarta" />
                    <option value="Asia/Singapore" />
                    <option value="Asia/Tokyo" />
                    <option value="America/New_York" />
                    <option value="America/Los_Angeles" />
                    <option value="Europe/London" />
                    <option value="+07:00" />
                    <option value="+00:00" />
                  </datalist>
                  <p className="mt-1 text-[11px] text-slate-400">
                    Applied on connect via <code className="text-slate-300">SET TIME ZONE</code>{" "}
                    (PostgreSQL) or <code className="text-slate-300">SET time_zone</code>{" "}
                    (MySQL/MariaDB). Leave blank for the database server default.
                  </p>
                </div>
              )}

              <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-amber-500/30 bg-amber-950/20 p-3.5">
                <input
                  type="checkbox"
                  checked={isReadOnly}
                  onChange={(e) => setIsReadOnly(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-slate-600 bg-slate-900 text-amber-500"
                />
                <div className="text-xs">
                  <div className="flex items-center gap-1.5 font-semibold text-amber-300">
                    <Lock className="h-3.5 w-3.5" />
                    Read-Only Safety Lock
                  </div>
                  <p className="mt-0.5 text-slate-400">
                    Blocks accidental writes, DDL, restores, and target migration writes at both
                    middleware and database session levels.
                  </p>
                </div>
              </label>
            </div>
          )}

          {tab === "ssl" && (
            <div className="space-y-4">
              <div className="flex items-start gap-2.5 rounded-lg border border-amber-500/30 bg-amber-950/25 p-3 text-xs text-amber-200">
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
                <div>
                  <span className="font-semibold text-amber-300">Not Yet Tested:</span>{" "}
                  SSL/TLS certificate verification modes have not yet been tested against live
                  remote targets.
                </div>
              </div>
              <div>
                <label className="mb-1 flex items-center gap-1.5 text-xs font-medium text-slate-300">
                  <Shield className="h-3.5 w-3.5 text-emerald-400" />
                  SSL / TLS Mode
                </label>
                <select
                  value={sslMode}
                  onChange={(e) => setSslMode(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
                >
                  <option value="disable">disable</option>
                  <option value="prefer">prefer</option>
                  <option value="require">require</option>
                  <option value="verify-ca">verify-ca</option>
                  <option value="verify-full">verify-full</option>
                </select>
              </div>
              <div>
                <label className="mb-1 block text-xs font-medium text-slate-300">
                  CA Certificate (PEM)
                </label>
                <textarea
                  rows={3}
                  value={sslCaPem}
                  onChange={(e) => setSslCaPem(e.target.value)}
                  placeholder="-----BEGIN CERTIFICATE-----"
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 p-2.5 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    Client Certificate (PEM)
                  </label>
                  <textarea
                    rows={3}
                    value={sslClientCertPem}
                    onChange={(e) => setSslClientCertPem(e.target.value)}
                    placeholder="-----BEGIN CERTIFICATE-----"
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 p-2.5 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-300">
                    Client Private Key (Encrypted at Rest)
                  </label>
                  <textarea
                    rows={3}
                    value={sslClientKeyPem}
                    onChange={(e) => setSslClientKeyPem(e.target.value)}
                    placeholder={
                      isEdit && initial?.has_ssl_client_key
                        ? "Encrypted key stored (leave blank to keep)"
                        : "-----BEGIN PRIVATE KEY-----"
                    }
                    className="w-full rounded-lg border border-slate-700 bg-slate-950 p-2.5 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                  />
                </div>
              </div>
            </div>
          )}

          {tab === "ssh" && (
            <div className="space-y-4">
              <div className="flex items-start gap-2.5 rounded-lg border border-amber-500/30 bg-amber-950/25 p-3 text-xs text-amber-200">
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
                <div>
                  <span className="font-semibold text-amber-300">Not Yet Tested:</span>{" "}
                  SSH bastion tunneling has not yet been tested against live SSH servers.
                </div>
              </div>
              <label className="flex cursor-pointer items-center gap-2.5 text-sm font-medium text-slate-200">
                <input
                  type="checkbox"
                  checked={sshEnabled}
                  onChange={(e) => setSshEnabled(e.target.checked)}
                  className="h-4 w-4 rounded border-slate-600 bg-slate-900 text-indigo-500"
                />
                <Terminal className="h-4 w-4 text-indigo-400" />
                Connect via SSH Bastion Tunnel
              </label>

              {sshEnabled && (
                <>
                  <div className="grid grid-cols-3 gap-4">
                    <div className="col-span-2">
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        SSH Host
                      </label>
                      <input
                        required
                        value={sshHost}
                        onChange={(e) => setSshHost(e.target.value)}
                        placeholder="bastion.example.com"
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        SSH Port
                      </label>
                      <input
                        type="number"
                        value={sshPort}
                        onChange={(e) => setSshPort(e.target.value)}
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-4">
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        SSH Username
                      </label>
                      <input
                        required
                        value={sshUsername}
                        onChange={(e) => setSshUsername(e.target.value)}
                        placeholder="ubuntu"
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        Auth Method
                      </label>
                      <select
                        value={sshAuthKind}
                        onChange={(e) =>
                          setSshAuthKind(e.target.value as "password" | "private_key")
                        }
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
                      >
                        <option value="password">Password</option>
                        <option value="private_key">Private Key (PEM/OpenSSH)</option>
                      </select>
                    </div>
                  </div>

                  {sshAuthKind === "password" ? (
                    <div>
                      <label className="mb-1 block text-xs font-medium text-slate-300">
                        SSH Password
                      </label>
                      <input
                        type="password"
                        value={sshPassword}
                        onChange={(e) => setSshPassword(e.target.value)}
                        placeholder={
                          isEdit && initial?.has_ssh_password
                            ? "•••••••• (unchanged)"
                            : "Enter SSH password"
                        }
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                  ) : (
                    <div className="space-y-3">
                      <div>
                        <label className="mb-1 block text-xs font-medium text-slate-300">
                          SSH Private Key
                        </label>
                        <textarea
                          rows={4}
                          value={sshPrivateKey}
                          onChange={(e) => setSshPrivateKey(e.target.value)}
                          placeholder={
                            isEdit && initial?.has_ssh_private_key
                              ? "Encrypted private key stored (leave blank to keep)"
                              : "-----BEGIN OPENSSH PRIVATE KEY-----"
                          }
                          className="w-full rounded-lg border border-slate-700 bg-slate-950 p-2.5 font-mono text-xs text-white focus:border-indigo-500 focus:outline-none"
                        />
                      </div>
                      <div>
                        <label className="mb-1 block text-xs font-medium text-slate-300">
                          Key Passphrase (Optional)
                        </label>
                        <input
                          type="password"
                          value={sshPassphrase}
                          onChange={(e) => setSshPassphrase(e.target.value)}
                          placeholder={
                            isEdit && initial?.has_ssh_passphrase
                              ? "•••••••• (unchanged)"
                              : "Optional key passphrase"
                          }
                          className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-indigo-500 focus:outline-none"
                        />
                      </div>
                    </div>
                  )}

                  {isEdit && initial?.ssh_host_key_sha256 && (
                    <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-3 text-xs">
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-medium text-slate-300">
                          Pinned SSH Host Key (SHA-256)
                        </span>
                        <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-amber-300">
                          <input
                            type="checkbox"
                            checked={clearSshHostKey}
                            onChange={(e) => setClearSshHostKey(e.target.checked)}
                            className="h-3.5 w-3.5 rounded border-slate-700 bg-slate-900 text-amber-500"
                          />
                          Reset pinned host key
                        </label>
                      </div>
                      <code className="mt-1.5 block break-all font-mono text-[11px] text-slate-400">
                        {initial.ssh_host_key_sha256}
                      </code>
                    </div>
                  )}
                </>
              )}
            </div>
          )}

          <div className="flex justify-end gap-3 border-t border-slate-800 pt-4">
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              {submitting ? "Saving..." : isEdit ? "Save Changes" : "Create Connection"}
            </button>
          </div>
        </form>
      </div>
    </ModalShell>
  );
}
