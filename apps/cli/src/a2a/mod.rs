//! Opt-in A2A 0.3 HTTP frontend for the identity gateway's existing Core.

mod core;
mod server;
#[cfg(test)]
mod tests;

use std::net::SocketAddr;

use axum::http::HeaderValue;
use reqwest::Url;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

const USAGE: &str = "operit2 a2a serve [--bind <ip:port>] [--public-url <http(s)://host:port>]\nSet OPERIT_A2A_TOKEN to the Bearer token required for all RPC requests.";

/// Configuration of the separate, explicitly started HTTP listener.
struct Options {
    bind: SocketAddr,
    public_url: Option<Url>,
}

impl Options {
    /// Parses only the listener address and its externally advertised origin.
    fn parse(args: &[String]) -> Result<Self, String> {
        if args.first().map(String::as_str) != Some("serve") {
            return Err(format!("usage: {USAGE}"));
        }
        let mut options = Self {
            bind: "127.0.0.1:42288".parse().expect("valid default address"),
            public_url: None,
        };
        let mut args = args[1..].iter();
        while let Some(option) = args.next() {
            let value = args.next().ok_or_else(|| format!("usage: {USAGE}"))?;
            match option.as_str() {
                "--bind" => {
                    options.bind = value
                        .parse()
                        .map_err(|error| format!("Invalid bind address: {error}"))?
                }
                "--public-url" => {
                    let url = Url::parse(value).map_err(|error| error.to_string())?;
                    if !matches!(url.scheme(), "http" | "https")
                        || url.host_str().is_none()
                        || !url.username().is_empty()
                        || url.password().is_some()
                        || url.path() != "/"
                        || url.query().is_some()
                        || url.fragment().is_some()
                    {
                        return Err("public-url must be an HTTP(S) origin without credentials, path, query, or fragment".into());
                    }
                    options.public_url = Some(url);
                }
                _ => return Err(format!("usage: {USAGE}")),
            }
        }
        if options.bind.ip().is_unspecified() && options.public_url.is_none() {
            return Err(
                "A wildcard bind requires --public-url with a reachable HTTP(S) origin".into(),
            );
        }
        Ok(options)
    }
}

/// Requests executed on the local carrier that owns the non-Send Core proxy.
pub(super) enum CoreRequest {
    Create {
        reply: oneshot::Sender<Result<Value, String>>,
    },
    Send {
        chat_id: String,
        text: String,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    Cancel {
        chat_id: String,
        reply: oneshot::Sender<Result<Value, String>>,
    },
}

/// Sends one operation without blocking an HTTP worker or moving the Core proxy.
pub(super) async fn call_core(
    core: &mpsc::Sender<CoreRequest>,
    request: impl FnOnce(oneshot::Sender<Result<Value, String>>) -> CoreRequest,
) -> Result<Value, String> {
    let (reply, result) = oneshot::channel();
    core.send(request(reply))
        .await
        .map_err(|_| "A2A Core driver is unavailable".to_string())?;
    result
        .await
        .map_err(|_| "A2A Core request ended without a result".to_string())?
}

/// Starts the A2A frontend without taking over the gateway's peer listener.
pub(crate) async fn run(args: &[String]) -> Result<(), String> {
    if matches!(args, [help] if help == "--help" || help == "-h")
        || matches!(args, [serve, help] if serve == "serve" && (help == "--help" || help == "-h"))
    {
        println!("{USAGE}");
        return Ok(());
    }
    let options = Options::parse(args)?;
    let token = std::env::var("OPERIT_A2A_TOKEN")
        .map_err(|_| "Set OPERIT_A2A_TOKEN before starting the A2A server".to_string())?;
    if token.trim().is_empty() {
        return Err("OPERIT_A2A_TOKEN must not be empty".into());
    }
    let authorization = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| "OPERIT_A2A_TOKEN contains invalid header characters".to_string())?;
    let listener = tokio::net::TcpListener::bind(options.bind)
        .await
        .map_err(|error| error.to_string())?;
    let address = listener.local_addr().map_err(|error| error.to_string())?;
    let origin = match options.public_url {
        Some(url) => url.to_string(),
        None => format!("http://{address}/"),
    };
    let core = crate::core_proxy::cli_core_attached_to_gateway_quiet().await?;
    let (sender, receiver) = mpsc::channel(32);
    let router = server::router(sender, authorization, &origin);
    eprintln!("A2A Agent Card: {origin}.well-known/agent-card.json");
    tokio::task::LocalSet::new()
        .run_until(async move {
            tokio::task::spawn_local(core::drive(core, receiver));
            axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    if let Err(error) = tokio::signal::ctrl_c().await {
                        eprintln!("Cannot listen for shutdown: {error}");
                    }
                })
                .await
                .map_err(|error| error.to_string())
        })
        .await
}
