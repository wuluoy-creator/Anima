use std::sync::LazyLock;
use std::thread;

use anima_core::fake_reply::{FakeReplies, Phase, UpdateKind};
use anima_core::probes;
use anima_provider::{
    verify_chat_completions, FinishReason, Options, TimeoutStage, VerificationOutcome,
    VerificationOutputField,
};
use flutter_rust_bridge::frb;
use tokio_util::sync::CancellationToken;

use crate::frb_generated::StreamSink;

pub mod companion;

static REPLIES: LazyLock<FakeReplies> = LazyLock::new(FakeReplies::default);

pub enum ReplyPhase {
    Running,
    Completed,
    Stopped,
}

pub enum ReplyUpdateKind {
    Snapshot,
    Delta,
    Terminal,
}

pub struct ReplyUpdate {
    pub run_id: u32,
    pub seq: u32,
    pub phase: ReplyPhase,
    pub kind: ReplyUpdateKind,
    pub text: String,
}

pub struct FtsCheck {
    pub sqlite_version: String,
    pub expected: Vec<String>,
    pub matched: Vec<String>,
}

pub enum JsCase {
    Sample,
    Timeout,
    Memory,
}

pub struct JsCheck {
    pub markdown: Option<String>,
    pub failure_code: Option<String>,
}

pub enum ModelOutputField {
    MaxCompletionTokens,
    MaxTokens,
}

pub enum ModelCheckStatus {
    Completed,
    Truncated,
    Failed,
    Cancelled,
}

pub struct ModelCheck {
    pub status: ModelCheckStatus,
    pub failure_code: Option<String>,
    pub http_status: Option<u16>,
    pub timeout_stage: Option<String>,
    pub usage_reported: bool,
}

#[frb(opaque)]
pub struct ModelVerification {
    cancellation: CancellationToken,
}

#[frb(sync)]
pub fn create_model_verification() -> ModelVerification {
    ModelVerification {
        cancellation: CancellationToken::new(),
    }
}

impl ModelVerification {
    #[frb(sync)]
    pub fn cancel(&self) {
        self.cancellation.cancel();
    }

    pub async fn verify(
        &self,
        api_base: String,
        model_id: String,
        api_key: String,
        output_field: ModelOutputField,
    ) -> ModelCheck {
        let output_field = match output_field {
            ModelOutputField::MaxCompletionTokens => VerificationOutputField::MaxCompletionTokens,
            ModelOutputField::MaxTokens => VerificationOutputField::MaxTokens,
        };
        let mut check = ModelCheck {
            status: ModelCheckStatus::Failed,
            failure_code: None,
            http_status: None,
            timeout_stage: None,
            usage_reported: false,
        };
        match verify_chat_completions(
            &api_base,
            model_id,
            api_key,
            output_field,
            Options::default(),
            self.cancellation.clone(),
        )
        .await
        {
            Ok(VerificationOutcome::Finished { reason, usage }) => {
                check.status = match reason {
                    FinishReason::Stop => ModelCheckStatus::Completed,
                    FinishReason::Length => ModelCheckStatus::Truncated,
                };
                check.usage_reported = usage.is_some();
            }
            Ok(VerificationOutcome::Failed(failure)) => {
                check.failure_code = Some(failure.code.as_str().into());
                check.http_status = failure.http_status;
                check.timeout_stage = failure.timeout_stage.map(|stage| {
                    match stage {
                        TimeoutStage::Connect => "connect",
                        TimeoutStage::FirstText => "first_text",
                        TimeoutStage::Idle => "idle",
                        TimeoutStage::Total => "total",
                    }
                    .into()
                });
            }
            Ok(VerificationOutcome::Cancelled) => check.status = ModelCheckStatus::Cancelled,
            Err(error) => check.failure_code = Some(error.as_str().into()),
        }
        check
    }
}

pub fn current_fake_run_id() -> Option<u32> {
    REPLIES.current_run_id()
}

pub fn start_fake_reply() -> Option<u32> {
    let id = REPLIES.start()?;
    thread::spawn(move || REPLIES.play(id));
    Some(id)
}

pub fn stop_fake_reply(run_id: u32) -> bool {
    REPLIES.stop(run_id)
}

pub fn watch_fake_reply(run_id: u32, sink: StreamSink<ReplyUpdate>) {
    REPLIES.watch(run_id, move |update| {
        sink.add(ReplyUpdate {
            run_id: update.run_id,
            seq: update.seq,
            phase: match update.phase {
                Phase::Running => ReplyPhase::Running,
                Phase::Completed => ReplyPhase::Completed,
                Phase::Stopped => ReplyPhase::Stopped,
            },
            kind: match update.kind {
                UpdateKind::Snapshot => ReplyUpdateKind::Snapshot,
                UpdateKind::Delta => ReplyUpdateKind::Delta,
                UpdateKind::Terminal => ReplyUpdateKind::Terminal,
            },
            text: update.text,
        })
        .is_ok()
    });
}

pub fn check_fts5() -> Option<FtsCheck> {
    probes::check_fts5().ok().map(|result| FtsCheck {
        sqlite_version: result.sqlite_version,
        expected: result.expected,
        matched: result.matched,
    })
}

pub fn check_js(test_case: JsCase) -> JsCheck {
    const SAMPLE: &str = r#"{"version":1,"todos":[{"text":"准备议程","done":false},{"text":"确认时间","done":true}]}"#;
    let result = match test_case {
        JsCase::Sample => probes::render_todos(SAMPLE).map(Some),
        JsCase::Timeout => check_limit(true),
        JsCase::Memory => check_limit(false),
    };
    match result {
        Ok(markdown) => JsCheck {
            markdown,
            failure_code: None,
        },
        Err(code) => JsCheck {
            markdown: None,
            failure_code: Some(code.code().into()),
        },
    }
}

#[cfg(debug_assertions)]
fn check_limit(timeout: bool) -> Result<Option<String>, probes::JsError> {
    if timeout {
        probes::timeout_fixture()?;
    } else {
        probes::memory_fixture()?;
    }
    Ok(None)
}

#[cfg(not(debug_assertions))]
fn check_limit(_: bool) -> Result<Option<String>, probes::JsError> {
    Ok(None)
}

pub fn native_page_size() -> Option<u32> {
    #[cfg(target_os = "android")]
    {
        // sysconf takes only a numeric selector and does not access caller-owned memory.
        unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.try_into().ok()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}
