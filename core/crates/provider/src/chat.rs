use std::collections::{hash_map::Entry, HashMap};
use std::future::{poll_fn, Future};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_core::Stream;
use reqwest::header::{HeaderValue, ACCEPT, AUTHORIZATION, CONNECTION, CONTENT_TYPE};
use reqwest::{Certificate, Client, Response, StatusCode};
use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep_until, timeout, timeout_at, Instant};
use tokio_util::sync::CancellationToken;

use crate::failure::{http_failure, send_failure};
use crate::sse::{ChatStream, Decoder, Frame};
use crate::{
    ApiBase, ConfigError, ErrorCode, EventKind, Failure, FinishReason, Message, ModelEvent,
    ModelRequest, Options, OutputLimit, StartError, TimeoutStage, Timeouts, Usage,
};

const MAX_ERROR_BYTES: usize = 16 * 1024;
const ERROR_BODY_TIMEOUT: Duration = Duration::from_secs(1);
const TEXT_BUFFER: usize = 8;

#[derive(Clone)]
pub struct ChatCompletions {
    inner: Arc<Inner>,
}

struct Inner {
    provider_id: String,
    api_base: ApiBase,
    client: Client,
    read_credential: Box<dyn Fn() -> Option<String> + Send + Sync>,
    timeouts: Timeouts,
    active: Mutex<HashMap<u64, CancellationToken>>,
}

impl ChatCompletions {
    /// Binds a non-blocking local credential reader to one provider and normalized API base.
    pub fn new(
        provider_id: impl Into<String>,
        api_base: ApiBase,
        read_credential: impl Fn() -> Option<String> + Send + Sync + 'static,
        options: Options,
    ) -> Result<Self, ConfigError> {
        let provider_id = provider_id.into();
        if provider_id.trim().is_empty() {
            return Err(ConfigError::InvalidProviderId);
        }
        let timeouts = options.timeouts;
        if [
            timeouts.connect,
            timeouts.first_text,
            timeouts.idle,
            timeouts.total,
        ]
        .into_iter()
        .any(|value| value.is_zero() || value > Duration::from_secs(86_400))
        {
            return Err(ConfigError::InvalidTimeout);
        }
        let mut builder = Client::builder()
            .use_rustls_tls()
            .https_only(true)
            .no_proxy()
            .referer(false)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .http1_only()
            // Hyper can retry on a stale pooled connection independently of reqwest's policy.
            .pool_max_idle_per_host(0)
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .connect_timeout(timeouts.connect);
        if let Some(pem) = options.root_ca_pem {
            let roots = Certificate::from_pem_bundle(&pem)
                .map_err(|_| ConfigError::InvalidRootCertificate)?;
            if roots.is_empty() {
                return Err(ConfigError::InvalidRootCertificate);
            }
            builder = builder.tls_built_in_root_certs(false);
            for root in roots {
                builder = builder.add_root_certificate(root);
            }
        }
        let client = builder.build().map_err(|_| ConfigError::ClientSetup)?;
        Ok(Self {
            inner: Arc::new(Inner {
                provider_id,
                api_base,
                client,
                read_credential: Box::new(read_credential),
                timeouts,
                active: Mutex::default(),
            }),
        })
    }

    /// Starts one request on the current Tokio runtime. The caller assigns unique call IDs.
    pub fn stream_chat(&self, request: ModelRequest) -> Result<ModelStream, StartError> {
        let runtime = Handle::try_current().map_err(|_| StartError::RuntimeRequired)?;
        let started = Instant::now();
        let call_id = request.call_id;
        let cancel = CancellationToken::new();
        match self
            .inner
            .active
            .lock()
            .expect("active calls mutex")
            .entry(call_id)
        {
            Entry::Occupied(_) => return Err(StartError::DuplicateCallId),
            Entry::Vacant(entry) => {
                entry.insert(cancel.clone());
            }
        }
        let active = ActiveCall {
            inner: Some(self.inner.clone()),
            call_id,
        };
        let (send_text, text) = mpsc::channel(TEXT_BUFFER);
        let (settle, terminal) = oneshot::channel();
        let inner = self.inner.clone();
        let stop = cancel.clone();
        runtime.spawn(async move {
            let mut status = None;
            let mut outcome = tokio::select! {
                biased;
                _ = stop.cancelled() => EventKind::Cancelled,
                _ = sleep_until(started + inner.timeouts.total) =>
                    EventKind::Failed(Failure::timeout(TimeoutStage::Total, None)),
                result = inner.run(request, started, &mut status, &send_text) => match result {
                    Ok((reason, usage)) => EventKind::Finished { reason, usage },
                    Err(failure) => EventKind::Failed(failure),
                },
            };
            if let EventKind::Failed(failure) = &mut outcome {
                failure.http_status = status.map(|status: StatusCode| status.as_u16());
            }
            let _ = settle.send(active.settle(outcome));
        });
        Ok(ModelStream {
            call_id,
            seq: 0,
            cancel,
            text,
            terminal,
            done: false,
        })
    }

