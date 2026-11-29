//! Minimal relay deployment entry point, independent of the Operit application runtime.
use operit_relay::Relay;

/// Runs one authenticated deployment with client-selected discovery groups.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind = std::env::var("OPERIT_RELAY_BIND").unwrap_or_else(|_| "0.0.0.0:37197".into());
    if std::env::var_os("OPERIT_RELAY_TOKENS").is_some() {
        return Err("OPERIT_RELAY_TOKENS is no longer supported; set OPERIT_RELAY_TOKEN for server access, and choose discovery tokens on clients".into());
    }
    let token = std::env::var("OPERIT_RELAY_TOKEN")
        .map_err(|_| "Set OPERIT_RELAY_TOKEN to the server access token (24–256 bytes)")?;
    let stun_bind = std::env::var("OPERIT_RELAY_STUN_BIND").unwrap_or_else(|_| bind.clone());
    let stun_urls = std::env::var("OPERIT_RELAY_STUN_URLS").unwrap_or_default()
        .split(',').map(str::trim).filter(|url| !url.is_empty()).map(str::to_owned).collect();
    let relay = Relay::new(token)?.withStunServers(stun_urls)?;
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    let udp = tokio::net::UdpSocket::bind(&stun_bind).await?;
    println!("Operit relay listening on {}", listener.local_addr()?);
    println!("Operit STUN listening on {}", udp.local_addr()?);
    tokio::select! {
        result = operit_relay::stun::serve(udp) => result?,
        result = axum::serve(listener, relay.router())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        => result?,
    }
    Ok(())
}
