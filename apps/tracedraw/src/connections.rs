//! Q03 connection management: two model connections, one for the
//! assistant's text planning and one for image generation. Each keeps its
//! own base URL, protocol and model name.
//!
//! A raw key never enters the settings: a connection stores only a key
//! reference such as `env:OPENAI_API_KEY`, and a key typed in the panel
//! lives in egui's temporary memory for that session only.

use crate::assistant::provider::{
    BaseUrl, Capabilities, ConfigError, FieldMapping, ProviderConfig, ProviderProtocol,
};
use serde::{Deserialize, Serialize};

#[path = "connection_history.rs"]
pub(crate) mod history;

/// The two connections kept apart in the settings and the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    /// Text planning: the Fangcun Assistant.
    Text,
    /// Image generation: the AI Generate panel.
    Image,
}

impl Channel {
    pub const ALL: [Channel; 2] = [Channel::Text, Channel::Image];

    /// The channel's name in the interface.
    pub fn key(self) -> &'static str {
        match self {
            Channel::Text => "conn.text",
            Channel::Image => "conn.image",
        }
    }

    /// The one-line hint under the channel's name.
    pub fn hint_key(self) -> &'static str {
        match self {
            Channel::Text => "conn.text_hint",
            Channel::Image => "conn.image_hint",
        }
    }
}

/// One connection. It never holds a key, only `key_ref`: the name of
/// where the host keeps it (`env:NAME`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub name: String,
    #[serde(serialize_with = "save_address")]
    pub base_url: String,
    pub protocol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapping: Option<FieldMapping>,
    pub model: String,
    #[serde(serialize_with = "save_reference")]
    pub key_ref: String,
    pub timeout_secs: u64,
    pub max_concurrency: u32,
    #[serde(deserialize_with = "load_slot_retries")]
    pub slot_retries: u8,
    pub cost_limit: Option<f64>,
    pub text: bool,
    pub tools: bool,
    pub images: bool,
    /// Saved endpoint bookmarks: display names and base URLs only,
    /// never a key. Empty unless the user saved one (E139).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<EndpointBookmark>,
}

/// One saved endpoint bookmark (E139). It holds a display name and a
/// base URL and nothing else; applying it only changes the
/// connection's `base_url`, and keys stay in `key_ref` / session
/// memory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndpointBookmark {
    pub name: String,
    pub url: String,
}

/// Most bookmarks kept on one connection; saving another drops the
/// oldest.
const MAX_BOOKMARKS: usize = 12;

pub(crate) const MAX_SLOT_RETRIES: u8 = 5;

fn load_slot_retries<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(i64::deserialize(d)?.clamp(0, i64::from(MAX_SLOT_RETRIES)) as u8)
}

impl Default for Connection {
    fn default() -> Connection {
        Connection {
            name: String::new(),
            base_url: "https://api.openai.com/v1".into(),
            protocol: ProviderProtocol::ChatCompletions.name().into(),
            mapping: None,
            model: String::new(),
            key_ref: "env:OPENAI_API_KEY".into(),
            timeout_secs: 60,
            max_concurrency: 2,
            slot_retries: 0,
            cost_limit: None,
            text: true,
            tools: false,
            images: false,
            bookmarks: Vec::new(),
        }
    }
}

impl Connection {
    /// The wire protocol this connection speaks; an unknown saved name
    /// falls back to Chat Completions.
    pub fn protocol(&self) -> ProviderProtocol {
        ProviderProtocol::parse(&self.protocol).unwrap_or(ProviderProtocol::ChatCompletions)
    }

    pub fn set_protocol(&mut self, protocol: ProviderProtocol) {
        self.protocol = protocol.name().to_string();
    }

    /// The settings in the adapter's own shape, so one validator checks
    /// both the saved connection and a request.
    pub fn config(&self) -> ProviderConfig {
        ProviderConfig {
            name: self.name.clone(),
            base_url: self.base_url.clone(),
            protocol: self.protocol(),
            model: self.model.clone(),
            key_ref: self.key_ref.clone(),
            timeout_secs: self.timeout_secs,
            max_concurrency: self.max_concurrency,
            cost_limit: self.cost_limit,
            capabilities: Capabilities {
                text: self.text,
                tools: self.tools,
                images: self.images,
            },
        }
    }

