use std::env;
use std::fs;
use std::num::NonZeroU32;
use std::process::ExitCode;

use anima_provider::{
    ApiBase, ChatCompletions, EventKind, FinishReason, Message, ModelRequest, ModelTarget, Options,
    OutputLimit, Purpose, Role,
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(code) => code,
        Err(code) => {
            eprintln!("status=failed code={code}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<ExitCode, &'static str> {
    if env::var("ANIMA_VERIFY").as_deref() != Ok("1") {
        eprintln!("status=not_started opt_in=ANIMA_VERIFY=1");
        return Ok(ExitCode::FAILURE);
    }
    let api_base =
        ApiBase::parse(&env::var("ANIMA_VERIFY_API_BASE").map_err(|_| "missing_api_base")?)
            .map_err(|_| "invalid_api_base")?;
    let model_id = env::var("ANIMA_VERIFY_MODEL").map_err(|_| "missing_model")?;
    let limit = NonZeroU32::new(64).unwrap();
    let output_limit = match env::var("ANIMA_VERIFY_OUTPUT_FIELD").as_deref() {
        Ok("max_completion_tokens") => OutputLimit::MaxCompletionTokens(limit),
        Ok("max_tokens") => OutputLimit::MaxTokens(limit),
        _ => return Err("invalid_output_field"),
    };
    let root_ca_pem = env::var_os("ANIMA_VERIFY_CA_PEM")
        .map(fs::read)
        .transpose()
        .map_err(|_| "root_ca_unreadable")?;
    let provider = ChatCompletions::new(
        "verification",
        api_base.clone(),
        || env::var("ANIMA_VERIFY_API_KEY").ok(),
        Options {
            root_ca_pem,
            ..Options::default()
        },
    )
    .map_err(|_| "client_setup")?;
    let request = ModelRequest {
        call_id: 1,
        purpose: Purpose::Verification,
        target: ModelTarget {
            provider_id: "verification".to_owned(),
            api_base,
            model_id,
            supports_temperature: false,
        },
        messages: vec![Message {
            role: Role::User,
            content: "只输出 OK。".to_owned(),
        }],
        output_limit,
        temperature: None,
    };
    eprintln!(
        "status=starting protocol=openai_chat_completions synthetic=true possible_charge=true"
    );
    let mut stream = provider
        .stream_chat(request)
        .map_err(|_| "call_not_started")?;
    while let Some(event) = stream.recv().await {
        let usage_state = |usage: Option<_>| {
            if usage.is_some() {
                "reported"
            } else {
                "unknown"
            }
        };
        match event.kind {
            EventKind::TextDelta(_) => {}
            EventKind::Finished {
                reason: FinishReason::Stop,
                usage,
            } => {
                println!("status=ok finish=stop usage={}", usage_state(usage));
                return Ok(ExitCode::SUCCESS);
            }
            EventKind::Finished {
                reason: FinishReason::Length,
                usage,
            } => {
                println!(
                    "status=truncated finish=length usage={}",
                    usage_state(usage)
                );
                return Ok(ExitCode::FAILURE);
            }
            EventKind::Failed(failure) => {
                eprintln!(
                    "status=failed code={} http_status={:?} timeout_stage={:?} retry_after_seconds={:?}",
                    failure.code.as_str(),
                    failure.http_status,
                    failure.timeout_stage,
                    failure.retry_after.map(|value| value.as_secs())
                );
                return Ok(ExitCode::FAILURE);
            }
            EventKind::Cancelled => return Err("cancelled"),
        }
    }
    Err("no_terminal_event")
}
