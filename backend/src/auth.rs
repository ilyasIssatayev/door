//! Client authentication is pluggable: implement [`ClientAuthenticator`] for your
//! identity provider (Entra ID JWT, sessions, ...) and swap it in `main.rs`.

use axum::http::{header::AUTHORIZATION, HeaderMap};
use subtle::ConstantTimeEq;

#[derive(Debug, Clone)]
pub struct Principal {
    /// Stable identifier recorded in the audit log for each open request.
    pub id: String,
}

#[async_trait::async_trait]
pub trait ClientAuthenticator: Send + Sync {
    /// Returns `None` to reject the request with 401.
    async fn authenticate(&self, headers: &HeaderMap) -> Option<Principal>;
}

/// Placeholder authenticator: named bearer tokens from `CLIENT_TOKENS`
/// (`name1:token1,name2:token2`). Meant to be replaced by real identity.
pub struct StaticTokenAuth {
    tokens: Vec<(String, String)>,
}

impl StaticTokenAuth {
    pub fn from_env() -> anyhow::Result<Self> {
        let raw = std::env::var("CLIENT_TOKENS")
            .map_err(|_| anyhow::anyhow!("CLIENT_TOKENS must be set (name:token,...)"))?;
        let tokens = raw
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|pair| {
                let (name, token) = pair
                    .trim()
                    .split_once(':')
                    .ok_or_else(|| anyhow::anyhow!("CLIENT_TOKENS entry must be name:token"))?;
                Ok((name.to_string(), token.to_string()))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        anyhow::ensure!(!tokens.is_empty(), "CLIENT_TOKENS is empty");
        Ok(Self { tokens })
    }
}

#[async_trait::async_trait]
impl ClientAuthenticator for StaticTokenAuth {
    async fn authenticate(&self, headers: &HeaderMap) -> Option<Principal> {
        let presented = bearer_token(headers)?;
        self.tokens
            .iter()
            .find(|(_, token)| secrets_equal(token, presented))
            .map(|(name, _)| Principal { id: name.clone() })
    }
}

pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

pub fn secrets_equal(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}
