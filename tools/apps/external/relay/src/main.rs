//! Minimal relay deployment entry point, independent of the Operit application runtime.
use operit_relay::Relay;

/// Runs one authenticated deployment with client-selected discovery groups.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind = std::env::var("OPERIT_RELAY_BIND").unwrap_or_else(|_| "0.0.0.0:37197".into());
    if std::env::var_os("OPERIT_RELAY_TOKENS").is_some() {
        return Err("OPERIT_RELAY_TOKENS is no longer supported; set OPERIT_RELAY_TOKEN for server access, and choose discovery tokens on clients".into());
    }
    let relay = match (
        std::env::var_os("OPERIT_RELAY_GRANTS"),
        std::env::var("OPERIT_RELAY_TOKEN").ok(),
    ) {
        (Some(directory), None) => Relay::managed(directory.into())?,
        (None, Some(token)) => Relay::new(token)?,
        _ => return Err("Set exactly one of OPERIT_RELAY_GRANTS and OPERIT_RELAY_TOKEN".into()),
    };
    let stun_bind = std::env::var("OPERIT_RELAY_STUN_BIND").unwrap_or_else(|_| bind.clone());
    let stun_urls = std::env::var("OPERIT_RELAY_STUN_URLS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .collect();
    let mut relay = relay.withStunServers(stun_urls)?;
    let admin_bind = std::env::var_os("OPERIT_RELAY_ADMIN_BIND");
    let mut admin = None;
    let router = match std::env::var_os("OPERIT_RELAY_ADMIN_TOKEN") {
        Some(token) => {
            let key = token.to_str().ok_or("Invalid admin token")?;
            let router = if let Some(bind) = admin_bind {
                let addr: std::net::SocketAddr = bind.to_str().ok_or("Invalid admin address")?.parse()?;
                if !addr.ip().is_loopback() {
                    return Err("Separate administration requires a loopback address".into());
                }
                admin = Some((tokio::net::TcpListener::bind(addr).await?, relay.admin_only(key)?));
                relay.clone().router()
            } else {
                let management = relay.admin_only(key)?;
                relay.clone().router().merge(management)
            };
            tokio::spawn(async move { relay.sample_traffic().await });
            router
        }
        None if admin_bind.is_some() => return Err("Missing admin token".into()),
        None => relay.router(),
    };
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    let udp = tokio::net::UdpSocket::bind(&stun_bind).await?;
    println!("Operit relay listening on {}", listener.local_addr()?);
    println!("Operit STUN listening on {}", udp.local_addr()?);
    // Losing STUN must not disconnect established TCP sessions.
    tokio::spawn(async move {
        if let Err(error) = operit_relay::stun::serve(udp).await {
            eprintln!("STUN responder stopped, continuing with TCP relay only: {error}");
        }
    });
    tokio::select! {
        result = async move {
            match admin {
                Some((listener, app)) => axum::serve(listener, app).await,
                None => std::future::pending().await,
            }
        } => result?,
        result = axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        => result?,
    }
    Ok(())
}
