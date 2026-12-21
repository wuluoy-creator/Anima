use std::error::Error;
use std::fmt;
use std::io;
use std::time::{Duration, SystemTime};

use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::StatusCode;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    NotConfigured,
    Network,
    Tls,
    Timeout,
    Unauthenticated,
    ProviderForbidden,
    ModelNotFound,
    EndpointNotFound,
    NotFound,
    RedirectBlocked,
    RateLimited,
    QuotaExhausted,
    LimitUnknown,
    InvalidRequest,
    ContextLimit,
    UpstreamUnavailable,
    ProtocolError,
    EmptyOutput,
    StreamInterrupted,
    ContentFiltered,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Network => "network",
            Self::Tls => "tls",
            Self::Timeout => "timeout",
            Self::Unauthenticated => "unauthenticated",
            Self::ProviderForbidden => "provider_forbidden",
            Self::ModelNotFound => "model_not_found",
            Self::EndpointNotFound => "endpoint_not_found",
            Self::NotFound => "not_found",
            Self::RedirectBlocked => "redirect_blocked",
            Self::RateLimited => "rate_limited",
            Self::QuotaExhausted => "quota_exhausted",
            Self::LimitUnknown => "limit_unknown",
            Self::InvalidRequest => "invalid_request",
            Self::ContextLimit => "context_limit",
            Self::UpstreamUnavailable => "upstream_unavailable",
            Self::ProtocolError => "protocol_error",
            Self::EmptyOutput => "empty_output",
            Self::StreamInterrupted => "stream_interrupted",
            Self::ContentFiltered => "content_filtered",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeoutStage {
    Connect,
    FirstText,
    Idle,
    Total,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: ErrorCode,
    pub http_status: Option<u16>,
    pub timeout_stage: Option<TimeoutStage>,
    pub retry_after: Option<Duration>,
}

impl Failure {
    pub(crate) fn new(code: ErrorCode, status: Option<StatusCode>) -> Self {
        Self {
            code,
            http_status: status.map(|value| value.as_u16()),
            timeout_stage: None,
            retry_after: None,
        }
    }

    pub(crate) fn timeout(stage: TimeoutStage, status: Option<StatusCode>) -> Self {
        Self {
            timeout_stage: Some(stage),
            ..Self::new(ErrorCode::Timeout, status)
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code.as_str())
    }
}

impl Error for Failure {}

pub(crate) fn send_failure(err: &reqwest::Error) -> Failure {
    if err.is_timeout() {
        return Failure::timeout(TimeoutStage::Connect, None);
    }
    let mut cause: Option<&(dyn Error + 'static)> = Some(err);
    while let Some(err) = cause {
        if err.is::<rustls::Error>() {
            return Failure::new(ErrorCode::Tls, None);
        }
        // io::Error::source can skip the wrapped error, including rustls's TLS failures.
        cause = err
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref)
            .map(|inner| inner as &(dyn Error + 'static))
            .or_else(|| err.source());
    }
    Failure::new(ErrorCode::Network, None)
}

#[derive(Deserialize)]
struct ErrorResponse {
    error: RemoteError,
}

#[derive(Deserialize)]
struct RemoteError {
    code: Option<String>,
}

pub(crate) fn http_failure(status: StatusCode, headers: &HeaderMap, body: &[u8]) -> Failure {
    use ErrorCode::*;
    let response = serde_json::from_slice::<ErrorResponse>(body).ok();
    let code = response.and_then(|response| response.error.code);
    let code = match (status.as_u16(), code.as_deref()) {
        (300..=399, _) => RedirectBlocked,
        (401, _) => Unauthenticated,
        (403 | 404, Some("model_not_found")) => ModelNotFound,
        (404, Some("endpoint_not_found")) => EndpointNotFound,
        (403, _) => ProviderForbidden,
        (404, _) => NotFound,
        (429, Some("rate_limit_exceeded")) => RateLimited,
        (429, Some("insufficient_quota")) => QuotaExhausted,
        (429, _) => LimitUnknown,
        (400..=499, Some("context_length_exceeded")) => ContextLimit,
        (400..=499, _) => InvalidRequest,
        (500..=599, _) => UpstreamUnavailable,
        _ => ProtocolError,
    };
    let retry_after = if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        headers
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| retry_after(value.trim(), SystemTime::now()))
    } else {
        None
    };
    Failure {
        retry_after,
        ..Failure::new(code, Some(status))
    }
}

fn retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        return value.parse().ok().map(Duration::from_secs);
    }
    httpdate::parse_http_date(value)
        .ok()
        .map(|date| date.duration_since(now).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_is_only_a_parsed_duration() {
        let now = httpdate::parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT").unwrap();
        assert_eq!(retry_after("42", now), Some(Duration::from_secs(42)));
        assert_eq!(
            retry_after("Sun, 06 Nov 1994 08:50:37 GMT", now),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            retry_after("Sun, 06 Nov 1994 08:48:37 GMT", now),
            Some(Duration::ZERO)
        );
        for invalid in [
            "",
            "+42",
            "-1",
            "arbitrary upstream text",
            "18446744073709551616",
        ] {
            assert_eq!(retry_after(invalid, now), None);
        }
    }
}
