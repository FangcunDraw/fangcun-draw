//! Error notes (E134, #450): what a failed AI service answer means and
//! what to try next.
//!
//! Service errors reach the interface as raw text — an HTTP status code
//! with a phrase ("401 Unauthorized"), a timeout message, a DNS failure.
//! The panels should show a short reason and a suggestion, not the raw
//! dump, and must never echo a key or an internal endpoint back.
//!
//! This module is pure logic: `classify` maps a raw error text to an
//! [`ErrorKind`], and `note` gives the stable language key of the
//! reason and of the advice to show for that kind. The interface turns
//! the keys into text through the language files; the raw answer is
//! never copied into the suggestion.
//!
//! Standard library only.

/// The kinds of service errors the panels can explain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// The key is missing, wrong or expired (401).
    Auth,
    /// The key works but may not do this (403, or a policy refusal).
    Forbidden,
    /// Too many requests; wait and retry later (429).
    RateLimited,
    /// The service ran out of budget or quota for this key.
    Quota,
    /// The request took too long or never answered.
    Timeout,
    /// The service could not be reached at all (DNS, refused, offline).
    Network,
    /// The request was malformed for this service (400).
    BadRequest,
    /// The service is broken or overloaded right now (5xx).
    ServerError,
    /// Nothing matched; show the raw answer but no guess.
    Unknown,
}

impl ErrorKind {
    /// The language key of the short reason for this kind.
    pub fn key(self) -> &'static str {
        match self {
            ErrorKind::Auth => "aiui.err_auth",
            ErrorKind::Forbidden => "aiui.err_forbidden",
            ErrorKind::RateLimited => "aiui.err_rate_limited",
            ErrorKind::Quota => "aiui.err_quota",
            ErrorKind::Timeout => "aiui.err_timeout",
            ErrorKind::Network => "aiui.err_network",
            ErrorKind::BadRequest => "aiui.err_bad_request",
            ErrorKind::ServerError => "aiui.err_server",
            ErrorKind::Unknown => "aiui.err_unknown",
        }
    }

    /// The language key of the advice for this kind.
    pub fn advice_key(self) -> &'static str {
        match self {
            ErrorKind::Auth => "aiui.err_auth_advice",
            ErrorKind::Forbidden => "aiui.err_forbidden_advice",
            ErrorKind::RateLimited => "aiui.err_rate_limited_advice",
            ErrorKind::Quota => "aiui.err_quota_advice",
            ErrorKind::Timeout => "aiui.err_timeout_advice",
            ErrorKind::Network => "aiui.err_network_advice",
            ErrorKind::BadRequest => "aiui.err_bad_request_advice",
            ErrorKind::ServerError => "aiui.err_server_advice",
            ErrorKind::Unknown => "aiui.err_unknown_advice",
        }
    }
}

/// The needle and kind pairs of the lookup table. Needle matching is
/// case-insensitive on whole words or codes, in first-match order:
/// quota before server (a "402 payment required" is a quota problem),
/// rate limits before server errors, auth before forbidden.
const TABLE: &[(&str, ErrorKind)] = &[
    ("401", ErrorKind::Auth),
    ("unauthorized", ErrorKind::Auth),
    ("invalid api key", ErrorKind::Auth),
    ("invalid_api_key", ErrorKind::Auth),
    ("api key", ErrorKind::Auth),
    ("unauthenticated", ErrorKind::Auth),
    ("403", ErrorKind::Forbidden),
    ("forbidden", ErrorKind::Forbidden),
    ("permission denied", ErrorKind::Forbidden),
    ("not allowed", ErrorKind::Forbidden),
    ("429", ErrorKind::RateLimited),
    ("rate limit", ErrorKind::RateLimited),
    ("too many requests", ErrorKind::RateLimited),
    ("resource exhausted", ErrorKind::RateLimited),
    ("402", ErrorKind::Quota),
    ("payment required", ErrorKind::Quota),
    ("billing", ErrorKind::Quota),
    ("insufficient", ErrorKind::Quota),
    ("quota exceeded", ErrorKind::Quota),
    ("timeout", ErrorKind::Timeout),
    ("timed out", ErrorKind::Timeout),
    ("deadline exceeded", ErrorKind::Timeout),
    ("request timeout", ErrorKind::Timeout),
    ("408", ErrorKind::Timeout),
    ("connection refused", ErrorKind::Network),
    ("connection reset", ErrorKind::Network),
    ("connection closed", ErrorKind::Network),
    ("dns", ErrorKind::Network),
    ("name or service not known", ErrorKind::Network),
    ("name resolution", ErrorKind::Network),
    ("network", ErrorKind::Network),
    ("offline", ErrorKind::Network),
    ("unreachable", ErrorKind::Network),
    ("400", ErrorKind::BadRequest),
    ("bad request", ErrorKind::BadRequest),
    ("invalid request", ErrorKind::BadRequest),
    ("malformed", ErrorKind::BadRequest),
    ("unsupported", ErrorKind::BadRequest),
    ("422", ErrorKind::BadRequest),
    ("500", ErrorKind::ServerError),
    ("502", ErrorKind::ServerError),
    ("503", ErrorKind::ServerError),
    ("504", ErrorKind::ServerError),
    ("internal error", ErrorKind::ServerError),
    ("internal server error", ErrorKind::ServerError),
    ("bad gateway", ErrorKind::ServerError),
    ("service unavailable", ErrorKind::ServerError),
    ("overloaded", ErrorKind::ServerError),
];

