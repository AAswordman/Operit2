use operit_host_api::HostManager::defaultHttpHost;
use operit_host_api::HttpRequestData;
use operit_model::ModelConfigData::{
    AvailableProviderModel, ProviderCatalogEntry, ProviderOperationSpec, ProviderProfile,
};
use serde_json::Value;

#[path = "model_list/mod.rs"]
pub(super) mod model_list;

use super::ApiKeyProvider::KeyGetter;
use super::ProviderHttp::execute_with_key_getter;
use model_list::DiscoveryProtocol;
use super::MediaGeneration::{MediaModel, media_family};

pub struct ModelListFetcher;

impl ModelListFetcher {
    /// Fetches provider models through the catalog operation and selected discovery protocol.
    pub async fn fetch(
        provider: &ProviderProfile,
        provider_catalog: &ProviderCatalogEntry,
        getter: KeyGetter,
    ) -> Result<Vec<AvailableProviderModel>, String> {
        Ok(Self::inventory(provider, provider_catalog, getter).await?.0)
    }

    /// Split output-only models before reading chat pricing and context metadata.
    pub async fn inventory(
        provider: &ProviderProfile,
        provider_catalog: &ProviderCatalogEntry,
        getter: KeyGetter,
    ) -> Result<(Vec<AvailableProviderModel>, Vec<MediaModel>), String> {
        let operation = match provider_catalog
            .operations
            .iter()
            .find(|operation| operation.operationType == "list_models")
        {
            Some(operation) => operation,
            None => return Ok((Vec::new(), Vec::new())),
        };
        let protocol = DiscoveryProtocol::for_provider(&provider.providerType);
        let response = Self::request_json(provider, operation, protocol, getter).await?;
        protocol.split_inventory(&response, operation)
    }

    /// Executes model discovery exclusively through the shared HTTP host.
    async fn request_json(
        provider: &ProviderProfile,
        operation: &ProviderOperationSpec,
        protocol: DiscoveryProtocol,
        getter: KeyGetter,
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
        if protocol == DiscoveryProtocol::Bearer {
            // Magpie exposes these two catalogs on the same discovery request.
            for name in ["X-Magpie-Drawers", "X-Magpie-Videomakers"] {
                if !request.headers.iter().any(|(key, _)| key.eq_ignore_ascii_case(name)) {
                    request.headers.push((name.into(), "1".into()));
                }
            }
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
