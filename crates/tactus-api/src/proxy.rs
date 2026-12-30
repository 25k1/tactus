use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProxyKind {
    #[default]
    Http,
    Socks5,
}

impl ProxyKind {
    pub const ALL: [ProxyKind; 2] = [ProxyKind::Http, ProxyKind::Socks5];

    pub fn name(self) -> &'static str {
        match self {
            ProxyKind::Http => "HTTP",
            ProxyKind::Socks5 => "SOCKS5",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Proxy {
    pub enabled: bool,
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    pub login: String,
    pub password: String,
}

impl Default for Proxy {
    fn default() -> Self {
        Self {
            enabled: false,
            kind: ProxyKind::Http,
            host: String::new(),
            port: 8080,
            login: String::new(),
            password: String::new(),
        }
    }
}

pub fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

impl Proxy {
    pub fn active(&self) -> bool {
        self.enabled && !self.host.trim().is_empty() && self.port != 0
    }

    pub fn url(&self) -> String {
        let scheme = match self.kind {
            ProxyKind::Http => "http",
            ProxyKind::Socks5 => "socks5h",
        };
        let credentials = if self.login.is_empty() {
            String::new()
        } else {
            format!("{}:{}@", encode_component(&self.login), encode_component(&self.password))
        };
        format!("{scheme}://{credentials}{}:{}", self.host.trim(), self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy(kind: ProxyKind, port: u16, login: &str) -> Proxy {
        Proxy { enabled: true, kind, host: "127.0.0.1".into(), port, login: login.into(), password: "p@ss word".into() }
    }

    #[test]
    fn builds_proxy_urls() {
        assert_eq!(proxy(ProxyKind::Http, 3128, "").url(), "http://127.0.0.1:3128");
        assert_eq!(proxy(ProxyKind::Socks5, 1080, "me").url(), "socks5h://me:p%40ss%20word@127.0.0.1:1080");
        assert!(!Proxy { host: " ".into(), ..proxy(ProxyKind::Http, 1, "") }.active());
    }
}