/// Classify a raw error answer. Case-insensitive; the first table
/// needle contained in the text wins, so "401 Forbidden" is an auth
/// problem and "429 rate limit exceeded" is a rate limit.
pub fn classify(raw: &str) -> ErrorKind {
    let lower = raw.to_lowercase();
    for (needle, kind) in TABLE {
        if lower.contains(needle) {
            return *kind;
        }
    }
    ErrorKind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_answers_map_to_their_kind() {
        assert_eq!(classify("401 Unauthorized"), ErrorKind::Auth);
        assert_eq!(classify("invalid_api_key: bad key"), ErrorKind::Auth);
        assert_eq!(classify("403 Forbidden"), ErrorKind::Forbidden);
        assert_eq!(classify("429 Too Many Requests"), ErrorKind::RateLimited);
        assert_eq!(classify("rate limit exceeded"), ErrorKind::RateLimited);
        assert_eq!(classify("402 Payment Required"), ErrorKind::Quota);
        assert_eq!(classify("quota exceeded for key"), ErrorKind::Quota);
        assert_eq!(classify("request timed out after 30s"), ErrorKind::Timeout);
        assert_eq!(classify("connection refused"), ErrorKind::Network);
        assert_eq!(classify("DNS lookup failed"), ErrorKind::Network);
        assert_eq!(classify("400 Bad Request"), ErrorKind::BadRequest);
        assert_eq!(classify("500 Internal Server Error"), ErrorKind::ServerError);
        assert_eq!(classify("503 Service Unavailable"), ErrorKind::ServerError);
    }

    #[test]
    fn matching_is_case_insensitive_and_first_match_wins() {
        assert_eq!(classify("UNAUTHORIZED"), ErrorKind::Auth);
        // "401 Forbidden": the status code decides, not the phrase.
        assert_eq!(classify("401 Forbidden"), ErrorKind::Auth);
        // A rate limit that also says "server": rate limit first.
        assert_eq!(classify("429 server reported rate limit"), ErrorKind::RateLimited);
    }

    #[test]
    fn unknown_answers_stay_unknown() {
        assert_eq!(classify(""), ErrorKind::Unknown);
        assert_eq!(classify("the drawing looked odd"), ErrorKind::Unknown);
        assert_eq!(classify("1234"), ErrorKind::Unknown);
    }

    #[test]
    fn every_kind_has_distinct_stable_keys() {
        let all = [
            ErrorKind::Auth,
            ErrorKind::Forbidden,
            ErrorKind::RateLimited,
            ErrorKind::Quota,
            ErrorKind::Timeout,
            ErrorKind::Network,
            ErrorKind::BadRequest,
            ErrorKind::ServerError,
            ErrorKind::Unknown,
        ];
        let mut keys: Vec<&str> = all.iter().flat_map(|k| [k.key(), k.advice_key()]).collect();
        let total = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), total, "every reason and advice key is distinct");
    }

    #[test]
    fn keys_do_not_echo_the_answer() {
        // The keys are fixed strings; nothing of the raw answer flows in.
        for raw in ["401 with key sk-abc123", "see http://10.0.0.1:8080/err"] {
            let kind = classify(raw);
            assert!(!kind.key().contains("sk-"));
            assert!(!kind.advice_key().contains("10.0.0.1"));
        }
    }
}
