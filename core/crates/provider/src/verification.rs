use std::error::Error;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Mutex;

use tokio_util::sync::CancellationToken;

use crate::{
    ApiBase, ChatCompletions, EventKind, Failure, FinishReason, Message, ModelRequest, ModelTarget,
    Options, OutputLimit, Purpose, Role, Usage,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationOutputField {
    MaxCompletionTokens,
    MaxTokens,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationOutcome {
    Finished {
        reason: FinishReason,
        usage: Option<Usage>,
    },
    Failed(Failure),
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationError {
    InvalidApiBase,
    InvalidModelId,
    ClientSetup,
    CallNotStarted,
    NoTerminal,
}

impl VerificationError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidApiBase => "invalid_api_base",
            Self::InvalidModelId => "invalid_model_id",
            Self::ClientSetup => "client_setup",
            Self::CallNotStarted => "call_not_started",
            Self::NoTerminal => "no_terminal_event",
        }
    }
}

impl fmt::Display for VerificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Error for VerificationError {}

/// Runs one synthetic check. Cancellation stops the local request but may not prevent upstream charges.
pub async fn verify_chat_completions(
    api_base: &str,
    model_id: String,
    api_key: String,
    output_field: VerificationOutputField,
    options: Options,
    cancellation: CancellationToken,
) -> Result<VerificationOutcome, VerificationError> {
    const PROVIDER_ID: &str = "verification";

    if cancellation.is_cancelled() {
        return Ok(VerificationOutcome::Cancelled);
    }
    let api_base = ApiBase::parse(api_base).map_err(|_| VerificationError::InvalidApiBase)?;
    if model_id.trim().is_empty() {
        return Err(VerificationError::InvalidModelId);
    }
    let api_key = Mutex::new(Some(api_key));
    let provider = ChatCompletions::new(
        PROVIDER_ID,
        api_base.clone(),
        move || {
            api_key
                .lock()
                .expect("verification credential mutex")
                .take()
        },
        options,
    )
    .map_err(|_| VerificationError::ClientSetup)?;
    let limit = NonZeroU32::new(64).unwrap();
    let request = ModelRequest {
        call_id: 1,
        purpose: Purpose::Verification,
        target: ModelTarget {
            provider_id: PROVIDER_ID.to_owned(),
            api_base,
            model_id,
            supports_temperature: false,
        },
        messages: vec![Message {
            role: Role::User,
            content: "只输出 OK。".to_owned(),
        }],
        output_limit: match output_field {
            VerificationOutputField::MaxCompletionTokens => OutputLimit::MaxCompletionTokens(limit),
            VerificationOutputField::MaxTokens => OutputLimit::MaxTokens(limit),
        },
        temperature: None,
    };
    if cancellation.is_cancelled() {
        return Ok(VerificationOutcome::Cancelled);
    }
    let mut stream = provider
        .stream_chat(request)
        .map_err(|_| VerificationError::CallNotStarted)?;
    loop {
        let event = tokio::select! {
            biased;
            _ = cancellation.cancelled() => {
                drop(stream);
                return Ok(VerificationOutcome::Cancelled);
            }
            event = stream.recv() => event.ok_or(VerificationError::NoTerminal)?,
        };
        let outcome = match event.kind {
            EventKind::TextDelta(_) => continue,
            EventKind::Finished { reason, usage } => {
                VerificationOutcome::Finished { reason, usage }
            }
            EventKind::Failed(failure) => VerificationOutcome::Failed(failure),
            EventKind::Cancelled => VerificationOutcome::Cancelled,
        };
        return Ok(outcome);
    }
}