    /// Returns whether this stop won against an already-settled call or another stop.
    pub fn cancel(&self, call_id: u64) -> bool {
        let active = self.inner.active.lock().expect("active calls mutex");
        match active.get(&call_id) {
            Some(cancel) if !cancel.is_cancelled() => {
                cancel.cancel();
                true
            }
            _ => false,
        }
    }
}

struct ActiveCall {
    inner: Option<Arc<Inner>>,
    call_id: u64,
}

impl ActiveCall {
    fn take(&mut self) -> Option<CancellationToken> {
        self.inner
            .take()?
            .active
            .lock()
            .expect("active calls mutex")
            .remove(&self.call_id)
    }

    fn settle(mut self, outcome: EventKind) -> EventKind {
        // Removing the ID under the same lock as cancel is the terminal commit point.
        if self.take().expect("registered call").is_cancelled() {
            EventKind::Cancelled
        } else {
            outcome
        }
    }
}

impl Drop for ActiveCall {
    fn drop(&mut self) {
        self.take();
    }
}

/// A call's event stream. Dropping it cancels the underlying request.
#[must_use]
pub struct ModelStream {
    call_id: u64,
    seq: u64,
    cancel: CancellationToken,
    text: mpsc::Receiver<String>,
    terminal: oneshot::Receiver<EventKind>,
    done: bool,
}

impl ModelStream {
    pub async fn recv(&mut self) -> Option<ModelEvent> {
        poll_fn(|cx| Pin::new(&mut *self).poll_next(cx)).await
    }

    fn event(&mut self, kind: EventKind) -> ModelEvent {
        self.seq += 1;
        ModelEvent {
            call_id: self.call_id,
            seq: self.seq,
            kind,
        }
    }
}

