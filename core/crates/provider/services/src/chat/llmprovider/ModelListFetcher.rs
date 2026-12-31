use operit_host_api::HostManager::defaultHttpHost;
use operit_host_api::HttpRequestData;
use operit_model::ModelConfigData::{
    AvailableProviderModel, ProviderCatalogEntry, ProviderOperationSpec, ProviderProfile,
};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

#[path = "model_list/mod.rs"]
mod model_list;

use super::ApiKeyProvider::{credential_id, ApiKeyOutcome, KeyGetter};
use super::ProviderHttp::execute_with_key_getter;
use model_list::DiscoveryProtocol;

/// A broken relay must not keep refreshing an inventory forever.
const MAX_MODEL_LIST_PAGES: usize = 100;

pub struct ModelListFetcher;

impl ModelListFetcher {
    /// Fetches provider models through the catalog operation and selected discovery protocol.
    pub async fn fetch(
        provider: &ProviderProfile,
        provider_catalog: &ProviderCatalogEntry,
        getter: KeyGetter,
    ) -> Result<Vec<AvailableProviderModel>, String> {
        let operation = match provider_catalog
            .operations
            .iter()
            .find(|operation| operation.operationType == "list_models")
        {
            Some(operation) => operation,
            None => return Ok(Vec::new()),
        };
        let protocol = DiscoveryProtocol::for_provider(&provider.providerType);
        let getter = match protocol {
            DiscoveryProtocol::Gemini | DiscoveryProtocol::Anthropic => discovery_affinity(getter),
            _ => getter,
        };
        let mut models = Vec::new();
        let mut cursor = None;
        let mut seen = HashSet::new();
        // Never publish a prefix as a complete list: callers use missing IDs to
        // remove fetched models and reconcile their function bindings.
        for _ in 0..MAX_MODEL_LIST_PAGES {
            let response = Self::request_json(provider, operation, protocol, getter.clone(), cursor.as_ref()).await?;
            models.extend(protocol.parse_response(&response, operation)?);
            let Some(next) = protocol.next_page(&response)? else {
                if protocol == DiscoveryProtocol::Gemini {
                    models.sort_by(|left, right| left.modelId.cmp(&right.modelId));
                }
                return Ok(models);
            };
            if !seen.insert(next.1.clone()) {
                return Err("list_models repeated a pagination cursor".into());
            }
            cursor = Some(next);
        }
        Err(format!("list_models exceeded {MAX_MODEL_LIST_PAGES} pages"))
    }

    /// Executes model discovery exclusively through the shared HTTP host.
    async fn request_json(
        provider: &ProviderProfile,
        operation: &ProviderOperationSpec,
        protocol: DiscoveryProtocol,
        getter: KeyGetter,
        cursor: Option<&(&'static str, String)>,
    ) -> Result<Value, String> {
        if operation.handlerId != "http_json" {
            return Err(format!(
                "unsupported provider operation handler: {}",
                operation.handlerId
            ));
        }
        if operation.method != "GET" {
            return Err(format!(
                "unsupported provider operation method: {}",
                operation.method
            ));
        }
        let mut request = Self::request(provider, operation, protocol)?;
        if let Some((parameter, value)) = cursor {
            // A cursor is opaque data, not a URL. Keep the original origin,
            // route and headers, and let the shared transport apply credentials.
            let mut url = url::Url::parse(&request.url).map_err(|error| error.to_string())?;
            url.query_pairs_mut().append_pair(parameter, value);
            request.url = url.into();
        }
        let getter = if operation.requiresApiKey || protocol == DiscoveryProtocol::Gemini {
            getter.required()
        } else {
            getter
        };
        let response = execute_with_key_getter(
            defaultHttpHost(),
            request,
            getter,
            protocol.authentication(),
        ).await?;
        let body = String::from_utf8(response.body)
            .map_err(|error| format!("list_models response body is not UTF-8: {error}"))?;
        if response.statusCode < 200 || response.statusCode >= 300 {
            return Err(format!(
                "list_models request failed: {} {body}",
                response.statusCode
            ));
        }
        serde_json::from_str(&body).map_err(|error| error.to_string())
    }
    /// Encodes protocol metadata without looking up or materializing a credential.
    fn request(
        provider: &ProviderProfile,
        operation: &ProviderOperationSpec,
        protocol: DiscoveryProtocol,
    ) -> Result<HttpRequestData, String> {
        Ok(HttpRequestData {
            tlsProfile: None,
            url: protocol.request_url(provider, operation)?,
            method: operation.method.clone(),
            headers: protocol.request_headers(provider)?,
            body: Vec::new(),
            formFields: Vec::new(),
            fileParts: Vec::new(),
            connectTimeoutSeconds: 30,
            readTimeoutSeconds: 120,
            followRedirects: true,
            ignoreSsl: false,
            proxyHost: String::new(),
            proxyPort: 0,
        })
    }
}

/// A page cursor belongs to the successful account, not the provider's next
/// healthy key. Initial failover remains available; each later request still
/// reserves through the shared pool, but a changed credential aborts this
/// discovery instead of accepting another account's page. Explicit auth
/// headers continue to be handled by the shared transport as fixed credentials.
fn discovery_affinity(getter: KeyGetter) -> KeyGetter {
    let selected = Arc::new(OnceLock::<String>::new());
    let acquire_selected = selected.clone();
    let acquire_getter = getter.clone();
    KeyGetter::from_callbacks(
        Arc::new(move || {
            let selected = acquire_selected.clone();
            let getter = acquire_getter.clone();
            Box::pin(async move {
                let key = getter.acquire().await?;
                if selected.get().is_some_and(|id| id != &credential_id(&key)) {
                    return Err("list_models credential changed during pagination; retry discovery".into());
                }
                Ok(key)
            })
        }),
        Arc::new(move |key, started, outcome| {
            let selected = selected.clone();
            let getter = getter.clone();
            Box::pin(async move {
                getter.report(&key, started, outcome).await?;
                if outcome == ApiKeyOutcome::Success {
                    let _ = selected.set(credential_id(&key));
                }
                Ok(())
            })
        }),
    )
}
