use super::*;
use crate::agents::extension::Envs;
use crate::config::declarative_providers;
use crate::config::extensions::ExtensionEntry;
use goose_providers::base::ModelInfo;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const METHOD_LOCAL_RUNTIME_DISCOVER: &str = "_goose/unstable/local-runtime/discover";
pub const METHOD_LOCAL_RUNTIME_REGISTER_SERVER: &str =
    "_goose/unstable/local-runtime/register-server";
pub const METHOD_LOCAL_RUNTIME_REGISTER_APP: &str = "_goose/unstable/local-runtime/register-app";

const SERVER_PROBE_TIMEOUT_MS: u64 = 400;
const CLI_TELEMETRY_TIMEOUT_SECS: u64 = 3;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuntimeDiscoverRequest {
    #[serde(default)]
    pub extra_app_dirs: Vec<String>,
    #[serde(default)]
    pub extra_model_dirs: Vec<String>,
    #[serde(default)]
    pub extra_ports: Vec<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuntimeSnapshot {
    pub scanned_at: String,
    pub gpu: GpuLoadSummary,
    pub servers: Vec<DiscoveredServer>,
    pub local_models: Vec<DiscoveredLocalModel>,
    pub apps: Vec<DiscoveredLocalApp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuLoadSummary {
    /// `"vramorama"`, `"nvidia-smi"`, or `"unavailable"`.
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vramorama_path: Option<String>,
    pub adapters: Vec<GpuAdapterSummary>,
    pub leases: Vec<GpuLeaseSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<GpuPowerSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuAdapterSummary {
    pub name: String,
    pub total_mib: u64,
    pub used_mib: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reserved_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headroom_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unleased_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub util_pct: Option<u64>,
    #[serde(default)]
    pub spilled: Vec<GpuSpillEntry>,
    #[serde(default)]
    pub processes: Vec<GpuProcessEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSpillEntry {
    pub pid: u32,
    pub name: String,
    pub dedicated_mib: u64,
    pub shared_mib: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuProcessEntry {
    pub pid: u32,
    pub name: String,
    pub mib: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub util_pct: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuLeaseSummary {
    pub id: String,
    pub state: String,
    pub vram_mib: u64,
    pub using_mib: u64,
    pub owner: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cmd: Option<String>,
    #[serde(default)]
    pub deferred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuPowerSummary {
    pub draw_w: f64,
    pub enforced_limit_w: f64,
    pub default_limit_w: f64,
    pub util_pct: u64,
    pub capped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredServer {
    pub id: String,
    pub label: String,
    /// `"openai"` or `"ollama"`.
    pub kind: String,
    pub base_url: String,
    pub port: u16,
    pub models: Vec<DiscoveredServerModel>,
    pub already_configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configured_provider_id: Option<String>,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredServerModel {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredLocalModel {
    pub name: String,
    pub path: String,
    /// `"gguf"` or `"safetensors"`.
    pub format: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredLocalApp {
    pub id: String,
    pub name: String,
    pub description: String,
    /// `"gdk-app"` or `"mcp-stdio"`.
    pub kind: String,
    pub source_dir: String,
    pub command: String,
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_resource: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills_dir: Option<String>,
    pub built: bool,
    pub installed: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterLocalServerRequest {
    pub base_url: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub context_limit: Option<usize>,
    #[serde(default = "default_true")]
    pub set_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterLocalServerResponse {
    pub provider_id: String,
    pub display_name: String,
    pub base_url: String,
    pub model: String,
    pub activated: bool,
    pub reused_existing: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterLocalAppRequest {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterLocalAppResponse {
    pub config_key: String,
    pub name: String,
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct GdkAppManifest {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    bin: Option<String>,
    #[serde(default)]
    mcp_args: Vec<String>,
    #[serde(default)]
    ui_resource: Option<String>,
    #[serde(default)]
    skills_dir: Option<String>,
}

#[derive(Clone, Copy)]
struct ServerProbeSpec {
    port: u16,
    label: &'static str,
    kind: &'static str,
}

const DEFAULT_SERVER_PROBES: &[ServerProbeSpec] = &[
    ServerProbeSpec {
        port: 18090,
        label: "Local NVFP4 / Squid Server",
        kind: "openai",
    },
    ServerProbeSpec {
        port: 18097,
        label: "Local OpenAI Relay / Middleware",
        kind: "openai",
    },
    ServerProbeSpec {
        port: 18190,
        label: "Local NPU / Deli Server",
        kind: "openai",
    },
    ServerProbeSpec {
        port: 11434,
        label: "Ollama",
        kind: "ollama",
    },
    ServerProbeSpec {
        port: 8080,
        label: "llama.cpp / LocalAI",
        kind: "openai",
    },
    ServerProbeSpec {
        port: 8000,
        label: "vLLM / SGLang",
        kind: "openai",
    },
    ServerProbeSpec {
        port: 1234,
        label: "LM Studio",
        kind: "openai",
    },
];

impl GooseAcpAgent {
    pub(super) async fn on_local_runtime_discover(
        &self,
        req: LocalRuntimeDiscoverRequest,
    ) -> Result<LocalRuntimeSnapshot, agent_client_protocol::Error> {
        let extra_ports = req.extra_ports.clone();
        let extra_app_dirs = req.extra_app_dirs.clone();
        let extra_model_dirs = req.extra_model_dirs.clone();

        let (gpu, servers, local_models, apps) = tokio::join!(
            collect_gpu_telemetry(),
            probe_local_servers(&extra_ports),
            tokio::task::spawn_blocking(move || scan_local_models(&extra_model_dirs)),
            tokio::task::spawn_blocking(move || scan_local_apps(&extra_app_dirs)),
        );

        let local_models = local_models.unwrap_or_default();
        let apps = apps.unwrap_or_default();

        Ok(LocalRuntimeSnapshot {
            scanned_at: chrono::Utc::now().to_rfc3339(),
            gpu,
            servers,
            local_models,
            apps,
        })
    }

    pub(super) async fn on_local_runtime_register_server(
        &self,
        req: RegisterLocalServerRequest,
    ) -> Result<RegisterLocalServerResponse, agent_client_protocol::Error> {
        let normalized_url = normalize_loopback_base_url(&req.base_url)
            .map_err(|msg| agent_client_protocol::Error::invalid_params().data(msg))?;

        let kind = req
            .kind
            .as_deref()
            .unwrap_or("openai")
            .trim()
            .to_ascii_lowercase();
        let engine = match kind.as_str() {
            "ollama" => "ollama",
            _ => "openai",
        };

        let mut model_names: Vec<String> = req
            .models
            .iter()
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .collect();
        if let Some(primary) = req
            .model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
        {
            if !model_names.iter().any(|m| m == primary) {
                model_names.insert(0, primary.to_string());
            }
        }
        if model_names.is_empty() {
            model_names.push("local-model".to_string());
        }
        let primary_model = req
            .model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or(&model_names[0])
            .to_string();

        let display_name = req
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Local Server ({})", normalized_url));

        let existing = find_existing_custom_provider_by_url(&normalized_url);
        let (provider_id, final_display_name, reused_existing) = if let Some(existing) = existing {
            (existing.name, existing.display_name, true)
        } else {
            let model_infos = model_names
                .iter()
                .map(|name| {
                    let info = ModelInfo::new(name);
                    if let Some(limit) = req.context_limit {
                        info.with_context_limit(limit)
                    } else {
                        info
                    }
                })
                .collect();

            let created = declarative_providers::create_custom_provider(
                declarative_providers::CreateCustomProviderParams {
                    engine: engine.to_string(),
                    display_name: display_name.clone(),
                    api_url: normalized_url.clone(),
                    api_key: None,
                    models: model_infos,
                    supports_streaming: Some(true),
                    headers: None,
                    requires_auth: false,
                    catalog_provider_id: None,
                    base_path: None,
                    toolshim: false,
                    preserves_thinking: Some(true),
                    auth: None,
                },
            )
            .internal_err_ctx("Failed to register local server as custom provider")?;

            Config::global().invalidate_secrets_cache();
            crate::providers::refresh_custom_providers()
                .await
                .internal_err_ctx("Failed to refresh custom providers")?;

            let provider_ids = [created.name.clone()];
            let _ = self.start_provider_inventory_refresh(&provider_ids).await;

            (created.name, created.display_name, false)
        };

        let mut activated = false;
        if req.set_active {
            let config = self.config()?;
            crate::config::set_active_provider(config, &provider_id, &primary_model)
                .internal_err_ctx("Failed to activate registered local server")?;
            activated = true;
        }

        Ok(RegisterLocalServerResponse {
            provider_id,
            display_name: final_display_name,
            base_url: normalized_url,
            model: primary_model,
            activated,
            reused_existing,
        })
    }

    pub(super) async fn on_local_runtime_register_app(
        &self,
        req: RegisterLocalAppRequest,
    ) -> Result<RegisterLocalAppResponse, agent_client_protocol::Error> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err(
                agent_client_protocol::Error::invalid_params().data("App name cannot be empty")
            );
        }
        let command = req.command.trim().to_string();
        if command.is_empty() {
            return Err(
                agent_client_protocol::Error::invalid_params().data("App command cannot be empty")
            );
        }

        let ext_name = req
            .id
            .as_deref()
            .map(sanitize_identifier)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| sanitize_identifier(&name));
        let config_key = crate::config::extensions::name_to_key(&ext_name);
        let description = req
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Auto-discovered local MCP/GDK app")
            .to_string();

        let ext_config = ExtensionConfig::Stdio {
            name: ext_name.clone(),
            description,
            cmd: command,
            args: req.args,
            envs: Envs::default(),
            env_keys: Vec::new(),
            timeout: Some(300),
            cwd: req.cwd.filter(|s| !s.trim().is_empty()),
            bundled: Some(false),
            available_tools: Vec::new(),
        };

        crate::config::extensions::set_extension(ExtensionEntry {
            enabled: req.enabled,
            config: ext_config,
        });

        Ok(RegisterLocalAppResponse {
            config_key,
            name: ext_name,
            enabled: req.enabled,
        })
    }
}

pub fn normalize_loopback_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid server URL '{raw}': {e}"))?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(format!("Unsupported URL scheme '{scheme}'"));
    }
    let host = parsed.host_str().unwrap_or_default();
    let is_loopback = matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]");
    if !is_loopback {
        return Err(format!(
            "Auto-registration only permits loopback addresses (got '{host}')"
        ));
    }
    Ok(trimmed.to_string())
}

pub fn sanitize_identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_sep = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    out.trim_matches('_').to_string()
}

fn find_existing_custom_provider_by_url(
    normalized_url: &str,
) -> Option<declarative_providers::DeclarativeProviderConfig> {
    let dir = declarative_providers::custom_providers_dir();
    let providers = declarative_providers::load_custom_providers(&dir).ok()?;
    let target = canonical_endpoint_key(normalized_url);
    providers
        .into_iter()
        .find(|p| canonical_endpoint_key(&p.base_url) == target)
}

fn canonical_endpoint_key(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/').to_ascii_lowercase();
    let without_v1 = trimmed.strip_suffix("/v1").unwrap_or(&trimmed);
    without_v1.replace("localhost", "127.0.0.1")
}

async fn probe_local_servers(extra_ports: &[u16]) -> Vec<DiscoveredServer> {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(SERVER_PROBE_TIMEOUT_MS))
        .no_proxy()
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let mut seen_ports = HashSet::new();
    let mut targets: Vec<(u16, String, String)> = Vec::new();
    for spec in DEFAULT_SERVER_PROBES {
        if seen_ports.insert(spec.port) {
            targets.push((spec.port, spec.label.to_string(), spec.kind.to_string()));
        }
    }
    if let Ok(env_ports) = std::env::var("GOOSE_LOCAL_SERVER_PORTS") {
        for part in env_ports.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
            if let Ok(port) = part.trim().parse::<u16>() {
                if seen_ports.insert(port) {
                    targets.push((
                        port,
                        format!("Local OpenAI Server (:{port})"),
                        "openai".to_string(),
                    ));
                }
            }
        }
    }
    for &port in extra_ports {
        if seen_ports.insert(port) {
            targets.push((
                port,
                format!("Local OpenAI Server (:{port})"),
                "openai".to_string(),
            ));
        }
    }

    let configured_map: HashMap<String, String> = {
        let dir = declarative_providers::custom_providers_dir();
        declarative_providers::load_custom_providers(&dir)
            .unwrap_or_default()
            .into_iter()
            .map(|p| (canonical_endpoint_key(&p.base_url), p.name))
            .collect()
    };

    let futs = targets.into_iter().map(|(port, label, kind)| {
        let client = client.clone();
        let configured_map = configured_map.clone();
        async move { probe_single_server(&client, port, label, kind, &configured_map).await }
    });

    let mut results: Vec<DiscoveredServer> = futures::future::join_all(futs)
        .await
        .into_iter()
        .flatten()
        .collect();
    results.sort_by_key(|s| s.port);
    results
}

async fn probe_single_server(
    client: &reqwest::Client,
    port: u16,
    label: String,
    kind: String,
    configured_map: &HashMap<String, String>,
) -> Option<DiscoveredServer> {
    let start = Instant::now();
    if kind == "ollama" {
        let tags_url = format!("http://127.0.0.1:{port}/api/tags");
        let resp = client.get(&tags_url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: serde_json::Value = resp.json().await.ok()?;
        let models = body
            .get("models")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| m.get("name").and_then(|n| n.as_str()))
                    .map(|id| DiscoveredServerModel {
                        id: id.to_string(),
                        context_limit: None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let base_url = format!("http://127.0.0.1:{port}");
        let configured_provider_id = configured_map
            .get(&canonical_endpoint_key(&base_url))
            .cloned();
        return Some(DiscoveredServer {
            id: format!("local_ollama_{port}"),
            label,
            kind,
            base_url,
            port,
            models,
            already_configured: configured_provider_id.is_some(),
            configured_provider_id,
            latency_ms: start.elapsed().as_millis() as u64,
        });
    }

    let models_url = format!("http://127.0.0.1:{port}/v1/models");
    let resp = client.get(&models_url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    let models = parse_openai_models_response(&body);
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let configured_provider_id = configured_map
        .get(&canonical_endpoint_key(&base_url))
        .cloned();
    Some(DiscoveredServer {
        id: format!("local_openai_{port}"),
        label,
        kind,
        base_url,
        port,
        models,
        already_configured: configured_provider_id.is_some(),
        configured_provider_id,
        latency_ms: start.elapsed().as_millis() as u64,
    })
}

pub fn parse_openai_models_response(body: &serde_json::Value) -> Vec<DiscoveredServerModel> {
    body.get("data")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|entry| {
                    let id = entry.get("id").and_then(|v| v.as_str())?.to_string();
                    let context_limit = entry
                        .get("max_model_len")
                        .or_else(|| entry.get("context_length"))
                        .or_else(|| entry.get("n_ctx"))
                        .or_else(|| entry.get("meta").and_then(|m| m.get("n_ctx_train")))
                        .and_then(|v| v.as_u64())
                        .map(|n| n as usize);
                    Some(DiscoveredServerModel { id, context_limit })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn find_vramorama_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("VRAMORAMA_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_name = if cfg!(windows) {
        "vramorama.exe"
    } else {
        "vramorama"
    };

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut candidates = Vec::new();
    if let Some(home) = dirs::home_dir() {
        candidates.push(
            home.join("OneDrive")
                .join("Documents")
                .join("GitHub")
                .join("vramorama")
                .join("target")
                .join("release")
                .join(bin_name),
        );
        candidates.push(
            home.join("Documents")
                .join("GitHub")
                .join("vramorama")
                .join("target")
                .join("release")
                .join(bin_name),
        );
        candidates.push(home.join(".cargo").join("bin").join(bin_name));
    }
    #[cfg(windows)]
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local_app_data)
                .join("Programs")
                .join("vramorama")
                .join(bin_name),
        );
    }
    if let Some(docs) = dirs::document_dir() {
        candidates.push(
            docs.join("GitHub")
                .join("vramorama")
                .join("target")
                .join("release")
                .join(bin_name),
        );
    }

    candidates.into_iter().find(|p| p.is_file())
}

async fn run_command_stdout(program: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let fut = cmd.output();
    let output = tokio::time::timeout(Duration::from_secs(CLI_TELEMETRY_TIMEOUT_SECS), fut)
        .await
        .map_err(|_| format!("Timed out running {}", program.display()))?
        .map_err(|e| format!("Failed to spawn {}: {e}", program.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{} exited with {}: {}",
            program.display(),
            output.status,
            stderr.trim()
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

async fn collect_gpu_telemetry() -> GpuLoadSummary {
    if let Some(vram_bin) = find_vramorama_binary() {
        let (leases_res, ps_res) = tokio::join!(
            run_command_stdout(&vram_bin, &["leases", "--json"]),
            run_command_stdout(&vram_bin, &["ps", "--json"]),
        );

        let leases_val = leases_res
            .as_deref()
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
        let ps_val = ps_res
            .as_deref()
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());

        if leases_val.is_some() || ps_val.is_some() {
            return parse_vramorama_telemetry(
                Some(vram_bin.display().to_string()),
                leases_val.as_ref(),
                ps_val.as_ref(),
            );
        }
    }

    // Graceful fallback to nvidia-smi so GPU load works even without VRAMorama installed.
    let nvidia_smi = PathBuf::from(if cfg!(windows) {
        "nvidia-smi.exe"
    } else {
        "nvidia-smi"
    });
    if let Ok(csv) = run_command_stdout(
        &nvidia_smi,
        &[
            "--query-gpu=name,memory.total,memory.used,utilization.gpu,power.draw,power.limit",
            "--format=csv,noheader,nounits",
        ],
    )
    .await
    {
        if let Some(summary) = parse_nvidia_smi_csv(&csv) {
            return summary;
        }
    }

    GpuLoadSummary {
        source: "unavailable".to_string(),
        vramorama_path: None,
        adapters: Vec::new(),
        leases: Vec::new(),
        power: None,
        error: Some("Neither vramorama nor nvidia-smi found on PATH".to_string()),
    }
}

pub fn parse_vramorama_telemetry(
    vramorama_path: Option<String>,
    leases_json: Option<&serde_json::Value>,
    ps_json: Option<&serde_json::Value>,
) -> GpuLoadSummary {
    let power = leases_json.and_then(|v| v.get("power")).and_then(|p| {
        Some(GpuPowerSummary {
            draw_w: p.get("draw_w")?.as_f64()?,
            enforced_limit_w: p.get("enforced_limit_w")?.as_f64()?,
            default_limit_w: p.get("default_limit_w")?.as_f64()?,
            util_pct: p.get("util_pct").and_then(|u| u.as_u64()).unwrap_or(0),
            capped: p.get("capped").and_then(|c| c.as_bool()).unwrap_or(false),
        })
    });

    let leases = leases_json
        .and_then(|v| v.get("leases"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some(GpuLeaseSummary {
                        id: item.get("id")?.as_str()?.to_string(),
                        state: item
                            .get("state")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string(),
                        vram_mib: item.get("vram_mib").and_then(|v| v.as_u64()).unwrap_or(0),
                        using_mib: item.get("using_mib").and_then(|v| v.as_u64()).unwrap_or(0),
                        owner: item
                            .get("owner")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string(),
                        cmd: item.get("cmd").and_then(|v| v.as_str()).map(str::to_string),
                        deferred: item
                            .get("deferred")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut adapters: Vec<GpuAdapterSummary> = ps_json
        .and_then(|v| v.get("adapters"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let name = a.get("name")?.as_str()?.to_string();
                    let total_mib = a.get("total_mib").and_then(|v| v.as_u64()).unwrap_or(0);
                    let used_mib = a.get("used_mib").and_then(|v| v.as_u64()).unwrap_or(0);
                    let shared_mib = a.get("shared_mib").and_then(|v| v.as_u64());
                    let spilled = a
                        .get("spilled")
                        .and_then(|v| v.as_array())
                        .map(|sp| {
                            sp.iter()
                                .filter_map(|s| {
                                    Some(GpuSpillEntry {
                                        pid: s.get("pid")?.as_u64()? as u32,
                                        name: s
                                            .get("name")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("unknown")
                                            .to_string(),
                                        dedicated_mib: s
                                            .get("dedicated_mib")
                                            .and_then(|v| v.as_u64())
                                            .unwrap_or(0),
                                        shared_mib: s
                                            .get("shared_mib")
                                            .and_then(|v| v.as_u64())
                                            .unwrap_or(0),
                                    })
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let processes = a
                        .get("procs")
                        .and_then(|v| v.as_array())
                        .map(|ps| {
                            ps.iter()
                                .filter_map(|p| {
                                    Some(GpuProcessEntry {
                                        pid: p.get("pid")?.as_u64()? as u32,
                                        name: p
                                            .get("name")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("unknown")
                                            .to_string(),
                                        mib: p.get("mib").and_then(|v| v.as_u64()).unwrap_or(0),
                                        util_pct: p.get("util").and_then(|v| v.as_u64()),
                                        owner: p
                                            .get("owner")
                                            .and_then(|v| v.as_str())
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_string),
                                        lease: p
                                            .get("lease")
                                            .and_then(|v| v.as_str())
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_string),
                                    })
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    Some(GpuAdapterSummary {
                        name,
                        total_mib,
                        used_mib,
                        reserved_mib: None,
                        available_mib: None,
                        shared_mib,
                        headroom_mib: None,
                        unleased_mib: None,
                        util_pct: None,
                        spilled,
                        processes,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    if let Some(lj) = leases_json {
        let primary_name = lj
            .get("adapter")
            .and_then(|v| v.as_str())
            .unwrap_or("Primary GPU")
            .to_string();
        let reserved = lj.get("reserved_mib").and_then(|v| v.as_u64());
        let available = lj.get("available_mib").and_then(|v| v.as_u64());
        let headroom = lj.get("headroom_mib").and_then(|v| v.as_u64());
        let unleased = lj.get("unleased_mib").and_then(|v| v.as_u64());
        let util_pct = power.as_ref().map(|p| p.util_pct);

        let target_idx = adapters
            .iter()
            .position(|a| a.name.eq_ignore_ascii_case(&primary_name))
            .or_else(|| (!adapters.is_empty()).then_some(0));
        if let Some(idx) = target_idx {
            let adapter = &mut adapters[idx];
            adapter.reserved_mib = reserved;
            adapter.available_mib = available;
            adapter.headroom_mib = headroom;
            adapter.unleased_mib = unleased;
            adapter.util_pct = util_pct;
        } else {
            adapters.push(GpuAdapterSummary {
                name: primary_name,
                total_mib: lj.get("total_mib").and_then(|v| v.as_u64()).unwrap_or(0),
                used_mib: lj.get("used_mib").and_then(|v| v.as_u64()).unwrap_or(0),
                reserved_mib: reserved,
                available_mib: available,
                shared_mib: None,
                headroom_mib: headroom,
                unleased_mib: unleased,
                util_pct,
                spilled: Vec::new(),
                processes: Vec::new(),
            });
        }
    }

    GpuLoadSummary {
        source: "vramorama".to_string(),
        vramorama_path,
        adapters,
        leases,
        power,
        error: None,
    }
}

pub fn parse_nvidia_smi_csv(csv: &str) -> Option<GpuLoadSummary> {
    let mut adapters = Vec::new();
    let mut primary_power = None;

    for line in csv.lines() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() < 6 {
            continue;
        }
        let name = cols[0].to_string();
        let total_mib = cols[1].parse::<f64>().unwrap_or(0.0).round() as u64;
        let used_mib = cols[2].parse::<f64>().unwrap_or(0.0).round() as u64;
        let util_pct = cols[3].parse::<f64>().ok().map(|v| v.round() as u64);
        let draw_w = cols[4].parse::<f64>().ok();
        let limit_w = cols[5].parse::<f64>().ok();

        if primary_power.is_none() {
            if let (Some(draw), Some(limit)) = (draw_w, limit_w) {
                primary_power = Some(GpuPowerSummary {
                    draw_w: draw,
                    enforced_limit_w: limit,
                    default_limit_w: limit,
                    util_pct: util_pct.unwrap_or(0),
                    capped: false,
                });
            }
        }

        adapters.push(GpuAdapterSummary {
            name,
            total_mib,
            used_mib,
            reserved_mib: None,
            available_mib: Some(total_mib.saturating_sub(used_mib)),
            shared_mib: None,
            headroom_mib: None,
            unleased_mib: None,
            util_pct,
            spilled: Vec::new(),
            processes: Vec::new(),
        });
    }

    if adapters.is_empty() {
        return None;
    }

    Some(GpuLoadSummary {
        source: "nvidia-smi".to_string(),
        vramorama_path: None,
        adapters,
        leases: Vec::new(),
        power: primary_power,
        error: None,
    })
}

fn default_app_scan_roots(extra: &[String]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for dir in extra {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            roots.push(p);
        }
    }
    if let Ok(env_dirs) = std::env::var("GOOSE_LOCAL_APPS_DIRS") {
        for dir in std::env::split_paths(&env_dirs) {
            if dir.is_dir() {
                roots.push(dir);
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [
            vec!["OneDrive", "Documents", "GitHub"],
            vec!["Documents", "GitHub"],
            vec!["Projects"],
            vec!["dev"],
            vec!["tools"],
            vec![".goose", "apps"],
        ] {
            let mut p = home.clone();
            for seg in rel {
                p.push(seg);
            }
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    if let Some(docs) = dirs::document_dir() {
        let gh = docs.join("GitHub");
        if gh.is_dir() {
            roots.push(gh);
        }
    }
    dedup_paths(roots)
}

fn default_model_scan_roots(extra: &[String]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for dir in extra {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            roots.push(p);
        }
    }
    if let Ok(env_dirs) = std::env::var("GOOSE_LOCAL_MODELS_DIRS") {
        for dir in std::env::split_paths(&env_dirs) {
            if dir.is_dir() {
                roots.push(dir);
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [
            vec!["models"],
            vec![".cache", "lm-studio", "models"],
            vec![".ollama", "models"],
        ] {
            let mut p = home.clone();
            for seg in rel {
                p.push(seg);
            }
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    #[cfg(windows)]
    {
        let d_models = PathBuf::from(r"D:\models");
        if d_models.is_dir() {
            roots.push(d_models);
        }
    }
    dedup_paths(roots)
}

fn dedup_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in paths {
        let key = std::fs::canonicalize(&p)
            .unwrap_or_else(|_| p.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if seen.insert(key) {
            out.push(p);
        }
    }
    out
}

pub fn scan_local_apps(extra_dirs: &[String]) -> Vec<DiscoveredLocalApp> {
    let roots = default_app_scan_roots(extra_dirs);
    let installed_exts = crate::config::extensions::get_all_extensions();
    scan_local_apps_in_roots(&roots, &installed_exts)
}

pub fn scan_local_apps_in_roots(
    roots: &[PathBuf],
    installed_exts: &[ExtensionEntry],
) -> Vec<DiscoveredLocalApp> {
    let mut apps = Vec::new();
    let mut seen_ids = HashSet::new();

    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(dir_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if dir_name.starts_with('.') || dir_name == "node_modules" || dir_name == "target" {
                continue;
            }

            if let Some(app) = discover_app_from_dir(&path, installed_exts) {
                if seen_ids.insert(app.id.clone()) {
                    apps.push(app);
                }
            }
        }
    }

    apps.sort_by(|a, b| {
        b.installed
            .cmp(&a.installed)
            .then_with(|| b.built.cmp(&a.built))
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    });
    apps
}

fn discover_app_from_dir(
    dir: &Path,
    installed_exts: &[ExtensionEntry],
) -> Option<DiscoveredLocalApp> {
    // 1. Explicit `gdk-app.json` manifest (highest fidelity).
    let manifest_path = dir.join("gdk-app.json");
    if manifest_path.is_file() {
        if let Ok(raw) = std::fs::read_to_string(&manifest_path) {
            if let Ok(manifest) = serde_json::from_str::<GdkAppManifest>(&raw) {
                let id = manifest
                    .id
                    .as_deref()
                    .map(sanitize_identifier)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| sanitize_identifier(&manifest.name));
                let bin_stem = manifest.bin.unwrap_or_else(|| id.replace('_', "-"));
                let (command, built) = locate_gdk_binary(dir, &bin_stem);
                let args = if manifest.mcp_args.is_empty() {
                    vec!["mcp".to_string()]
                } else {
                    manifest.mcp_args
                };
                let (installed, enabled, config_key) =
                    match_installed_extension(installed_exts, &id, &command, &args);
                let skills_dir = manifest
                    .skills_dir
                    .map(|rel| dir.join(rel))
                    .filter(|p| p.is_dir())
                    .map(|p| p.display().to_string());
                return Some(DiscoveredLocalApp {
                    id,
                    name: manifest.name,
                    description: manifest
                        .description
                        .unwrap_or_else(|| "GDK application with MCP server".to_string()),
                    kind: "gdk-app".to_string(),
                    source_dir: dir.display().to_string(),
                    command,
                    args,
                    cwd: Some(dir.display().to_string()),
                    ui_resource: manifest.ui_resource,
                    skills_dir,
                    built,
                    installed,
                    enabled,
                    config_key,
                });
            }
        }
    }

    // 2. `*-gdk` Cargo workspace / crate convention (e.g. DataGoblin-gdk, CDE-verify-gdk).
    let dir_name = dir.file_name().and_then(|n| n.to_str())?;
    if dir_name.to_ascii_lowercase().ends_with("-gdk") {
        let cargo_toml = if dir.join("Cargo.toml").is_file() {
            Some(dir.join("Cargo.toml"))
        } else if dir.join("gdk").join("Cargo.toml").is_file() {
            Some(dir.join("gdk").join("Cargo.toml"))
        } else {
            None
        };
        if let Some(cargo_path) = cargo_toml {
            let pkg_name = parse_cargo_package_name(&cargo_path)
                .unwrap_or_else(|| dir_name.to_ascii_lowercase());
            let id = sanitize_identifier(dir_name);
            let (command, built) = locate_gdk_binary(dir, &pkg_name);
            let args = vec!["mcp".to_string()];
            let (installed, enabled, config_key) =
                match_installed_extension(installed_exts, &id, &command, &args);
            let skills_dir = dir
                .join("skills")
                .is_dir()
                .then(|| dir.join("skills").display().to_string());
            return Some(DiscoveredLocalApp {
                id,
                name: dir_name.to_string(),
                description: format!("Local Goose GDK app ({pkg_name})"),
                kind: "gdk-app".to_string(),
                source_dir: dir.display().to_string(),
                command,
                args,
                cwd: Some(dir.display().to_string()),
                ui_resource: None,
                skills_dir,
                built,
                installed,
                enabled,
                config_key,
            });
        }
    }

    // 3. Python stdio MCP servers (`*_mcp.py` or `mcp_server.py`) inside tool folders.
    if let Ok(sub) = std::fs::read_dir(dir) {
        for entry in sub.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = fname.to_ascii_lowercase();
            if lower.ends_with("_mcp.py") || lower == "mcp_server.py" {
                let stem = fname.trim_end_matches(".py");
                let id = sanitize_identifier(stem);
                let command = "python".to_string();
                let args = vec!["-u".to_string(), p.display().to_string()];
                let (installed, enabled, config_key) =
                    match_installed_extension(installed_exts, &id, &command, &args);
                return Some(DiscoveredLocalApp {
                    id,
                    name: stem.replace('_', " "),
                    description: format!("Local Python MCP server ({fname})"),
                    kind: "mcp-stdio".to_string(),
                    source_dir: dir.display().to_string(),
                    command,
                    args,
                    cwd: Some(dir.display().to_string()),
                    ui_resource: None,
                    skills_dir: None,
                    built: true,
                    installed,
                    enabled,
                    config_key,
                });
            }
        }
    }

    None
}

fn locate_gdk_binary(dir: &Path, bin_stem: &str) -> (String, bool) {
    let exe_name = if cfg!(windows) {
        format!("{bin_stem}.exe")
    } else {
        bin_stem.to_string()
    };
    let candidates = [
        dir.join("bin").join(&exe_name),
        dir.join("target").join("release").join(&exe_name),
        dir.join("target").join("debug").join(&exe_name),
        dir.join("gdk")
            .join("target")
            .join("release")
            .join(&exe_name),
        dir.join("gdk").join("target").join("debug").join(&exe_name),
    ];
    for c in candidates {
        if c.is_file() {
            return (c.display().to_string(), true);
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for d in std::env::split_paths(&path_var) {
            let c = d.join(&exe_name);
            if c.is_file() {
                return (c.display().to_string(), true);
            }
        }
    }
    (dir.join("bin").join(&exe_name).display().to_string(), false)
}

fn parse_cargo_package_name(cargo_toml: &Path) -> Option<String> {
    let text = std::fs::read_to_string(cargo_toml).ok()?;
    let mut in_pkg = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_pkg = trimmed == "[package]";
            continue;
        }
        if in_pkg && trimmed.starts_with("name") {
            let (_, rhs) = trimmed.split_once('=')?;
            let val = rhs.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn match_installed_extension(
    installed_exts: &[ExtensionEntry],
    id: &str,
    command: &str,
    args: &[String],
) -> (bool, bool, Option<String>) {
    let norm_id = crate::config::extensions::name_to_key(id);
    let norm_cmd = command.to_ascii_lowercase();
    let script_arg = args.last().map(|s| s.to_ascii_lowercase());

    for ext in installed_exts {
        let ext_key = crate::config::extensions::name_to_key(&ext.config.name());
        if ext_key == norm_id {
            return (true, ext.enabled, Some(ext_key));
        }
        if let ExtensionConfig::Stdio {
            cmd,
            args: ext_args,
            ..
        } = &ext.config
        {
            if !norm_cmd.is_empty() && cmd.to_ascii_lowercase() == norm_cmd && cmd != "python" {
                return (true, ext.enabled, Some(ext_key));
            }
            if let Some(ref target_script) = script_arg {
                if target_script.ends_with(".py")
                    && ext_args
                        .iter()
                        .any(|a| a.to_ascii_lowercase() == *target_script)
                {
                    return (true, ext.enabled, Some(ext_key));
                }
            }
        }
    }
    (false, false, None)
}

pub fn scan_local_models(extra_dirs: &[String]) -> Vec<DiscoveredLocalModel> {
    let roots = default_model_scan_roots(extra_dirs);
    scan_local_models_in_roots(&roots)
}

pub fn scan_local_models_in_roots(roots: &[PathBuf]) -> Vec<DiscoveredLocalModel> {
    let mut found = Vec::new();
    let mut seen_paths = HashSet::new();

    for root in roots {
        scan_models_dir(root, 0, 2, &mut found, &mut seen_paths);
    }

    found.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    found
}

fn scan_models_dir(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<DiscoveredLocalModel>,
    seen: &mut HashSet<String>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    let mut has_config_json = false;
    let mut safetensors_bytes: u64 = 0;
    let mut subdirs = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if fname.ends_with(".gguf") {
                let key = path.display().to_string().to_ascii_lowercase();
                if seen.insert(key) {
                    out.push(DiscoveredLocalModel {
                        name: path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("model.gguf")
                            .to_string(),
                        path: path.display().to_string(),
                        format: "gguf".to_string(),
                        size_bytes: size,
                    });
                }
            } else if fname == "config.json" {
                has_config_json = true;
            } else if fname.ends_with(".safetensors") {
                safetensors_bytes = safetensors_bytes.saturating_add(size);
            }
        } else if path.is_dir() && depth < max_depth {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if !name.starts_with('.') {
                subdirs.push(path);
            }
        }
    }

    if has_config_json && safetensors_bytes > 0 {
        let key = dir.display().to_string().to_ascii_lowercase();
        if seen.insert(key) {
            out.push(DiscoveredLocalModel {
                name: dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("safetensors-model")
                    .to_string(),
                path: dir.display().to_string(),
                format: "safetensors".to_string(),
                size_bytes: safetensors_bytes,
            });
        }
        return;
    }

    for sub in subdirs {
        scan_models_dir(&sub, depth + 1, max_depth, out, seen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_normalize_loopback_base_url() {
        assert_eq!(
            normalize_loopback_base_url("http://127.0.0.1:18090/v1/").unwrap(),
            "http://127.0.0.1:18090/v1"
        );
        assert_eq!(
            normalize_loopback_base_url("http://localhost:11434").unwrap(),
            "http://localhost:11434"
        );
        assert!(normalize_loopback_base_url("https://api.openai.com/v1").is_err());
        assert!(normalize_loopback_base_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn test_sanitize_identifier() {
        assert_eq!(sanitize_identifier("VRAMorama-gdk"), "vramorama_gdk");
        assert_eq!(
            sanitize_identifier("  Pocket Goblin (Local)! "),
            "pocket_goblin_local"
        );
    }

    #[test]
    fn test_parse_vramorama_telemetry_merges_leases_and_ps() {
        let leases = json!({
            "adapter": "NVIDIA GeForce RTX 5080 Laptop GPU",
            "total_mib": 16303,
            "used_mib": 6144,
            "reserved_mib": 6144,
            "headroom_mib": 512,
            "available_mib": 9647,
            "unleased_mib": 0,
            "power": {
                "draw_w": 42.5,
                "enforced_limit_w": 150.0,
                "default_limit_w": 150.0,
                "util_pct": 18,
                "capped": false
            },
            "leases": [{
                "id": "abc12345",
                "state": "active",
                "vram_mib": 6144,
                "using_mib": 6012,
                "owner": "squid5080",
                "cmd": "serve_data_ogre.sh",
                "deferred": false
            }]
        });
        let ps = json!({
            "adapters": [{
                "name": "NVIDIA GeForce RTX 5080 Laptop GPU",
                "total_mib": 16303,
                "used_mib": 6144,
                "shared_mib": 120,
                "spilled": [],
                "procs": [{
                    "pid": 4242,
                    "name": "vmwp.exe",
                    "mib": 6012,
                    "util": 18,
                    "owner": "squid5080",
                    "lease": "abc12345"
                }]
            }]
        });

        let summary = parse_vramorama_telemetry(
            Some("/usr/local/bin/vramorama".to_string()),
            Some(&leases),
            Some(&ps),
        );
        assert_eq!(summary.source, "vramorama");
        assert_eq!(summary.adapters.len(), 1);
        assert_eq!(summary.adapters[0].available_mib, Some(9647));
        assert_eq!(summary.adapters[0].shared_mib, Some(120));
        assert_eq!(summary.adapters[0].processes.len(), 1);
        assert_eq!(summary.leases.len(), 1);
        assert_eq!(summary.leases[0].owner, "squid5080");
        assert_eq!(summary.power.unwrap().util_pct, 18);
    }

    #[test]
    fn test_parse_nvidia_smi_csv() {
        let csv = "NVIDIA GeForce RTX 5080 Laptop GPU, 16303, 2048, 12, 24.50, 150.00\n";
        let summary = parse_nvidia_smi_csv(csv).unwrap();
        assert_eq!(summary.source, "nvidia-smi");
        assert_eq!(summary.adapters.len(), 1);
        assert_eq!(summary.adapters[0].total_mib, 16303);
        assert_eq!(summary.adapters[0].used_mib, 2048);
        assert_eq!(summary.adapters[0].available_mib, Some(14255));
        assert_eq!(summary.power.unwrap().draw_w, 24.5);
    }

    #[test]
    fn test_scan_local_apps_discovers_manifest_gdk_and_python_mcp() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // 1. Manifest GDK app
        let vram_dir = root.join("VRAMorama-gdk");
        std::fs::create_dir_all(vram_dir.join("bin")).unwrap();
        let bin_name = if cfg!(windows) {
            "vramorama-gdk.exe"
        } else {
            "vramorama-gdk"
        };
        std::fs::write(vram_dir.join("bin").join(bin_name), b"stub").unwrap();
        std::fs::write(
            vram_dir.join("gdk-app.json"),
            r#"{"id":"vramorama_gdk","name":"VRAMorama GDK","description":"GPU telemetry","bin":"vramorama-gdk","mcp_args":["mcp"],"ui_resource":"ui://vramorama/dashboard"}"#,
        )
        .unwrap();

        // 2. Python MCP server
        let pg_dir = root.join("pocket_goblin_local");
        std::fs::create_dir_all(&pg_dir).unwrap();
        std::fs::write(pg_dir.join("pocket_goblin_mcp.py"), "# mcp").unwrap();

        let apps = scan_local_apps_in_roots(&[root.to_path_buf()], &[]);
        assert_eq!(apps.len(), 2);
        let gdk = apps.iter().find(|a| a.id == "vramorama_gdk").unwrap();
        assert!(gdk.built);
        assert_eq!(gdk.kind, "gdk-app");
        assert_eq!(gdk.ui_resource.as_deref(), Some("ui://vramorama/dashboard"));

        let py = apps.iter().find(|a| a.id == "pocket_goblin_mcp").unwrap();
        assert_eq!(py.kind, "mcp-stdio");
        assert_eq!(py.command, "python");
    }

    #[test]
    fn test_scan_local_models_discovers_gguf_and_safetensors() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        std::fs::write(root.join("sample-q4.gguf"), vec![0u8; 64]).unwrap();
        let st_dir = root.join("inkling-nvfp4");
        std::fs::create_dir_all(&st_dir).unwrap();
        std::fs::write(st_dir.join("config.json"), "{}").unwrap();
        std::fs::write(st_dir.join("model.safetensors"), vec![0u8; 128]).unwrap();

        let models = scan_local_models_in_roots(&[root.to_path_buf()]);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].format, "safetensors");
        assert_eq!(models[0].size_bytes, 128);
        assert_eq!(models[1].format, "gguf");
        assert_eq!(models[1].size_bytes, 64);
    }
}
