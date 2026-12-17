import { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Cpu,
  HardDrive,
  Package,
  Plug,
  RefreshCw,
  Server,
  Zap,
} from 'lucide-react';
import { Button } from './ui/button';
import {
  discoverLocalRuntime,
  registerLocalApp,
  registerLocalServer,
  type DiscoveredLocalApp,
  type DiscoveredServer,
  type GpuAdapterSummary,
  type LocalRuntimeSnapshot,
} from '../acp/local-runtime';

export interface LocalRuntimePanelProps {
  /**
   * - `'all'`: Show GPU load, live servers, local model files, and discovered local apps.
   * - `'runtime'`: Focus on GPU load (VRAMorama / nvidia-smi), live model servers, and local models.
   * - `'apps'`: Focus on discovered local GDK / MCP apps with a compact GPU status strip.
   */
  mode?: 'all' | 'runtime' | 'apps';
  /** Auto-refresh interval in milliseconds (0 disables polling). Defaults to 15000ms. */
  pollIntervalMs?: number;
  onServerRegistered?: (providerId: string, model: string) => void;
  onAppRegistered?: (configKey: string) => void;
}

function formatGiBFromMiB(mib: number): string {
  return `${(mib / 1024).toFixed(1)} GiB`;
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${(bytes / 1024).toFixed(0)} KB`;
}

function vramUsagePercent(adapter: GpuAdapterSummary): number {
  if (!adapter.totalMib) return 0;
  return Math.min(100, Math.max(0, (adapter.usedMib / adapter.totalMib) * 100));
}

function vramBarClass(pct: number, hasSpill: boolean): string {
  if (hasSpill || pct >= 92) return 'bg-red-500';
  if (pct >= 75) return 'bg-amber-500';
  return 'bg-emerald-500';
}

export function LocalRuntimePanel({
  mode = 'all',
  pollIntervalMs = 15000,
  onServerRegistered,
  onAppRegistered,
}: LocalRuntimePanelProps) {
  const [snapshot, setSnapshot] = useState<LocalRuntimeSnapshot | null>(null);
  const [loading, setLoading] = useState<boolean>(true);
  const [refreshing, setRefreshing] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const refresh = useCallback(async (isInitial = false) => {
    if (isInitial) {
      setLoading(true);
    } else {
      setRefreshing(true);
    }
    try {
      const data = await discoverLocalRuntime();
      setSnapshot(data);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    refresh(true);
    if (!pollIntervalMs || pollIntervalMs <= 0) return;
    const handle = window.setInterval(() => {
      refresh(false);
    }, pollIntervalMs);
    return () => window.clearInterval(handle);
  }, [refresh, pollIntervalMs]);

  const handleConnectServer = async (server: DiscoveredServer) => {
    setBusyId(server.id);
    setStatusMessage(null);
    try {
      const modelIds = server.models.map((m) => m.id);
      const firstModel = server.models[0];
      const res = await registerLocalServer({
        baseUrl: server.baseUrl,
        displayName: server.label,
        kind: server.kind,
        model: firstModel?.id,
        models: modelIds,
        contextLimit: firstModel?.contextLimit,
        setActive: true,
      });
      setStatusMessage(
        `${res.reusedExisting ? 'Activated' : 'Connected'} ${res.displayName} (${res.model})`
      );
      onServerRegistered?.(res.providerId, res.model);
      await refresh(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleInstallApp = async (app: DiscoveredLocalApp) => {
    setBusyId(app.id);
    setStatusMessage(null);
    try {
      const res = await registerLocalApp({
        id: app.id,
        name: app.name,
        description: app.description,
        command: app.command,
        args: app.args,
        cwd: app.cwd,
        enabled: true,
      });
      setStatusMessage(`Added "${app.name}" to Goose extensions (${res.configKey})`);
      onAppRegistered?.(res.configKey);
      await refresh(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  };

  const showRuntime = mode === 'all' || mode === 'runtime';
  const showApps = mode === 'all' || mode === 'apps';
  const primaryAdapter = snapshot?.gpu.adapters[0];
  const hasSpill = (primaryAdapter?.spilled.length ?? 0) > 0;
  const isPowerCapped = snapshot?.gpu.power?.capped ?? false;

  return (
    <div className="space-y-4 rounded-lg border border-border-subtle bg-background-secondary/40 p-4">
      {/* Header & Refresh */}
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <Activity className="h-4 w-4 shrink-0 text-text-default" />
          <h4 className="text-sm font-medium text-text-default truncate">
            {mode === 'apps'
              ? 'Auto-Detected Local Apps & GPU'
              : 'Live Local Runtime & GPU Telemetry'}
          </h4>
          {snapshot?.gpu.source && snapshot.gpu.source !== 'unavailable' && (
            <span className="rounded bg-background-default px-2 py-0.5 text-[11px] font-mono text-text-muted border border-border-subtle">
              {snapshot.gpu.source}
            </span>
          )}
        </div>
        <Button
          variant="outline"
          size="sm"
          onClick={() => refresh(false)}
          disabled={loading || refreshing}
          className="h-7 gap-1.5 text-xs"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? 'animate-spin' : ''}`} />
          Scan
        </Button>
      </div>

      {statusMessage && (
        <div className="flex items-center gap-2 rounded border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-400">
          <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
          <span>{statusMessage}</span>
        </div>
      )}

      {error && (
        <div className="flex items-center gap-2 rounded border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-400">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
          <span>{error}</span>
        </div>
      )}

      {loading && !snapshot ? (
        <div className="text-xs text-text-muted py-2">
          Scanning GPU telemetry, local model servers, and local apps…
        </div>
      ) : (
        <>
          {/* GPU & VRAMorama Status */}
          {primaryAdapter ? (
            <div className="rounded-md border border-border-subtle bg-background-default p-3 space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2 min-w-0">
                  <Cpu className="h-4 w-4 shrink-0 text-text-muted" />
                  <span className="text-xs font-medium text-text-default truncate">
                    {primaryAdapter.name}
                  </span>
                </div>
                <div className="flex items-center gap-2 text-xs font-mono text-text-muted">
                  <span>
                    {formatGiBFromMiB(primaryAdapter.usedMib)} /{' '}
                    {formatGiBFromMiB(primaryAdapter.totalMib)}
                  </span>
                  {primaryAdapter.availableMib !== undefined && (
                    <span className="text-emerald-400">
                      ({formatGiBFromMiB(primaryAdapter.availableMib)} avail)
                    </span>
                  )}
                  {snapshot?.gpu.power && (
                    <span
                      className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] ${
                        isPowerCapped
                          ? 'bg-red-500/15 text-red-400'
                          : 'bg-background-secondary text-text-muted'
                      }`}
                    >
                      <Zap className="h-3 w-3" />
                      {snapshot.gpu.power.drawW.toFixed(0)}W /{' '}
                      {snapshot.gpu.power.enforcedLimitW.toFixed(0)}W
                      {isPowerCapped ? ' CAPPED' : ''}
                    </span>
                  )}
                </div>
              </div>

              <div className="h-2 w-full rounded-full bg-background-secondary overflow-hidden">
                <div
                  className={`h-full transition-all duration-300 ${vramBarClass(
                    vramUsagePercent(primaryAdapter),
                    hasSpill
                  )}`}
                  style={{ width: `${vramUsagePercent(primaryAdapter).toFixed(1)}%` }}
                />
              </div>

              {(hasSpill || (snapshot?.gpu.leases.length ?? 0) > 0) && (
                <div className="flex flex-wrap items-center gap-2 pt-0.5 text-[11px] text-text-muted">
                  {hasSpill && (
                    <span className="inline-flex items-center gap-1 rounded bg-amber-500/15 px-2 py-0.5 text-amber-400">
                      <AlertTriangle className="h-3 w-3" />
                      VRAM spill detected ({primaryAdapter.spilled.length} proc)
                    </span>
                  )}
                  {snapshot?.gpu.leases.map((lease) => (
                    <span
                      key={lease.id}
                      className="rounded border border-border-subtle bg-background-secondary px-2 py-0.5 font-mono"
                    >
                      lease {lease.owner}: {lease.vramMib} MiB ({lease.state})
                    </span>
                  ))}
                </div>
              )}
            </div>
          ) : (
            <div className="text-xs text-text-muted">
              GPU telemetry unavailable ({snapshot?.gpu.error || 'no local GPU monitor detected'}).
            </div>
          )}

          {/* Live Local Model Servers */}
          {showRuntime && (
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-1.5 text-xs font-medium text-text-default">
                  <Server className="h-3.5 w-3.5 text-text-muted" />
                  <span>
                    Live Local Model Servers ({snapshot?.servers.length ?? 0})
                  </span>
                </div>
                <span className="text-[11px] text-text-muted">
                  Probed ports 18090, 18097, 18190, 11434, 8080, 8000, 1234
                </span>
              </div>

              {snapshot && snapshot.servers.length > 0 ? (
                <div className="space-y-2">
                  {snapshot.servers.map((server) => (
                    <div
                      key={server.id}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border-subtle bg-background-default p-3"
                    >
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="inline-block h-2 w-2 rounded-full bg-emerald-500" />
                          <span className="text-xs font-medium text-text-default">
                            {server.label}
                          </span>
                          <span className="font-mono text-[11px] text-text-muted">
                            {server.baseUrl}
                          </span>
                          <span className="text-[11px] text-text-muted">
                            {server.latencyMs}ms
                          </span>
                        </div>
                        <div className="text-[11px] text-text-muted truncate">
                          {server.models.length > 0
                            ? `Models: ${server.models
                                .slice(0, 3)
                                .map((m) => m.id)
                                .join(', ')}${server.models.length > 3 ? ` (+${server.models.length - 3})` : ''}`
                            : 'Reachable (no models reported)'}
                        </div>
                      </div>
                      <Button
                        size="sm"
                        variant={server.alreadyConfigured ? 'outline' : 'default'}
                        disabled={busyId === server.id}
                        onClick={() => handleConnectServer(server)}
                        className="h-7 gap-1.5 text-xs shrink-0"
                      >
                        <Plug className="h-3.5 w-3.5" />
                        {busyId === server.id
                          ? 'Connecting…'
                          : server.alreadyConfigured
                            ? 'Use Server'
                            : 'Connect & Use'}
                      </Button>
                    </div>
                  ))}
                </div>
              ) : (
                <div className="rounded-md border border-dashed border-border-subtle p-3 text-xs text-text-muted">
                  No local model serving servers responded right now. Start Ollama, llama-server,
                  vLLM, LM Studio, or Squid5080 and click Scan to connect in one click.
                </div>
              )}

              {/* Discovered Local Model Weights */}
              {snapshot && snapshot.localModels.length > 0 && (
                <div className="pt-1 space-y-1.5">
                  <div className="flex items-center gap-1.5 text-xs font-medium text-text-default">
                    <HardDrive className="h-3.5 w-3.5 text-text-muted" />
                    <span>
                      Discovered Local Model Weights ({snapshot.localModels.length})
                    </span>
                  </div>
                  <div className="grid gap-1.5 sm:grid-cols-2">
                    {snapshot.localModels.slice(0, 8).map((m) => (
                      <div
                        key={m.path}
                        className="flex items-center justify-between gap-2 rounded border border-border-subtle bg-background-default px-2.5 py-1.5 text-xs"
                        title={m.path}
                      >
                        <span className="truncate font-mono text-text-default">{m.name}</span>
                        <span className="shrink-0 text-[11px] text-text-muted">
                          {m.format} · {formatBytes(m.sizeBytes)}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Auto-Detected Local GDK / MCP Apps */}
          {showApps && (
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-1.5 text-xs font-medium text-text-default">
                  <Package className="h-3.5 w-3.5 text-text-muted" />
                  <span>
                    Discovered Local GDK &amp; MCP Apps ({snapshot?.apps.length ?? 0})
                  </span>
                </div>
                <span className="text-[11px] text-text-muted">
                  Auto-scanned workspace directories — no file picker needed
                </span>
              </div>

              {snapshot && snapshot.apps.length > 0 ? (
                <div className="grid gap-2 sm:grid-cols-2">
                  {snapshot.apps.map((app) => (
                    <div
                      key={app.id}
                      className="flex flex-col justify-between gap-2 rounded-md border border-border-subtle bg-background-default p-3"
                    >
                      <div className="space-y-1 min-w-0">
                        <div className="flex items-center justify-between gap-2">
                          <span className="text-xs font-medium text-text-default truncate">
                            {app.name}
                          </span>
                          <div className="flex items-center gap-1 shrink-0">
                            <span className="rounded bg-background-secondary px-1.5 py-0.5 text-[10px] font-mono text-text-muted">
                              {app.kind}
                            </span>
                            {!app.built && (
                              <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-400">
                                not built
                              </span>
                            )}
                          </div>
                        </div>
                        <p className="text-[11px] text-text-muted line-clamp-2">
                          {app.description}
                        </p>
                        <p
                          className="text-[10px] font-mono text-text-muted truncate"
                          title={app.sourceDir}
                        >
                          {app.sourceDir}
                        </p>
                      </div>

                      <div className="flex items-center justify-between gap-2 pt-1">
                        {app.installed ? (
                          <span className="inline-flex items-center gap-1 text-[11px] text-emerald-400">
                            <CheckCircle2 className="h-3.5 w-3.5" />
                            {app.enabled ? 'Installed & Enabled' : 'Installed (Disabled)'}
                          </span>
                        ) : (
                          <span className="text-[11px] text-text-muted">Ready to add</span>
                        )}
                        <Button
                          size="sm"
                          variant={app.installed ? 'outline' : 'default'}
                          disabled={!app.built || busyId === app.id}
                          onClick={() => handleInstallApp(app)}
                          className="h-7 text-xs"
                        >
                          {busyId === app.id
                            ? 'Adding…'
                            : app.installed
                              ? 'Re-sync'
                              : 'Add to Goose'}
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              ) : (
                <div className="rounded-md border border-dashed border-border-subtle p-3 text-xs text-text-muted">
                  No local GDK or MCP apps found in workspace folders. Place a{' '}
                  <code>gdk-app.json</code> manifest or <code>*-gdk</code> project in your GitHub
                  or tools folder and click Scan.
                </div>
              )}
            </div>
          )}
        </>
      )}
    </div>
  );
}
