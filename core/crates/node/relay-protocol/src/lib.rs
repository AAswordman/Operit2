//! Versioned relay control messages. The relay never interprets Operit Link frames.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const VERSION: u32 = 3;
pub const PATH: &str = "/operit/relay/v3";
pub const MAX_CONTROL_BYTES: usize = 8192;
pub const MAX_SIGNAL_BYTES: usize = 65536;
pub const MAX_DATA_BYTES: usize = 4 * 1024 * 1024 + 4096;
pub const MAX_DEVICES: usize = 256;

/// Private registration settings, stored only on the receiving device.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RelayConfig {
    pub server: String,
    pub accessToken: String,
    #[serde(default)]
    pub discoveryToken: String,
    pub receiverKey: String,
}

impl RelayConfig {
    /// Derives the exact user-selected discovery namespace without transmitting its original text.
    pub fn group(&self) -> Result<String, String> {
        if self.discoveryToken.is_empty() || self.discoveryToken.len() > 256 {
            return Err("Relay discovery token must contain 1–256 bytes".into());
        }
        Ok(digest("discovery-group", &self.discoveryToken))
    }
}

/// Untrusted display metadata advertised by a registered device, never an authorization grant.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceIdentity {
    pub nodeId: String,
    pub displayName: String,
}

/// A live device coordinate visible to authorized clients in the same discovery group.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscoveredDevice {
    pub identity: DeviceIdentity,
    pub endpoint: String,
}

/// Bounds untrusted discovery metadata before publishing or accepting a candidate.
pub fn valid_device(identity: &DeviceIdentity) -> bool {
    !identity.nodeId.is_empty() && identity.nodeId.len() <= 160
        && !identity.nodeId.chars().any(|ch| ch.is_whitespace() || ch.is_control() || "/\\?#".contains(ch))
        && !identity.displayName.is_empty() && identity.displayName.len() <= 256
        && !identity.displayName.chars().any(char::is_control)
}

/// Commands sent before a socket becomes a transparent ordered data pipe.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Listen {
        version: u32,
        token: String,
        group: String,
        receiver: String,
        #[serde(default)]
        identity: Option<DeviceIdentity>,
    },
    Discover { version: u32, token: String, group: String },
    Dial {
        version: u32,
        token: String,
        group: String,
        endpoint: String,
    },
    DialIce { version: u32, token: String, group: String, endpoint: String },
    AcceptIce { version: u32, token: String, group: String, ticket: String },
    Accept {
        version: u32,
        token: String,
        group: String,
        ticket: String,
    },
}

/// Responses remain separate from the end-to-end pairing and business protocol.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Response {
    Listening,
    Incoming { ticket: String },
    Ready,
    Negotiate { stunServers: Vec<String> },
    Device { device: DiscoveredDevice },
    Discovered,
    Error { code: String },
}

/// End-to-end path negotiation runs before Link framing on an opaque rendezvous pipe.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum PathMessage {
    Offer { description: Option<String> },
    Answer { description: Option<String> },
    Select { direct: bool },
    Selected { direct: bool },
    Verdict { outcome: IceOutcome },
}

/// Bounded telemetry without addresses or application data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IceOutcome {
    Direct,
    OfferUnavailable,
    AnswerUnavailable,
    InvalidAnswer,
    OpenFailed,
    OpenTimeout,
    ReceiverFailed,
    ReceiverTimeout,
}

/// Derives public lookup identifiers without disclosing their private input.
pub fn digest(domain: &str, value: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(domain.as_bytes());
    hash.update([0]);
    hash.update(value.as_bytes());
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Validates opaque 256-bit identifiers before allocating relay resources.
pub fn valid_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Normalizes a user-entered service origin; bare IP:port explicitly selects WS.
pub fn server_url(input: &str) -> Result<String, String> {
    let input = input.trim();
    let rendered = if input.contains("://") {
        input.to_owned()
    } else {
        format!("ws://{input}")
    };
    let url = url::Url::parse(&rendered).map_err(|_| "Invalid relay server address")?;
    if !matches!(url.scheme(), "ws" | "wss")
        || url.host().is_none()
        || !matches!(url.port_or_known_default(), Some(1..=65535))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
        || rendered.len() > 512
    {
        return Err("Relay server must be an IP:port or WS(S) origin".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// Encodes a dial coordinate that cannot be mistaken for an ordinary WebSocket peer.
pub fn endpoint(server: &str, id: &str) -> Result<String, String> {
    if !valid_id(id) {
        return Err("Invalid relay endpoint".into());
    }
    Ok(format!("relay+{}/{id}", server_url(server)?))
}

/// Recovers the service origin and public receiver handle from a typed relay address.
pub fn parse_endpoint(address: &str) -> Result<(String, String), String> {
    let address = address
        .strip_prefix("relay+")
        .ok_or("Invalid relay endpoint scheme")?;
    let (server, id) = address.rsplit_once('/').ok_or("Missing relay endpoint")?;
    if !valid_id(id) {
        return Err("Invalid relay endpoint".into());
    }
    Ok((server_url(server)?, id.to_owned()))
}

/// Frames control JSON independently of WebSocket callback or fragment boundaries.
pub fn encode<T: Serialize>(message: &T) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(message).map_err(|error| error.to_string())?;
    if bytes.len() > MAX_CONTROL_BYTES {
        return Err("Relay control message exceeds limit".into());
    }
    let mut frame = Vec::with_capacity(bytes.len() + 4);
    frame.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    frame.extend_from_slice(&bytes);
    Ok(frame)
}