    /// Check the connection with the adapter's rules (address, HTTPS,
    /// model, key reference, timeout, concurrency, cost cap).
    pub fn validate(&self) -> Result<BaseUrl, ConfigError> {
        if self.base_url.contains(['?', '#']) {
            return Err(ConfigError::BadBaseUrl);
        }
        self.config().validate()
    }

    /// The key a reference names, read when needed and never stored.
    pub fn resolve_key(&self) -> Option<String> {
        resolve_key(&self.key_ref)
    }

    /// Whether `url` can be a bookmark address: the same rules a
    /// connection's `base_url` must pass before it is saved.
    fn address_is_saveable(url: &str) -> bool {
        BaseUrl::parse(url).is_ok() && !url.contains(['?', '#'])
    }

    /// The name a new bookmark starts with: the connection's name, or
    /// the address host when the name is blank.
    fn bookmark_default_name(&self) -> String {
        let name = self.name.trim();
        if !name.is_empty() {
            return name.to_string();
        }
        let rest = self
            .base_url
            .trim()
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(self.base_url.trim());
        let host = rest.split('/').next().unwrap_or("");
        if host.is_empty() {
            "endpoint".into()
        } else {
            host.into()
        }
    }

    /// Save the current endpoint as a bookmark (E139). A second save of
    /// the same address only refreshes the name; a full list drops its
    /// oldest entry. Returns whether the list changed.
    pub fn save_bookmark(&mut self) -> bool {
        let url = self.base_url.trim();
        if !Self::address_is_saveable(url) {
            return false;
        }
        let url = url.to_string();
        let name = self.bookmark_default_name();
        if let Some(existing) = self.bookmarks.iter_mut().find(|b| b.url == url) {
            if !name.is_empty() && existing.name != name {
                existing.name = name;
                return true;
            }
            return false;
        }
        if self.bookmarks.len() >= MAX_BOOKMARKS {
            self.bookmarks.remove(0);
        }
        self.bookmarks.push(EndpointBookmark { name, url });
        true
    }

    /// Switch the endpoint to the bookmark at `index`: only `base_url`
    /// changes, the model and the key reference stay. Returns whether
    /// the address changed.
    pub fn apply_bookmark(&mut self, index: usize) -> bool {
        let Some(url) = self.bookmarks.get(index).map(|b| b.url.clone()) else {
            return false;
        };
        if self.base_url.trim() == url || !Self::address_is_saveable(&url) {
            return false;
        }
        self.base_url = url;
        true
    }

    /// Rename the bookmark at `index`; blank names change nothing.
    pub fn rename_bookmark(&mut self, index: usize, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        match self.bookmarks.get_mut(index) {
            Some(bookmark) if bookmark.name != name => {
                bookmark.name = name.to_string();
                true
            }
            _ => false,
        }
    }

    /// Remove the bookmark at `index`. When it is the current endpoint,
    /// the connection falls back to the default address (E139).
    /// Returns whether the list changed.
    pub fn delete_bookmark(&mut self, index: usize) -> bool {
        if index >= self.bookmarks.len() {
            return false;
        }
        let url = self.bookmarks.remove(index).url;
        if self.base_url.trim() == url {
            self.base_url = Connection::default().base_url;
        }
        true
    }
}

/// Read the key a `key_ref` names (`env:NAME`). The value goes to the
/// caller only and is never logged or saved.
fn env_name(reference: &str) -> Option<&str> {
    let name = reference.trim().strip_prefix("env:")?;
    let first = name.as_bytes().first()?;
    if !(first.is_ascii_alphabetic() || *first == b'_')
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    Some(name)
}

fn save_reference<S: serde::Serializer>(value: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(if key_ref_supported(value) {
        value.trim()
    } else {
        ""
    })
}

fn save_address<S: serde::Serializer>(value: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(
        if BaseUrl::parse(value).is_ok() && !value.contains(['?', '#']) {
            value.trim()
        } else {
            ""
        },
    )
}

