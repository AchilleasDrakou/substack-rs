use serde::{Deserialize, Serialize};

use super::Extra;

/// The short description of a publication that Substack embeds in profiles,
/// bylines and posts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicationSummary {
    /// Numeric publication id.
    pub id: u64,
    /// Display name.
    #[serde(default)]
    pub name: Option<String>,
    /// The `<subdomain>.substack.com` part of the address.
    #[serde(default)]
    pub subdomain: Option<String>,
    /// Custom domain, such as `www.example.com`, when the publication has one.
    #[serde(default)]
    pub custom_domain: Option<String>,
    /// Logo image URL.
    #[serde(default)]
    pub logo_url: Option<String>,
    /// User id of the publication's owner.
    #[serde(default)]
    pub author_id: Option<u64>,
    /// Everything else Substack returned.
    #[serde(flatten)]
    pub extra: Extra,
}

impl PublicationSummary {
    /// The publication's `https://<subdomain>.substack.com` address. This
    /// address is the one to use for calls that need the session cookie.
    pub fn substack_url(&self) -> Option<String> {
        self.subdomain
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| format!("https://{s}.substack.com"))
    }
}
