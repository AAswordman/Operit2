//! Minimal relay deployment entry point, independent of the Operit application runtime.
use operit_relay::Relay;

/// Runs one authenticated deployment with client-selected discovery groups.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind = std::env::var("OPERIT_RELAY_BIND").unwrap_or_else(|_| "0.0.0.0:37197".into());
    if std::env::var_os("OPERIT_RELAY_TOKENS").is_some() {
        return Err("OPERIT_RELAY_TOKENS is no longer supported; set OPERIT_RELAY_TOKEN for server access, and choose discovery tokens on clients".into());
    }
    let relay = match (std::env::var_os("OPERIT_RELAY_GRANTS"), std::env::var("OPERIT_RELAY_TOKEN").ok()) {
        (Some(directory), None) => Relay::managed(directory.into())?,
        (None, Some(token)) => Relay::new(token)?,
        _ => return Err("Set exactly one of OPERIT_RELAY_GRANTS and OPERIT_RELAY_TOKEN".into()),
    };
    let stun_bind = std::env::var("OPERIT_RELAY_STUN_BIND").unwrap_or_else(|_| bind.clone());
    let stun_urls = std::env::var("OPERIT_RELAY_STUN_URLS").unwrap_or_default()
        .split(',').map(str::trim).filter(|url| !url.is_empty()).map(str::to_owned).collect();
    let relay = relay.withStunServers(stun_urls)?;
    let router = match std::env::var_os("OPERIT_RELAY_ADMIN_TOKEN") {
        Some(token) => relay.admin_router(token.to_str().ok_or("Invalid admin token")?)?,
        None => relay.router(),
    };
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    let udp = tokio::net::UdpSocket::bind(&stun_bind).await?;
    println!("Operit relay listening on {}", listener.local_addr()?);
    println!("Operit STUN listening on {}", udp.local_addr()?);
    tokio::select! {
        result = operit_relay::stun::serve(udp) => result?,
        result = axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        => result?,
    }
    Ok(())
}
