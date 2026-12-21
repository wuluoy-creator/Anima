use std::sync::LazyLock;
use std::thread;

use anima_core::fake_reply::{FakeReplies, Phase, UpdateKind};
use anima_core::probes;

use crate::frb_generated::StreamSink;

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
