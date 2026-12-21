use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rquickjs::{CatchResultExt, CaughtError, Context, Error, Function, Runtime};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const RENDERER: &str = include_str!("../../../../tools/builtin/dist/render_todos.js");
const JS_HEAP_BYTES: usize = 512 * 1024;
const JS_TIME: Duration = Duration::from_millis(150);
const MAX_RESULT_BYTES: usize = 8 * 1024;
const SCHEMA_VERSION: u8 = 1;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    version: u8,
    todos: Vec<Todo>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Todo {
    text: String,
    done: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    version: u8,
    markdown: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsError {
    InvalidInput,
    InvalidOutput,
    Runtime,
    Timeout,
    MemoryLimit,
}

impl JsError {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::InvalidOutput => "invalid_output",
            Self::Runtime => "js_runtime_error",
            Self::Timeout => "js_timeout",
            Self::MemoryLimit => "js_memory_limit",
        }
    }
}

pub fn render_todos(input_json: &str) -> Result<String, JsError> {
    if input_json.len() > 4096 {
        return Err(JsError::InvalidInput);
    }
    let input: Input = serde_json::from_str(input_json).map_err(|_| JsError::InvalidInput)?;
    if input.version != SCHEMA_VERSION
        || input.todos.len() > 16
        || input.todos.iter().any(|todo| {
            todo.text.trim().is_empty()
                || todo.text.chars().count() > 120
                || todo.text.chars().any(char::is_control)
                || todo.text.contains(['\u{2028}', '\u{2029}'])
        })
    {
        return Err(JsError::InvalidInput);
    }
    let normalized = serde_json::to_string(&input).map_err(|_| JsError::InvalidInput)?;
    let result = execute(RENDERER, Some(&normalized))?;
    if result.len() > MAX_RESULT_BYTES {
        return Err(JsError::InvalidOutput);
    }
    let output: Output = serde_json::from_str(&result).map_err(|_| JsError::InvalidOutput)?;
    if output.version != SCHEMA_VERSION || output.markdown.len() > MAX_RESULT_BYTES {
        return Err(JsError::InvalidOutput);
    }
    Ok(output.markdown)
}

#[cfg(debug_assertions)]
pub fn timeout_fixture() -> Result<(), JsError> {
    execute("while (true) {}", None).map(|_| ())
}

#[cfg(debug_assertions)]
pub fn memory_fixture() -> Result<(), JsError> {
    execute("new ArrayBuffer(4 * 1024 * 1024)", None).map(|_| ())
}

fn execute(source: &str, input: Option<&str>) -> Result<String, JsError> {
    let runtime = Runtime::new().map_err(|_| JsError::Runtime)?;
    runtime.set_memory_limit(JS_HEAP_BYTES);
    let interrupted = Arc::new(AtomicBool::new(false));
    let interrupt_flag = Arc::clone(&interrupted);
    let deadline = Instant::now() + JS_TIME;
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let expired = Instant::now() >= deadline;
        if expired {
            interrupt_flag.store(true, Ordering::Relaxed);
        }
        expired
    })));
    let context = Context::full(&runtime).map_err(|_| JsError::Runtime)?;
    context.with(|ctx| {
        let classify = |error| match error {
            _ if interrupted.load(Ordering::Relaxed) => JsError::Timeout,
            CaughtError::Error(Error::Allocation) => JsError::MemoryLimit,
            CaughtError::Exception(exception)
                if exception.message().as_deref() == Some("out of memory") =>
            {
                JsError::MemoryLimit
            }
            _ => JsError::Runtime,
        };
        ctx.eval::<(), _>(source).catch(&ctx).map_err(&classify)?;
        if let Some(json) = input {
            let render: Function = ctx
                .globals()
                .get("renderTodos")
                .catch(&ctx)
                .map_err(&classify)?;
            return render.call((json,)).catch(&ctx).map_err(classify);
        }
        Ok(String::new())
    })
}

pub struct FtsResult {
    pub sqlite_version: String,
    pub expected: Vec<String>,
    pub matched: Vec<String>,
}

pub fn check_fts5() -> rusqlite::Result<FtsResult> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("CREATE VIRTUAL TABLE sample USING fts5(source UNINDEXED, terms)")?;
    for (source, terms) in [
        ("窗台薄荷", "窗 台 薄 荷 窗台 台薄 薄荷"),
        ("阳台薄荷", "阳 台 薄 荷 阳台 台薄 薄荷"),
        ("窗台风铃", "窗 台 风 铃 窗台 台风 风铃"),
    ] {
        db.execute("INSERT INTO sample VALUES (?1, ?2)", (source, terms))?;
    }
    let mut query = db.prepare("SELECT source FROM sample WHERE terms MATCH ?1 ORDER BY source")?;
    let matched = query
        .query_map(["\"窗台\" AND \"薄荷\""], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(FtsResult {
        sqlite_version: rusqlite::version().into(),
        expected: vec!["窗台薄荷".into()],
        matched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_sqlite_fts5_matches_the_expected_chinese_source() {
        let result = check_fts5().unwrap();
        assert_eq!(result.matched, result.expected);
        assert!(!result.sqlite_version.is_empty());
    }

    #[test]
    fn tool_renders_versioned_input_and_validates_the_boundary() {
        let input = r#"{"version":1,"todos":[{"text":"准备议程","done":false},{"text":"确认时间","done":true}]}"#;
        assert_eq!(
            render_todos(input),
            Ok("- [ ] 准备议程\n- [x] 确认时间\n".into())
        );
        assert_eq!(
            render_todos(r#"{"version":1,"todos":[]}"#),
            Ok(String::new())
        );
        for invalid in [
            r#"{"version":2,"todos":[]}"#,
            r#"{"version":1,"todos":[],"script":"anything"}"#,
            r#"{"version":1,"todos":[{"text":"one\ntwo","done":false}]}"#,
            r#"{"version":1,"todos":[{"text":"  ","done":true}]}"#,
        ] {
            assert_eq!(render_todos(invalid), Err(JsError::InvalidInput));
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    fn tool_remains_available_after_timeout_and_memory_exhaustion() {
        assert_eq!(timeout_fixture(), Err(JsError::Timeout));
        assert_eq!(memory_fixture(), Err(JsError::MemoryLimit));
        assert!(render_todos(r#"{"version":1,"todos":[]}"#).is_ok());
    }
}
