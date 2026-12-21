#![forbid(unsafe_code)]

mod chat;
mod endpoint;
mod failure;
mod sse;
mod verification;

use std::error::Error;
use std::fmt;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use chat::{ChatCompletions, ModelStream};
pub use endpoint::ApiBase;
pub use failure::{ErrorCode, Failure, TimeoutStage};
pub use verification::{
    verify_chat_completions, VerificationError, VerificationOutcome, VerificationOutputField,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    MainChat,
    IntentSuggestion,
    AgentTask,
    Verification,
}

pub struct ModelTarget {
    pub provider_id: String,
    pub api_base: ApiBase,
    pub model_id: String,
    pub supports_temperature: bool,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Serialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

#[derive(Clone, Copy)]
pub enum OutputLimit {
    MaxCompletionTokens(NonZeroU32),
    MaxTokens(NonZeroU32),
}

pub struct ModelRequest {
    pub call_id: u64,
    pub purpose: Purpose,
    pub target: ModelTarget,
    pub messages: Vec<Message>,
    pub output_limit: OutputLimit,
    pub temperature: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishReason {
    Stop,
    Length,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub enum EventKind {
    TextDelta(String),
    Finished {
        reason: FinishReason,
        usage: Option<Usage>,
    },
    Failed(Failure),
    Cancelled,
}

impl fmt::Debug for EventKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TextDelta(text) => f
                .debug_struct("TextDelta")
                .field("bytes", &text.len())
                .finish(),
            Self::Finished { reason, usage } => f
                .debug_struct("Finished")
                .field("reason", reason)
                .field("usage", usage)
                .finish(),
            Self::Failed(failure) => f.debug_tuple("Failed").field(failure).finish(),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEvent {
    pub call_id: u64,
    pub seq: u64,
    pub kind: EventKind,
}

#[derive(Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    pub first_text: Duration,
    pub idle: Duration,
    pub total: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            first_text: Duration::from_secs(30),
            idle: Duration::from_secs(15),
            total: Duration::from_secs(90),
        }
    }
}

#[derive(Default)]
pub struct Options {
    pub timeouts: Timeouts,
    /// When supplied, trust only these roots; TLS still verifies the server name and chain.
    pub root_ca_pem: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    InvalidApiBase,
    InvalidProviderId,
    InvalidTimeout,
    InvalidRootCertificate,
    ClientSetup,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidApiBase => "invalid_api_base",
            Self::InvalidProviderId => "invalid_provider_id",
            Self::InvalidTimeout => "invalid_timeout",
            Self::InvalidRootCertificate => "invalid_root_certificate",
            Self::ClientSetup => "client_setup",
        })
    }
}

impl Error for ConfigError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    DuplicateCallId,
    RuntimeRequired,
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DuplicateCallId => "duplicate_call_id",
            Self::RuntimeRequired => "runtime_required",
        })
    }
}

impl Error for StartError {}
