use std::env;
use std::fs;
use std::process::ExitCode;

use anima_provider::{
    verify_chat_completions, FinishReason, Options, VerificationOutcome, VerificationOutputField,
};
use tokio_util::sync::CancellationToken;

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
    let api_base = env::var("ANIMA_VERIFY_API_BASE").map_err(|_| "missing_api_base")?;
    let model_id = env::var("ANIMA_VERIFY_MODEL").map_err(|_| "missing_model")?;
    let output_field = match env::var("ANIMA_VERIFY_OUTPUT_FIELD").as_deref() {
        Ok("max_completion_tokens") => VerificationOutputField::MaxCompletionTokens,
        Ok("max_tokens") => VerificationOutputField::MaxTokens,
        _ => return Err("invalid_output_field"),
    };
    let root_ca_pem = env::var_os("ANIMA_VERIFY_CA_PEM")
        .map(fs::read)
        .transpose()
        .map_err(|_| "root_ca_unreadable")?;
    let api_key = env::var("ANIMA_VERIFY_API_KEY").unwrap_or_default();
    eprintln!(
        "status=starting protocol=openai_chat_completions synthetic=true possible_charge=true"
    );
    let outcome = verify_chat_completions(
        &api_base,
        model_id,
        api_key,
        output_field,
        Options {
            root_ca_pem,
            ..Options::default()
        },
        CancellationToken::new(),
    )
    .await
    .map_err(|error| error.as_str())?;
    match outcome {
        VerificationOutcome::Finished { reason, usage } => {
            let (status, finish, code) = match reason {
                FinishReason::Stop => ("ok", "stop", ExitCode::SUCCESS),
                FinishReason::Length => ("truncated", "length", ExitCode::FAILURE),
            };
            let usage = if usage.is_some() {
                "reported"
            } else {
                "unknown"
            };
            println!("status={status} finish={finish} usage={usage}");
            Ok(code)
        }
        VerificationOutcome::Failed(failure) => {
            eprintln!(
                "status=failed code={} http_status={:?} timeout_stage={:?} retry_after_seconds={:?}",
                failure.code.as_str(),
                failure.http_status,
                failure.timeout_stage,
                failure.retry_after.map(|value| value.as_secs())
            );
            Ok(ExitCode::FAILURE)
        }
        VerificationOutcome::Cancelled => Err("cancelled"),
    }
}