pub fn resolve_key(key_ref: &str) -> Option<String> {
    let name = env_name(key_ref)?;
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

pub fn key_ref_supported(key_ref: &str) -> bool {
    env_name(key_ref).is_some()
}

/// Both connections, saved in `settings.json` under `connections`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connections {
    pub text: Connection,
    pub image: Connection,
    /// E136: local usage counters (see [`Usage`]); never a bill.
    pub usage: Usage,
    #[serde(skip_serializing_if = "history::History::is_empty")]
    pub(crate) history: history::History,
}

impl Default for Connections {
    fn default() -> Connections {
        Connections {
            text: Connection {
                name: "Fangcun Assistant".into(),
                text: true,
                tools: true,
                ..Connection::default()
            },
            image: Connection {
                name: "AI Generate".into(),
                text: false,
                tools: false,
                images: true,
                ..Connection::default()
            },
            usage: Usage::default(),
            history: Default::default(),
        }
    }
}

impl Connections {
    pub fn channel(&self, channel: Channel) -> &Connection {
        match channel {
            Channel::Text => &self.text,
            Channel::Image => &self.image,
        }
    }

    pub fn channel_mut(&mut self, channel: Channel) -> &mut Connection {
        match channel {
            Channel::Text => &mut self.text,
            Channel::Image => &mut self.image,
        }
    }

    /// What keeps each connection from being ready, in channel order.
    pub fn problems(&self) -> Vec<(Channel, ConfigError)> {
        Channel::ALL
            .into_iter()
            .filter_map(|c| self.channel(c).validate().err().map(|e| (c, e)))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// E136: local usage meter. A self-contained section so later merges of the
// connection settings touch as little of this file as possible.
// ---------------------------------------------------------------------------

/// Local usage counters, saved with the connections on this device.
/// `requests` counts the image-generation requests the panel sent and had
/// answered; `ok` and `failed` how each one ended. This is a local
/// statistic kept for orientation, never a bill.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub requests: u32,
    pub ok: u32,
    pub failed: u32,
}

impl Usage {
    /// Count one answered request, by whether it succeeded.
    pub fn record(&mut self, ok: bool) {
        self.requests = self.requests.saturating_add(1);
        if ok {
            self.ok = self.ok.saturating_add(1);
        } else {
            self.failed = self.failed.saturating_add(1);
        }
    }

    /// Back to zero; the next request starts a new count.
    pub fn reset(&mut self) {
        *self = Usage::default();
    }
}

/// Example local prices for a completed request, in whole fen. They
/// describe a budgeting scenario, never a particular provider's rates.
#[derive(Clone, Copy)]
pub(crate) enum LocalRate {
    Unpriced,
    Picture,
    Svg,
}

impl LocalRate {
    pub(crate) const fn fen(self) -> u64 {
        match self {
            Self::Unpriced => 0,
            Self::Picture => 10,
            Self::Svg => 1,
        }
    }
}

/// Session estimates stay out of saved settings. Old counts have no
/// request types and cannot be priced retroactively.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SessionUsage {
    pub counts: Usage,
    pub estimated_fen: u64,
}

impl SessionUsage {
    pub(crate) fn record(&mut self, totals: &mut Usage, ok: bool, rate: LocalRate) {
        totals.record(ok);
        self.counts.record(ok);
        if ok {
            self.estimated_fen = self.estimated_fen.saturating_add(rate.fen());
        }
    }