impl Stream for ModelStream {
    type Item = ModelEvent;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.done {
            return Poll::Ready(None);
        }
        if !self.cancel.is_cancelled() {
            match self.text.poll_recv(cx) {
                Poll::Ready(Some(text)) if !self.cancel.is_cancelled() => {
                    return Poll::Ready(Some(self.event(EventKind::TextDelta(text))));
                }
                Poll::Pending if !self.cancel.is_cancelled() => return Poll::Pending,
                _ => {}
            }
        }
        match Pin::new(&mut self.terminal).poll(cx) {
            Poll::Ready(terminal) => {
                self.done = true;
                while self.text.try_recv().is_ok() {}
                Poll::Ready(terminal.ok().map(|kind| self.event(kind)))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl Drop for ModelStream {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[derive(Serialize)]
struct Payload<'a> {
    model: &'a str,
    messages: &'a [Message],
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_completion_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
}

impl Inner {
    async fn run(
        &self,
        request: ModelRequest,
        started: Instant,
        http_status: &mut Option<StatusCode>,
        output: &mpsc::Sender<String>,
    ) -> Result<(FinishReason, Option<Usage>), Failure> {
        if request.target.provider_id != self.provider_id
            || request.target.api_base != self.api_base
        {
            return Err(Failure::new(ErrorCode::NotConfigured, None));
        }
        let payload = payload(&request)?;
        let auth = authorization((self.read_credential)())
            .ok_or_else(|| Failure::new(ErrorCode::NotConfigured, None))?;
        let first_deadline = started + self.timeouts.first_text;
        if Instant::now() >= first_deadline {
            return Err(Failure::timeout(TimeoutStage::FirstText, None));
        }
        let send = self
            .client
            .post(self.api_base.chat_endpoint())
            .header(AUTHORIZATION, auth)
            .header(ACCEPT, "text/event-stream")
            .header(CONNECTION, "close")
            .json(&payload)
            .send();
        let mut response = timeout_at(first_deadline, send)
            .await
            .map_err(|_| Failure::timeout(TimeoutStage::FirstText, None))?
            .map_err(|err| send_failure(&err))?;
        let status = response.status();
        *http_status = Some(status);
        if !status.is_success() {
            return Err(read_http_failure(response).await);
        }
        let mut types = response.headers().get_all(CONTENT_TYPE).iter();
        let media_type = types
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<mime::Mime>().ok());
        if types.next().is_some()
            || media_type.is_none_or(|value| value.essence_str() != "text/event-stream")
        {
            return Err(Failure::new(ErrorCode::ProtocolError, Some(status)));
        }

        let mut idle_deadline = Instant::now() + self.timeouts.idle;
        let mut decoder = Decoder::default();
        let mut chat = ChatStream::default();
        let mut first_text = false;
        loop {
            let (deadline, stage) = if !first_text && first_deadline <= idle_deadline {
                (first_deadline, TimeoutStage::FirstText)
            } else {
                (idle_deadline, TimeoutStage::Idle)
            };
            if Instant::now() >= deadline {
                return Err(Failure::timeout(stage, Some(status)));
            }
            let bytes = timeout_at(deadline, response.chunk())
                .await
                .map_err(|_| Failure::timeout(stage, Some(status)))?
                .ok()
                .flatten()
                .ok_or_else(|| Failure::new(ErrorCode::StreamInterrupted, Some(status)))?;
            if bytes.is_empty() {
                continue;
            }
            idle_deadline = Instant::now() + self.timeouts.idle;
            let mut remaining = bytes.as_ref();
            while !remaining.is_empty() {
                if !first_text && Instant::now() >= first_deadline {
                    return Err(Failure::timeout(TimeoutStage::FirstText, Some(status)));
                }
                let Some(payload) = decoder
                    .next_payload(&mut remaining)
                    .map_err(|code| Failure::new(code, Some(status)))?
                else {
                    continue;
                };
                match chat
                    .push(&payload)
                    .map_err(|code| Failure::new(code, Some(status)))?
                {
                    Frame::More => {}
                    Frame::Text(text) => {
                        first_text |= !text.trim().is_empty();
                        let send = output.send(text);
                        let sent = if first_text {
                            send.await
                        } else {
                            timeout_at(first_deadline, send).await.map_err(|_| {
                                Failure::timeout(TimeoutStage::FirstText, Some(status))
                            })?
                        };
                        sent.map_err(|_| Failure::new(ErrorCode::StreamInterrupted, Some(status)))?;
                    }
                    Frame::Done(reason, usage) => return Ok((reason, usage)),
                }
            }
        }
    }
}

fn payload(request: &ModelRequest) -> Result<Payload<'_>, Failure> {
    if request.target.model_id.trim().is_empty() || request.messages.is_empty() {
        return Err(Failure::new(ErrorCode::InvalidRequest, None));
    }
    let (max_completion_tokens, max_tokens) = match request.output_limit {
        OutputLimit::MaxCompletionTokens(value) => (Some(value.get()), None),
        OutputLimit::MaxTokens(value) => (None, Some(value.get())),
    };
    let temperature = request
        .temperature
        .filter(|_| request.target.supports_temperature);
    if temperature.is_some_and(|value| !value.is_finite()) {
        return Err(Failure::new(ErrorCode::InvalidRequest, None));
    }
    Ok(Payload {
        model: &request.target.model_id,
        messages: &request.messages,
        stream: true,
        max_completion_tokens,
        max_tokens,
        temperature,
    })
}

fn authorization(key: Option<String>) -> Option<HeaderValue> {
    let key = key?;
    let token = key.trim_end_matches('=');
    if token.is_empty()
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/".contains(&byte))
    {
        return None;
    }
    let mut header = HeaderValue::try_from(format!("Bearer {key}")).ok()?;
    header.set_sensitive(true);
    Some(header)
}

async fn read_http_failure(mut response: Response) -> Failure {
    let status = response.status();
    let body = if status.is_client_error() && status != StatusCode::UNAUTHORIZED {
        timeout(ERROR_BODY_TIMEOUT, read_error_body(&mut response))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    http_failure(
        status,
        response.headers(),
        body.as_deref().unwrap_or_default(),
    )
}

async fn read_error_body(response: &mut Response) -> Option<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|size| size > MAX_ERROR_BYTES as u64)
    {
        return None;
    }
    let mut body = Vec::new();
    while let Some(bytes) = response.chunk().await.ok()? {
        if bytes.len() > MAX_ERROR_BYTES - body.len() {
            return None;
        }
        body.extend_from_slice(&bytes);
    }
    Some(body)
}
