use glob::Pattern;
use reqwest::{Proxy, Url};
use windows_registry::CURRENT_USER;

/// Reads the current user's manual Internet Settings when creating a connection pool.
pub(super) fn system_proxy() -> Option<Proxy> {
    // Leave environment proxy configuration and NO_PROXY matching to reqwest.
    if ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
    {
        return None;
    }
    let settings = CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    if settings.get_u32("ProxyEnable").ok()? == 0 {
        return None;
    }
    let server = settings.get_string("ProxyServer").ok()?;
    let exceptions = settings.get_string("ProxyOverride").unwrap_or_default();
    let rules = Rules::new(&server, &exceptions);
    Some(Proxy::custom(move |url| {
        rules.route(url).map(str::to_owned)
    }))
}

struct Rules {
    http: Option<String>,
    https: Option<String>,
    local: bool,
    bypass: Vec<Pattern>,
}

impl Rules {
    /// Parses a single proxy address or Windows per-protocol assignments.
    fn new(server: &str, exceptions: &str) -> Self {
        let address = |scheme: &str| {
            server.split(';').map(str::trim).find_map(|entry| {
                let value = match entry.split_once('=') {
                    Some((key, value)) if key.trim().eq_ignore_ascii_case(scheme) => value.trim(),
                    Some(_) => return None,
                    None => entry,
                };
                (!value.is_empty()).then(|| value.to_owned())
            })
        };
        let mut local = false;
        let mut bypass = Vec::new();
        for entry in exceptions.split(';').map(str::trim) {
            if entry.eq_ignore_ascii_case("<local>") {
                local = true;
            } else if let Ok(pattern) = Pattern::new(&entry.to_ascii_lowercase()) {
                bypass.push(pattern);
            }
        }
        Self {
            http: address("http"),
            https: address("https"),
            local,
            bypass,
        }
    }

    /// Keeps loopback services and Windows proxy exceptions on the local connection.
    fn route(&self, url: &Url) -> Option<&str> {
        let host = url.host_str()?;
        if host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
            || (self.local && !host.contains(['.', ':']))
            || self.bypass.iter().any(|pattern| pattern.matches(host))
        {
            return None;
        }
        match url.scheme() {
            "http" => self.http.as_deref(),
            "https" => self.https.as_deref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies common Windows rules without modifying the user's registry.
    #[test]
    fn routes_by_protocol_and_bypasses_local_services() {
        let rules = Rules::new("http=proxy:80;https=proxy:8080", "<local>;*.internal;10.*");
        for host in [
            "localhost",
            "127.0.0.1",
            "[::1]",
            "printer",
            "a.internal",
            "10.1.2.3",
        ] {
            assert_eq!(
                rules.route(&Url::parse(&format!("http://{host}/")).unwrap()),
                None
            );
        }
        let url = Url::parse("https://example.org/v1/models").unwrap();
        assert_eq!(rules.route(&url), Some("proxy:8080"));
        assert_eq!(
            rules.route(&Url::parse("http://example.org").unwrap()),
            Some("proxy:80")
        );
        assert_eq!(
            Rules::new("127.0.0.1:7897", "").route(&url),
            Some("127.0.0.1:7897")
        );
    }
}