    pub(crate) fn clear(&mut self, totals: &mut Usage) {
        totals.reset();
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(mut conn: Connection) -> Connection {
        conn.model = "test-model".into();
        conn
    }

    #[test]
    fn advanced_limits_are_per_channel_and_old_settings_keep_defaults() {
        let mut c = Connections::default();
        c.text = ready(c.text);
        let mut saved = serde_json::to_value(&c).unwrap();
        saved["text"]
            .as_object_mut()
            .unwrap()
            .remove("slot_retries");
        let old: Connections = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(
            (
                old.text.timeout_secs,
                old.text.max_concurrency,
                old.text.slot_retries
            ),
            (60, 2, 0)
        );
        for (raw, expected) in [(-1, 0), (3, 3), (6, 5)] {
            saved["text"]["slot_retries"] = serde_json::json!(raw);
            let back: Connections = serde_json::from_value(saved.clone()).unwrap();
            assert_eq!(back.text.slot_retries, expected);
            assert_eq!(back.image.slot_retries, 0);
        }
        for (seconds, count, valid) in [
            (0, 1, false),
            (601, 1, false),
            (1, 0, false),
            (1, 17, false),
            (1, 1, true),
            (600, 16, true),
        ] {
            c.text.timeout_secs = seconds;
            c.text.max_concurrency = count;
            assert_eq!(c.text.validate().is_ok(), valid);
        }
    }

    #[test]
    fn two_connections_keep_their_own_address_and_model() {
        let mut conns = Connections::default();
        conns.text.base_url = "https://text.example.com/v1".into();
        conns.text.model = "planner-1".into();
        conns.image.base_url = "https://image.example.com/proxy/v1".into();
        conns.image.model = "painter-2".into();
        conns.image.set_protocol(ProviderProtocol::Responses);

        let json = serde_json::to_string(&conns).unwrap();
        let back: Connections = serde_json::from_str(&json).unwrap();

        assert_eq!(back.text.base_url, "https://text.example.com/v1");
        assert_eq!(back.text.model, "planner-1");
        assert_eq!(back.image.base_url, "https://image.example.com/proxy/v1");
        assert_eq!(back.image.model, "painter-2");
        assert_eq!(back.text.protocol(), ProviderProtocol::ChatCompletions);
        assert_eq!(back.image.protocol(), ProviderProtocol::Responses);
        assert_ne!(back.text.base_url, back.image.base_url);
        assert_ne!(back.text.model, back.image.model);
        assert!(back.problems().is_empty(), "{:?}", back.problems());
    }

    #[test]
    fn settings_json_never_holds_the_key_only_its_reference() {
        let name = "TRACEDRAW_Q03_TEST_SECRET";
        let secret = "sk-q03-never-saved-9f3a";
        std::env::set_var(name, secret);

        let mut conns = Connections::default();
        conns.text = ready(conns.text);
        conns.image = ready(conns.image);
        conns.text.key_ref = format!("env:{name}");
        conns.image.key_ref = format!("env:{name}");

        let mut settings = crate::settings::Settings::default();
        settings.connections = conns.clone();
        let saved = serde_json::to_string(&settings).unwrap();
        assert!(!saved.contains(secret), "the key leaked into settings.json");
        assert!(saved.contains(&format!("env:{name}")));
        assert!(!format!("{conns:?}").contains(secret));

        // What a restart reads: only the reference; the key is looked up
        // from where the reference points.
        let back: crate::settings::Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(back.connections, conns);
        assert_eq!(back.connections.text.resolve_key().as_deref(), Some(secret));
        assert_eq!(
            back.connections.image.resolve_key().as_deref(),
            Some(secret)
        );

        std::env::remove_var(name);
        assert!(back.connections.text.resolve_key().is_none());
        assert!(back.connections.image.resolve_key().is_none());
    }

    #[test]
    fn invalid_credentials_are_not_persisted() {
        for bad in [
            "raw-secret",
            "env:KEY=raw-secret",
            "env:9BAD",
            "env:INVALID NAME",
        ] {
            let mut c = Connection::default();
            c.key_ref = bad.into();
            c.base_url = "https://example.com/v1?token=raw-secret".into();
            let saved = serde_json::to_value(&c).unwrap();
            assert_eq!(saved["key_ref"], "");
            assert_eq!(saved["base_url"], "");
            assert!(!key_ref_supported(bad));
        }
    }

    #[test]
    fn a_connection_is_checked_with_the_adapter_rules() {
        let mut c = ready(Connection {
            name: "A".into(),
            ..Connection::default()
        });
        assert!(c.validate().is_ok());
        c.base_url = "http://example.com/v1".into();
        assert_eq!(c.validate(), Err(ConfigError::NotHttps));
        c.base_url = "http://127.0.0.1:8080/v1".into();
        assert!(c.validate().is_ok());
        c.base_url = "https://user:pw@example.com/v1".into();
        assert_eq!(c.validate(), Err(ConfigError::UserInfoNotAllowed));
        c.base_url = "https://example.com/v1".into();
        c.model.clear();
        assert_eq!(c.validate(), Err(ConfigError::EmptyModel));
        c.model = "m".into();
        c.key_ref.clear();
        assert_eq!(c.validate(), Err(ConfigError::EmptyKeyRef));
        c.key_ref = "env:".into();
        assert!(!key_ref_supported(&c.key_ref));
        assert!(c.resolve_key().is_none());
        c.key_ref = "credential:x".into();
        assert!(!key_ref_supported(&c.key_ref));
    }

    #[test]
    fn only_successful_priced_replies_add_to_this_session() {
        let mut totals = Usage::default();
        totals.record(true);
        let mut session = SessionUsage::default();
        session.record(&mut totals, true, LocalRate::Picture);
        session.record(&mut totals, false, LocalRate::Picture);
        session.record(&mut totals, true, LocalRate::Unpriced);
        session.record(&mut totals, true, LocalRate::Svg);
        assert_eq!(session.estimated_fen, 11);
        assert_eq!(session.counts, Usage { requests: 4, ok: 3, failed: 1 });
        assert_eq!(totals, Usage { requests: 5, ok: 4, failed: 1 });
        session.clear(&mut totals);
        assert_eq!(session, SessionUsage::default());
        assert_eq!(totals, Usage::default());
    }

    #[test]
    fn a_full_saved_counter_cannot_wrap_or_hide_the_session() {
        let mut totals = Usage { requests: u32::MAX, ok: 0, failed: u32::MAX };
        let mut session = SessionUsage::default();
        session.record(&mut totals, false, LocalRate::Svg);
        assert_eq!((totals.requests, totals.failed), (u32::MAX, u32::MAX));
        assert_eq!(session.counts.failed, 1);
        assert_eq!(session.estimated_fen, 0);
    }

    #[test]
    fn usage_counts_each_answered_request_and_resets_to_zero() {
        let mut usage = Usage::default();
        usage.record(true);
        usage.record(true);
        usage.record(false);
        assert_eq!((usage.requests, usage.ok, usage.failed), (3, 2, 1));
        usage.record(false);
        assert_eq!((usage.requests, usage.ok, usage.failed), (4, 2, 2));
        usage.reset();
        assert_eq!(usage, Usage::default());
    }

    #[test]
    fn usage_is_saved_with_the_connections_and_defaults_when_absent() {
        let mut conns = Connections::default();
        conns.usage.record(true);
        conns.usage.record(false);
        conns.usage.record(false);

        let json = serde_json::to_string(&conns).unwrap();
        let back: Connections = serde_json::from_str(&json).unwrap();
        assert_eq!(back.usage, conns.usage);

        // Settings written before E136 carry no usage at all.
        let bare: Connections = serde_json::from_str(r#"{"text":{},"image":{}}"#).unwrap();
        assert_eq!(bare.usage, Usage::default());
    }

    fn bookmarked() -> Connection {
        let mut conn = ready(Connection::default());
        conn.name = "Planner".into();
        conn.base_url = "https://api.example.com/v1".into();
        assert!(conn.save_bookmark());
        conn
    }

    #[test]
    fn saving_a_bookmark_keeps_only_a_name_and_an_address() {
        let name = "TRACEDRAW_E139_TEST_SECRET";
        let secret = "sk-e139-never-saved";
        std::env::set_var(name, secret);
        let mut conn = Connection::default();
        conn.name = "Planner".into();
        conn.base_url = "https://api.example.com/v1".into();
        conn.key_ref = format!("env:{name}");
        assert!(conn.save_bookmark());
        assert_eq!(conn.bookmarks.len(), 1);
        assert_eq!(conn.bookmarks[0].name, "Planner");
        assert_eq!(conn.bookmarks[0].url, "https://api.example.com/v1");

        // The saved settings hold the address and the name, never the key.
        let saved = serde_json::to_string(&conn).unwrap();
        assert!(saved.contains("api.example.com"));
        assert!(!saved.contains(secret));

        // Saving the same address again merges instead of duplicating;
        // an invalid or empty address saves nothing.
        assert!(!conn.save_bookmark());
        assert_eq!(conn.bookmarks.len(), 1);
        conn.base_url.clear();
        assert!(!conn.save_bookmark());
        conn.base_url = "https://api.example.com/v1?token=x".into();
        assert!(!conn.save_bookmark());
        conn.base_url = "http://api.example.com/v1".into();
        assert!(!conn.save_bookmark());
        std::env::remove_var(name);
    }

    #[test]
    fn a_blank_connection_name_becomes_the_address_host() {
        let mut conn = ready(Connection::default());
        conn.name.clear();
        conn.base_url = "https://relay.example.com:8443/proxy/v1".into();
        assert!(conn.save_bookmark());
        assert_eq!(conn.bookmarks[0].name, "relay.example.com:8443");
    }

    #[test]
    fn applying_a_bookmark_switches_only_the_address() {
        let mut conn = bookmarked();
        conn.model = "planner-1".into();
        conn.key_ref = "env:PRIVATE_KEY".into();
        conn.base_url = "https://other.example.com/v1".into();

        assert!(conn.apply_bookmark(0));
        assert_eq!(conn.base_url, "https://api.example.com/v1");
        assert_eq!(conn.model, "planner-1");
        assert_eq!(conn.key_ref, "env:PRIVATE_KEY");

        // Applying the address already in use changes nothing; unknown
        // indexes are refused.
        assert!(!conn.apply_bookmark(0));
        assert!(!conn.apply_bookmark(7));
    }

    #[test]
    fn deleting_the_current_bookmark_falls_back_to_the_default_address() {
        let mut conn = bookmarked();
        assert!(conn.delete_bookmark(0));
        assert!(conn.bookmarks.is_empty());
        assert_eq!(conn.base_url, Connection::default().base_url);

        // Deleting another bookmark leaves the current address alone.
        let mut conn = bookmarked();
        conn.base_url = "https://other.example.com/v1".into();
        assert!(conn.delete_bookmark(0));
        assert_eq!(conn.base_url, "https://other.example.com/v1");
        assert!(!conn.delete_bookmark(0));
        assert!(!conn.delete_bookmark(5));
    }

    #[test]
    fn bookmark_names_are_trimmed_and_blank_names_change_nothing() {
        let mut conn = bookmarked();
        assert!(conn.rename_bookmark(0, "  Work relay  "));
        assert_eq!(conn.bookmarks[0].name, "Work relay");
        assert!(!conn.rename_bookmark(0, "Work relay"));
        assert!(!conn.rename_bookmark(0, "   "));
        assert!(!conn.rename_bookmark(9, "x"));
        assert_eq!(conn.bookmarks[0].name, "Work relay");
    }

    #[test]
    fn the_bookmark_list_is_capped_and_keeps_the_newest() {
        let mut conn = bookmarked();
        for n in 1..=MAX_BOOKMARKS + 1 {
            conn.base_url = format!("https://host{n}.example.com/v1");
            assert!(conn.save_bookmark());
        }
        assert_eq!(conn.bookmarks.len(), MAX_BOOKMARKS);
        assert_eq!(conn.bookmarks[0].url, "https://host2.example.com/v1");
        assert_eq!(
            conn.bookmarks[MAX_BOOKMARKS - 1].url,
            format!("https://host{}.example.com/v1", MAX_BOOKMARKS + 1)
        );
    }

    #[test]
    fn settings_saved_before_bookmarks_still_load() {
        let mut conn = ready(Connection::default());
        let without = serde_json::to_string(&conn).unwrap();
        assert!(!without.contains("bookmarks"));
        conn.base_url = "https://api.example.com/v1".into();
        assert!(conn.save_bookmark());
        let with = serde_json::to_string(&conn).unwrap();
        let back: Connection = serde_json::from_str(&without).unwrap();
        assert!(back.bookmarks.is_empty());
        let back: Connection = serde_json::from_str(&with).unwrap();
        assert_eq!(back, conn);
    }
}
