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

// The dashboard mixes JSON numbers and base-ten strings, including within
// one series. Reject signs, whitespace, fractions and overflow.
#[derive(Deserialize)]
#[serde(untagged)]
enum WireCount {
    Number(u64),
    Text(String),
}

impl WireCount {
    fn parse<E: serde::de::Error>(self) -> Result<u64, E> {
        match self {
            Self::Number(n) => Ok(n),
            Self::Text(s) if s.bytes().all(|b| b.is_ascii_digit()) => s.parse().map_err(E::custom),
            Self::Text(_) => Err(E::custom("expected an unsigned decimal count")),
        }
    }
}

fn count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    WireCount::deserialize(d)?.parse()
}

fn optional_count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Option::<WireCount>::deserialize(d)?
        .map(WireCount::parse)
        .transpose()
}

fn series<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Option<u64>>, D::Error> {
    Vec::<Option<WireCount>>::deserialize(d)?
        .into_iter()
        .map(|n| n.map(WireCount::parse).transpose())
        .collect()
}

/// Subscriber counts returned for one point or a range of dates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SubscriberCounts {
    /// A single count.
    Count(#[serde(deserialize_with = "count")] u64),
    /// Values in the same order as the dates. Gaps stay missing.
    Series(#[serde(deserialize_with = "series")] Vec<Option<u64>>),
    /// An unrecognised breakdown, retained without losing the email total.
    Other(serde_json::Value),
}

/// Publisher dashboard statistics. A missing figure is distinct from zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscriberStats {
    /// The dashboard's date or date axis, as returned.
    pub created_at: Option<serde_json::Value>,
    /// Subscriber counts across the requested range.
    pub subscribers: Option<SubscriberCounts>,
    /// Lifetime subscribers.
    pub lifetime_subscribers: Option<SubscriberCounts>,
    /// Complimentary subscribers.
    pub comp_subscribers: Option<SubscriberCounts>,
    /// Gift subscribers.
    pub gift_subscribers: Option<SubscriberCounts>,
    /// Free trial subscribers.
    pub free_trial_subscribers: Option<SubscriberCounts>,
    /// Founding subscribers.
    pub founding_subscribers: Option<SubscriberCounts>,
    /// Headline email subscriber total.
    #[serde(default, rename = "totalEmail", deserialize_with = "optional_count")]
    pub total_email: Option<u64>,
    /// Additional dashboard fields.
    #[serde(flatten)]
    pub extra: Extra,
}
