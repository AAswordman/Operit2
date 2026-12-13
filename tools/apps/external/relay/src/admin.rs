//! Opt-in standalone admission control; the directory never leaves the relay.
use super::{constant_time_equal, wire, Relay, RelayAccess, MAX_GROUPS, MAX_SOCKETS};
use axum::{
    extract::{Path, State}, http::{header, HeaderMap, StatusCode}, response::{Html, IntoResponse},
    routing::{get, put}, Json, Router,
};
use std::sync::Arc;

#[derive(Clone)]
struct Console { relay: Relay, authorization: Arc<str> }

impl Relay {
    /// Mounts the embedded console only with a separate operator credential.
    pub fn admin_router(self, token: &str) -> Result<Router, String> {
        let RelayAccess::Deployment(access) = self.access.as_ref() else {
            return Err("Web administration requires standalone relay mode".into());
        };
        if !wire::valid_id(token) || token == access {
            return Err("OPERIT_RELAY_ADMIN_TOKEN must be 64 lowercase hex digits distinct from the server token".into());
        }
        let console = Console { relay: self.clone(), authorization: format!("Bearer {token}").into() };
        Ok(self.router().merge(Router::new()
            .route("/admin", get(|| async { ([(header::CACHE_CONTROL, "no-store"), (header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")], Html(include_str!("admin.html"))) }))
            .route("/admin/console.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], include_str!("admin.js")) }))
            .route("/admin/console.css", get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../../manager/web/src/styles.css")) }))
            .route("/admin/logo.png", get(|| async { ([(header::CONTENT_TYPE, "image/png")], include_bytes!("../../manager/web/favicon.png").as_slice()) }))
            .route("/admin/status", get(|State(console): State<Console>, headers: HeaderMap| async move { console.snapshot(headers, None).await }))
            .route("/admin/paused/:paused", put(|State(console): State<Console>, headers: HeaderMap, Path(paused): Path<bool>| async move { console.snapshot(headers, Some(paused)).await }))
            .with_state(console)))
    }
}

impl Console {
    /// Applies an explicit admission policy and reads aggregate counts under the same lock.
    async fn snapshot(&self, headers: HeaderMap, paused: Option<bool>) -> Result<impl IntoResponse, StatusCode> {
        if !headers.get(header::AUTHORIZATION).is_some_and(|value| constant_time_equal(value.as_bytes(), self.authorization.as_bytes())) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let mut registry = self.relay.registry.lock().await;
        if let Some(paused) = paused { registry.paused = paused; }
        let groups = &registry.groups;
        Ok(([(header::CACHE_CONTROL, "no-store")], Json(serde_json::json!({
            "paused": registry.paused, "groups": groups.len(), "groupLimit": MAX_GROUPS,
            "sockets": MAX_SOCKETS - self.relay.sockets.available_permits(), "socketLimit": MAX_SOCKETS,
            "receivers": groups.values().map(|group| group.receivers.len()).sum::<usize>(),
            "pending": groups.values().map(|group| group.pending.len()).sum::<usize>(),
        }))))
    }
}
