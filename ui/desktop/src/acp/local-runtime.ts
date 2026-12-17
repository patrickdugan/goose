import { getAcpClient } from './acpConnection';

export const METHOD_LOCAL_RUNTIME_DISCOVER = '_goose/unstable/local-runtime/discover';
export const METHOD_LOCAL_RUNTIME_REGISTER_SERVER = '_goose/unstable/local-runtime/register-server';
export const METHOD_LOCAL_RUNTIME_REGISTER_APP = '_goose/unstable/local-runtime/register-app';

export interface GpuSpillEntry {
  pid: number;
  name: string;
  dedicatedMib: number;
  sharedMib: number;
}

export interface GpuProcessEntry {
  pid: number;
  name: string;
  mib: number;
  utilPct?: number;
  owner?: string;
  lease?: string;
}

export interface GpuAdapterSummary {
  name: string;
  totalMib: number;
  usedMib: number;
  reservedMib?: number;
  availableMib?: number;
  sharedMib?: number;
  headroomMib?: number;
  unleasedMib?: number;
  utilPct?: number;
  spilled: GpuSpillEntry[];
  processes: GpuProcessEntry[];
}

export interface GpuLeaseSummary {
  id: string;
  state: string;
  vramMib: number;
  usingMib: number;
  owner: string;
  cmd?: string;
  deferred: boolean;
}

export interface GpuPowerSummary {
  drawW: number;
  enforcedLimitW: number;
  defaultLimitW: number;
  utilPct: number;
  capped: boolean;
}

export interface GpuLoadSummary {
  source: 'vramorama' | 'nvidia-smi' | 'unavailable' | string;
  vramoramaPath?: string;
  adapters: GpuAdapterSummary[];
  leases: GpuLeaseSummary[];
  power?: GpuPowerSummary;
  error?: string;
}

export interface DiscoveredServerModel {
  id: string;
  contextLimit?: number;
}

export interface DiscoveredServer {
  id: string;
  label: string;
  kind: 'openai' | 'ollama' | string;
  baseUrl: string;
  port: number;
  models: DiscoveredServerModel[];
  alreadyConfigured: boolean;
  configuredProviderId?: string;
  latencyMs: number;
}

export interface DiscoveredLocalModel {
  name: string;
  path: string;
  format: 'gguf' | 'safetensors' | string;
  sizeBytes: number;
}

export interface DiscoveredLocalApp {
  id: string;
  name: string;
  description: string;
  kind: 'gdk-app' | 'mcp-stdio' | string;
  sourceDir: string;
  command: string;
  args: string[];
  cwd?: string;
  uiResource?: string;
  skillsDir?: string;
  built: boolean;
  installed: boolean;
  enabled: boolean;
  configKey?: string;
}

export interface LocalRuntimeSnapshot {
  scannedAt: string;
  gpu: GpuLoadSummary;
  servers: DiscoveredServer[];
  localModels: DiscoveredLocalModel[];
  apps: DiscoveredLocalApp[];
}

export interface DiscoverLocalRuntimeParams {
  extraAppDirs?: string[];
  extraModelDirs?: string[];
  extraPorts?: number[];
}

export interface RegisterLocalServerParams {
  baseUrl: string;
  displayName?: string;
  kind?: string;
  model?: string;
  models?: string[];
  contextLimit?: number;
  setActive?: boolean;
}

export interface RegisterLocalServerResponse {
  providerId: string;
  displayName: string;
  baseUrl: string;
  model: string;
  activated: boolean;
  reusedExisting: boolean;
}

export interface RegisterLocalAppParams {
  id?: string;
  name: string;
  description?: string;
  command: string;
  args?: string[];
  cwd?: string;
  enabled?: boolean;
}

export interface RegisterLocalAppResponse {
  configKey: string;
  name: string;
  enabled: boolean;
}

export async function discoverLocalRuntime(
  params: DiscoverLocalRuntimeParams = {}
): Promise<LocalRuntimeSnapshot> {
  const client = await getAcpClient();
  const raw = await client.connection.agent.request(METHOD_LOCAL_RUNTIME_DISCOVER, params);
  return raw as LocalRuntimeSnapshot;
}

export async function registerLocalServer(
  params: RegisterLocalServerParams
): Promise<RegisterLocalServerResponse> {
  const client = await getAcpClient();
  const raw = await client.connection.agent.request(METHOD_LOCAL_RUNTIME_REGISTER_SERVER, params);
  return raw as RegisterLocalServerResponse;
}

export async function registerLocalApp(
  params: RegisterLocalAppParams
): Promise<RegisterLocalAppResponse> {
  const client = await getAcpClient();
  const raw = await client.connection.agent.request(METHOD_LOCAL_RUNTIME_REGISTER_APP, params);
  return raw as RegisterLocalAppResponse;
}
