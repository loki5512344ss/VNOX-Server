use anyhow::{Context, Result};
use std::sync::Arc;
use tokio::{
    sync::broadcast,
    task::{JoinError, JoinHandle},
};
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("VNOX_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let config_path = std::env::args()
        .skip_while(|a| a != "--config")
        .nth(1)
        .unwrap_or_else(|| "/etc/vnox/config.toml".into());

    let text = std::fs::read_to_string(&config_path)?;
    let cfg = vnox_gateway::domain::config::parse_config(&text)?;
    cfg.gateway.validate_admin_accounts()?;

    info!("VNOX Server starting — node: {}", cfg.node.name);
    info!("Gateway TCP: {}", cfg.gateway.bind);
    info!("Voice UDP: {}", cfg.voice.bind);

    let node_name = cfg.node.name.clone();
    let voice_bind = cfg.voice.bind.clone();
    let gate_cfg = Arc::new(cfg);

    let (voice_member_tx, voice_member_rx) = broadcast::channel::<String>(256);
    let shutdown_signals = ShutdownSignals::new()?;

    let voice_handle = tokio::spawn(async move {
        vnox_voice_node::runner::run_bind(&node_name, &voice_bind, voice_member_rx).await
    });

    let gate_handle =
        tokio::spawn(async move { vnox_gateway::run(gate_cfg, Some(voice_member_tx)).await });

    supervise(voice_handle, gate_handle, shutdown_signals).await
}

async fn supervise(
    mut voice_handle: JoinHandle<Result<()>>,
    mut gate_handle: JoinHandle<Result<()>>,
    mut shutdown_signals: ShutdownSignals,
) -> Result<()> {
    tokio::select! {
        result = &mut voice_handle => component_exit("voice node", result),
        result = &mut gate_handle => component_exit("gateway", result),
        signal = shutdown_signals.wait() => {
            signal?;
            info!("shutdown signal received");
            voice_handle.abort();
            gate_handle.abort();
            let _ = voice_handle.await;
            let _ = gate_handle.await;
            Ok(())
        }
    }
}

fn component_exit(
    component: &str,
    result: std::result::Result<Result<()>, JoinError>,
) -> Result<()> {
    match result {
        Ok(Ok(())) => anyhow::bail!("{component} exited unexpectedly"),
        Ok(Err(error)) => Err(error).with_context(|| format!("{component} failed")),
        Err(error) => Err(anyhow::anyhow!("{component} task failed: {error}")),
    }
}

#[cfg(unix)]
struct ShutdownSignals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl ShutdownSignals {
    fn new() -> Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};

        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    async fn wait(&mut self) -> Result<()> {
        tokio::select! {
            _ = self.interrupt.recv() => {},
            _ = self.terminate.recv() => {},
        }
        Ok(())
    }
}

#[cfg(not(unix))]
struct ShutdownSignals;

#[cfg(not(unix))]
impl ShutdownSignals {
    fn new() -> Result<Self> {
        Ok(Self)
    }

    async fn wait(&mut self) -> Result<()> {
        tokio::signal::ctrl_c()
            .await
            .context("failed to listen for Ctrl-C")?;
        Ok(())
    }
}
