use std::io::ErrorKind;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anima_provider::{
    verify_chat_completions, ApiBase, ChatCompletions, ErrorCode, EventKind, Failure, FinishReason,
    Message, ModelEvent, ModelRequest, ModelStream, ModelTarget, Options, OutputLimit, Purpose,
    Role, StartError, TimeoutStage, Timeouts, Usage, VerificationError, VerificationOutcome,
    VerificationOutputField,
};
use rcgen::{BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair};
use rustls::pki_types::PrivatePkcs8KeyDer;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};
use tokio_rustls::{server::TlsStream, TlsAcceptor};
use tokio_util::sync::CancellationToken;

const KEY: &str = "synthetic-bearer-marker";
const INPUT: &str = "合成输入标记";
const VERIFY_MODEL: &str = "Synthetic/Case-Sensitive-Model";
const PRIVATE_BODY: &str = "synthetic-response-marker";
const GUARD: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_millis(70);
const TEXT: &str = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"你好\"}}]}\n\n";
const ROLE_ONLY: &str =
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\"}}]}\n\n";
const STOP: &str = "data: {\"choices\":[{\"index\":0,\"finish_reason\":\"stop\"}]}\n\n";
const DONE: &str = "data: [DONE]\n\n";

struct LocalTls {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    root_ca_pem: Vec<u8>,
    root: String,
}

struct Request {
    line: String,
    headers: Vec<(String, String)>,
    body: Value,
}

impl Request {
    fn header_values(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

impl LocalTls {
    async fn bind() -> Self {
        Self::bind_with_name("127.0.0.1").await
    }

    async fn bind_with_name(name: &str) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let root = format!(
            "https://{}/gateway/anima/v1",
            listener.local_addr().unwrap()
        );
        let mut ca = CertificateParams::default();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca.distinguished_name
            .push(rcgen::DnType::CommonName, "Anima synthetic test root");
        let ca_key = KeyPair::generate().unwrap();
        let ca = ca.self_signed(&ca_key).unwrap();
        let mut leaf = CertificateParams::new(vec![name.to_owned()]).unwrap();
        leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let leaf_key = KeyPair::generate().unwrap();
        let leaf = leaf.signed_by(&leaf_key, &ca, &ca_key).unwrap();
        // Use the same ring backend as reqwest for this loopback-only fixture.
        #[allow(deprecated)]
        let crypto = rustls::crypto::ring::default_provider();
        let server = rustls::ServerConfig::builder_with_provider(Arc::new(crypto))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                PrivatePkcs8KeyDer::from(leaf_key.serialize_der()).into(),
            )
            .unwrap();
        Self {
            listener,
            acceptor: TlsAcceptor::from(Arc::new(server)),
            root_ca_pem: ca.pem().into_bytes(),
            root,
        }
    }

    fn base(&self) -> ApiBase {
        ApiBase::parse(&self.root).unwrap()
    }

    fn options(&self) -> Options {
        Options {
            root_ca_pem: Some(self.root_ca_pem.clone()),
            ..Options::default()
        }
    }

    fn provider(&self, timeouts: Timeouts) -> ChatCompletions {
        ChatCompletions::new(
            "local",
            self.base(),
            || Some(KEY.to_owned()),
            Options {
                timeouts,
                ..self.options()
            },
        )
        .unwrap()
    }

    async fn accept(&self) -> (TlsStream<TcpStream>, Request) {
        timeout(GUARD, async {
            let (tcp, _) = self.listener.accept().await.unwrap();
            tcp.set_nodelay(true).unwrap();
            let tls = self.acceptor.accept(tcp).await.unwrap();
            let mut reader = BufReader::new(tls);
            let mut headers = Vec::new();
            let request_line = read_line(&mut reader).await;
            loop {
                let line = read_line(&mut reader).await;
                if line.is_empty() {
                    break;
                }
                let (name, value) = line.split_once(':').expect("valid request header");
                headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
            }
            let len = headers
                .iter()
                .find(|(name, _)| name == "content-length")
                .expect("request content length")
                .1
                .parse::<usize>()
                .unwrap();
            assert!(len <= 4096);
            let mut body = vec![0; len];
            reader.read_exact(&mut body).await.unwrap();
            (
                reader.into_inner(),
                Request {
                    line: request_line,
                    headers,
                    body: serde_json::from_slice(&body).expect("valid request JSON"),
                },
            )
        })
        .await
        .expect("client must connect and send once")
    }

    async fn assert_quiet(&self) {
        assert!(
            timeout(QUIET, self.listener.accept()).await.is_err(),
            "unexpected connection"
        );
    }
}

async fn read_line(reader: &mut BufReader<TlsStream<TcpStream>>) -> String {
    use tokio::io::AsyncBufReadExt;
    let mut line = String::new();
    assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
    line.truncate(
        line.strip_suffix("\r\n")
            .expect("HTTP line terminator")
            .len(),
    );
    line
}

fn request(base: ApiBase, call_id: u64) -> ModelRequest {
    ModelRequest {
        call_id,
        purpose: Purpose::Verification,
        target: ModelTarget {
            provider_id: "local".to_owned(),
            api_base: base,
            model_id: "Case-Sensitive/Model".to_owned(),
            supports_temperature: false,
        },
        messages: vec![Message {
            role: Role::User,
            content: INPUT.to_owned(),
        }],
        output_limit: OutputLimit::MaxCompletionTokens(NonZeroU32::new(64).unwrap()),
        temperature: Some(0.5),
    }
}

async fn serve_bytes(
    local: &LocalTls,
    status: &str,
    media_type: &str,
    extra_headers: &str,
    body: &[u8],
) -> Request {
    let (mut tls, incoming) = local.accept().await;
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {media_type}\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n",
        body.len()
    );
    tls.write_all(head.as_bytes()).await.unwrap();
    tls.write_all(body).await.unwrap();
    tls.shutdown().await.unwrap();
    incoming
}

async fn sse_head(tls: &mut TlsStream<TcpStream>) {
    tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
}

async fn chunk(tls: &mut TlsStream<TcpStream>, body: &[u8]) -> std::io::Result<()> {
    let mut wire = format!("{:x}\r\n", body.len()).into_bytes();
    wire.extend_from_slice(body);
    wire.extend_from_slice(b"\r\n");
    tls.write_all(&wire).await?;
    tls.flush().await
}

async fn assert_connection_closed(tls: &mut TlsStream<TcpStream>) {
    let read = timeout(GUARD, tls.read(&mut [0]))
        .await
        .expect("client closed promptly");
    match read {
        Ok(0) => {}
        Err(err)
            if matches!(
                err.kind(),
                ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset
            ) => {}
        _ => panic!("the client left the TLS stream open or sent more data"),
    }
}

async fn collect(mut stream: ModelStream, call_id: u64) -> Vec<EventKind> {
    timeout(GUARD, async {
        let mut kinds = Vec::new();
        while let Some(event) = stream.recv().await {
            assert_eq!(event.call_id, call_id);
            assert_eq!(event.seq, kinds.len() as u64 + 1);
            kinds.push(event.kind);
        }
        assert!(kinds.split_last().is_some_and(|(terminal, prefix)| {
            !matches!(terminal, EventKind::TextDelta(_))
                && prefix
                    .iter()
                    .all(|kind| matches!(kind, EventKind::TextDelta(_)))
        }));
        kinds
    })
    .await
    .expect("call must settle")
}

fn only_failure(events: &[EventKind]) -> Failure {
    match events {
        [EventKind::Failed(failure)] => *failure,
        _ => panic!("expected a single failure, got {events:?}"),
    }
}

#[tokio::test]
async fn posts_the_exact_request_to_the_prefixed_path() {
    let local = LocalTls::bind().await;
    let provider = local.provider(Timeouts::default());
    for (call_id, trailing_slash) in [(1, ""), (2, "/")] {
        let base = ApiBase::parse(&format!("{}{trailing_slash}", local.root)).unwrap();
        let mut req = request(base, call_id);
        req.messages.insert(
            0,
            Message {
                role: Role::System,
                content: "s".to_owned(),
            },
        );
        req.messages.push(Message {
            role: Role::Assistant,
            content: "a".to_owned(),
        });
        let mut expected = json!({
            "model": "Case-Sensitive/Model",
            "messages": [
                {"role": "system", "content": "s"},
                {"role": "user", "content": INPUT},
                {"role": "assistant", "content": "a"}
            ],
            "stream": true,
            "max_completion_tokens": 64
        });
        if call_id == 2 {
            req.output_limit = OutputLimit::MaxTokens(NonZeroU32::new(32).unwrap());
            req.target.supports_temperature = true;
            expected
                .as_object_mut()
                .unwrap()
                .remove("max_completion_tokens");
            expected["max_tokens"] = json!(32);
            expected["temperature"] = json!(0.5);
        }
        let stream = provider.stream_chat(req).unwrap();
        let sse = [TEXT, STOP, DONE].concat();
        let (incoming, events) = tokio::join!(
            serve_bytes(
                &local,
                "200 OK",
                "Text/Event-Stream; charset=UTF-8",
                "",
                sse.as_bytes()
            ),
            collect(stream, call_id),
        );
        assert_eq!(
            incoming.line,
            "POST /gateway/anima/v1/chat/completions HTTP/1.1"
        );
        let auth = incoming.header_values("authorization");
        assert!(
            auth.len() == 1 && auth[0] == format!("Bearer {KEY}"),
            "one synthetic Bearer header"
        );
        assert!(incoming.header_values("cookie").is_empty());
        assert_eq!(incoming.header_values("accept"), ["text/event-stream"]);
        assert_eq!(incoming.header_values("content-type"), ["application/json"]);
        assert!(incoming.body == expected, "exact synthetic request fields");
        assert_eq!(
            events,
            [
                EventKind::TextDelta("你好".to_owned()),
                EventKind::Finished {
                    reason: FinishReason::Stop,
                    usage: None
                }
            ],
        );
    }
    local.assert_quiet().await;
}

#[tokio::test]
async fn verification_posts_only_the_synthetic_request_and_returns_no_text() {
    let local = LocalTls::bind().await;
    let delta = json!({"choices": [{"index": 0, "delta": {"content": PRIVATE_BODY}}]});
    let usage = json!({
        "choices": [],
        "usage": {"prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7}
    });
    let deltas = format!("data: {delta}\n\n").repeat(10);
    let sse = format!("{deltas}{STOP}data: {usage}\n\n{DONE}");
    let root = format!("{}/", local.root);
    for (output_field, field_name) in [
        (
            VerificationOutputField::MaxCompletionTokens,
            "max_completion_tokens",
        ),
        (VerificationOutputField::MaxTokens, "max_tokens"),
    ] {
        let verify = verify_chat_completions(
            &root,
            VERIFY_MODEL.to_owned(),
            KEY.to_owned(),
            output_field,
            local.options(),
            CancellationToken::new(),
        );
        let (incoming, outcome) = tokio::join!(
            serve_bytes(&local, "200 OK", "text/event-stream", "", sse.as_bytes()),
            timeout(GUARD, verify),
        );
        assert_eq!(
            incoming.line,
            "POST /gateway/anima/v1/chat/completions HTTP/1.1"
        );
        let auth = incoming.header_values("authorization");
        assert!(
            auth.len() == 1 && auth[0] == format!("Bearer {KEY}"),
            "one synthetic Bearer header"
        );
        assert_eq!(incoming.header_values("accept"), ["text/event-stream"]);
        assert_eq!(incoming.header_values("content-type"), ["application/json"]);
        let expected = json!({
            "model": VERIFY_MODEL,
            "stream": true,
            "messages": [{"role": "user", "content": "只输出 OK。"}],
            (field_name): 64
        });
        assert!(
            incoming.body == expected,
            "exact synthetic verification payload"
        );
        let outcome = outcome.unwrap().unwrap();
        assert_eq!(
            outcome,
            VerificationOutcome::Finished {
                reason: FinishReason::Stop,
                usage: Some(Usage {
                    prompt_tokens: 5,
                    completion_tokens: 2,
                    total_tokens: 7,
                }),
            }
        );
        assert!(!format!("{outcome:?}").contains(PRIVATE_BODY));
        local.assert_quiet().await;
    }
}

#[tokio::test]
async fn verification_returns_redacted_http_failure_without_retrying() {
    let local = LocalTls::bind().await;
    let body = json!({"error": {
        "code": "insufficient_quota",
        "message": format!("{KEY} {PRIVATE_BODY}"),
    }})
    .to_string();
    let verify = verify_chat_completions(
        &local.root,
        VERIFY_MODEL.to_owned(),
        KEY.to_owned(),
        VerificationOutputField::MaxTokens,
        local.options(),
        CancellationToken::new(),
    );
    let (_, outcome) = tokio::join!(
        serve_bytes(
            &local,
            "429 Too Many Requests",
            "application/json",
            "Retry-After: 9\r\n",
            body.as_bytes(),
        ),
        timeout(GUARD, verify),
    );
    let outcome = outcome.unwrap().unwrap();
    assert_eq!(
        outcome,
        VerificationOutcome::Failed(Failure {
            code: ErrorCode::QuotaExhausted,
            http_status: Some(429),
            timeout_stage: None,
            retry_after: Some(Duration::from_secs(9)),
        })
    );
    let diagnostic = format!("{outcome:?}");
    assert!(!diagnostic.contains(KEY) && !diagnostic.contains(PRIVATE_BODY));
    local.assert_quiet().await;
}

#[tokio::test]
async fn verification_rejects_a_trusted_certificate_for_the_wrong_name() {
    let local = LocalTls::bind_with_name("localhost").await;
    let reject = timeout(GUARD, async {
        let (tcp, _) = local.listener.accept().await.unwrap();
        assert!(local.acceptor.accept(tcp).await.is_err());
    });
    let verify = verify_chat_completions(
        &local.root,
        VERIFY_MODEL.to_owned(),
        KEY.to_owned(),
        VerificationOutputField::MaxTokens,
        local.options(),
        CancellationToken::new(),
    );
    let (rejected, outcome) = tokio::join!(reject, timeout(GUARD, verify));
    rejected.unwrap();
    assert_eq!(
        outcome.unwrap(),
        Ok(VerificationOutcome::Failed(Failure {
            code: ErrorCode::Tls,
            http_status: None,
            timeout_stage: None,
            retry_after: None,
        }))
    );
    local.assert_quiet().await;
}

#[tokio::test]
async fn verification_rejects_invalid_configuration_without_connecting() {
    let local = LocalTls::bind().await;
    let operation_url = format!("{}/chat/completions", local.root);
    for (api_base, model, options, expected) in [
        (
            operation_url.as_str(),
            VERIFY_MODEL,
            local.options(),
            VerificationError::InvalidApiBase,
        ),
        (
            local.root.as_str(),
            " \t",
            local.options(),
            VerificationError::InvalidModelId,
        ),
        (
            local.root.as_str(),
            VERIFY_MODEL,
            Options {
                root_ca_pem: Some(Vec::new()),
                ..Options::default()
            },
            VerificationError::ClientSetup,
        ),
    ] {
        let verify = verify_chat_completions(
            api_base,
            model.to_owned(),
            KEY.to_owned(),
            VerificationOutputField::MaxTokens,
            options,
            CancellationToken::new(),
        );
        assert_eq!(timeout(GUARD, verify).await.unwrap(), Err(expected));
    }
    local.assert_quiet().await;
}

#[tokio::test]
async fn verification_precancel_does_not_send_and_active_cancel_closes_the_stream() {
    let local = LocalTls::bind().await;
    let token = CancellationToken::new();
    token.cancel();
    let verify = |token| {
        verify_chat_completions(
            &local.root,
            VERIFY_MODEL.to_owned(),
            KEY.to_owned(),
            VerificationOutputField::MaxTokens,
            local.options(),
            token,
        )
    };
    assert_eq!(
        timeout(GUARD, verify(token)).await.unwrap(),
        Ok(VerificationOutcome::Cancelled)
    );
    local.assert_quiet().await;

    let token = CancellationToken::new();
    let server = async {
        let (mut tls, _) = local.accept().await;
        sse_head(&mut tls).await;
        chunk(&mut tls, TEXT.as_bytes()).await.unwrap();
        token.cancel();
        assert_connection_closed(&mut tls).await;
    };
    let (_, outcome) = tokio::join!(server, timeout(GUARD, verify(token.clone())));
    assert_eq!(outcome.unwrap(), Ok(VerificationOutcome::Cancelled));
    local.assert_quiet().await;
}

#[tokio::test]
async fn invalid_urls_and_unbound_targets_do_not_connect_or_read_a_credential() {
    let local = LocalTls::bind().await;
    for suffix in ["?", "#fragment", "/chat/completions", "/models/"] {
        assert!(ApiBase::parse(&format!("{}{suffix}", local.root)).is_err());
    }
    let addr = local.listener.local_addr().unwrap();
    assert!(ApiBase::parse(&format!("https://{KEY}@{addr}/gateway/anima/v1")).is_err());
    assert!(ApiBase::parse(&format!("http://{addr}/gateway/anima/v1")).is_err());
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let provider = ChatCompletions::new(
        "local",
        local.base(),
        move || {
            count.fetch_add(1, Ordering::Relaxed);
            Some(KEY.to_owned())
        },
        Options::default(),
    )
    .unwrap();
    for (call_id, different_root) in [(1, true), (2, false)] {
        let mut req = request(local.base(), call_id);
        if different_root {
            req.target.api_base = ApiBase::parse(&format!("{}/other", local.root)).unwrap();
        } else {
            req.target.provider_id = "different-provider".to_owned();
        }
        let events = collect(provider.stream_chat(req).unwrap(), call_id).await;
        assert_eq!(only_failure(&events).code, ErrorCode::NotConfigured);
    }
    assert_eq!(reads.load(Ordering::Relaxed), 0);
    local.assert_quiet().await;
}

#[tokio::test]
async fn absent_and_malformed_credentials_never_send() {
    let local = LocalTls::bind().await;
    for (call_id, key) in [(1, None), (2, Some("invalid\r\nheader")), (3, Some(""))] {
        let provider = ChatCompletions::new(
            "local",
            local.base(),
            move || key.map(str::to_owned),
            Options::default(),
        )
        .unwrap();
        let stream = provider
            .stream_chat(request(local.base(), call_id))
            .unwrap();
        assert_eq!(
            only_failure(&collect(stream, call_id).await).code,
            ErrorCode::NotConfigured
        );
    }
    local.assert_quiet().await;
}

#[tokio::test]
async fn redirects_never_reach_the_second_endpoint() {
    let a = LocalTls::bind().await;
    let b = LocalTls::bind().await;
    let mut both_roots = a.root_ca_pem.clone();
    both_roots.extend_from_slice(&b.root_ca_pem);
    let provider = ChatCompletions::new(
        "local",
        a.base(),
        || Some(KEY.to_owned()),
        Options {
            root_ca_pem: Some(both_roots),
            ..Options::default()
        },
    )
    .unwrap();
    let location = format!("Location: {}/chat/completions\r\n", b.root);
    for (call_id, status, line) in [
        (1, 307, "307 Temporary Redirect"),
        (2, 308, "308 Permanent Redirect"),
    ] {
        let stream = provider.stream_chat(request(a.base(), call_id)).unwrap();
        let (_, events) = tokio::join!(
            serve_bytes(&a, line, "text/plain", &location, b""),
            collect(stream, call_id),
        );
        let failure = only_failure(&events);
        assert_eq!(failure.code, ErrorCode::RedirectBlocked);
        assert_eq!(failure.http_status, Some(status));
    }
    tokio::join!(a.assert_quiet(), b.assert_quiet());
}

#[tokio::test]
async fn streams_fragmented_utf8_multiline_data_and_usage() {
    let local = LocalTls::bind().await;
    let provider = local.provider(Timeouts::default());
    let server = async {
        let (mut tls, _) = local.accept().await;
        sse_head(&mut tls).await;
        let payload = [
            ": 心跳\r\n\r\n",
            ROLE_ONLY,
            "data: {\"choices\":[{\"index\":2,\"delta\":{\"content\":\"ignored\"}},\r\n",
            "data:{\"index\":0,\"delta\":{\"content\":\"中文\",\"reasoning_content\":\"hidden\"}}]}\r\n\r\n",
            STOP,
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":1,\"total_tokens\":3}}\n\n",
            DONE,
        ]
        .concat();
        for bytes in payload.as_bytes().chunks(2) {
            chunk(&mut tls, bytes).await.unwrap();
        }
        // The client closes as soon as it reads [DONE], even before the HTTP body ends.
        let _ = tls.write_all(b"0\r\n\r\n").await;
        let _ = tls.shutdown().await;
    };
    let (_, events) = tokio::join!(
        server,
        collect(provider.stream_chat(request(local.base(), 1)).unwrap(), 1)
    );
    assert_eq!(
        events,
        [
            EventKind::TextDelta("中文".to_owned()),
            EventKind::Finished {
                reason: FinishReason::Stop,
                usage: Some(Usage {
                    prompt_tokens: 2,
                    completion_tokens: 1,
                    total_tokens: 3
                }),
            },
        ]
    );
}

#[tokio::test]
async fn settles_sse_terminal_matrix_exactly_once() {
    use ErrorCode::*;
    let local = LocalTls::bind().await;
    let provider = local.provider(Timeouts::default());
    let length = "data: {\"choices\":[{\"index\":0,\"finish_reason\":\"length\"}]}\n\n";
    let filtered = "data: {\"choices\":[{\"index\":0,\"finish_reason\":\"content_filter\"}]}\n\n";
    let tools = "data: {\"choices\":[{\"index\":0,\"finish_reason\":\"tool_calls\"}]}\n\n";
    let tool_delta = "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{}],\"content\":\"ignored\"}}]}\n\n";
    let bad_usage = "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":-1,\"completion_tokens\":2,\"total_tokens\":1}}\n\n";
    let samples = [
        (
            "application/json",
            [TEXT, STOP, DONE].concat(),
            false,
            Err(ProtocolError),
        ),
        (
            "text/event-stream",
            [TEXT, STOP, DONE, TEXT].concat(),
            true,
            Ok(FinishReason::Stop),
        ),
        (
            "text/event-stream",
            [TEXT, length, DONE].concat(),
            true,
            Ok(FinishReason::Length),
        ),
        (
            "text/event-stream",
            [TEXT, STOP].concat(),
            true,
            Err(StreamInterrupted),
        ),
        (
            "text/event-stream",
            [TEXT, STOP, "data: [DONE]\n"].concat(),
            true,
            Err(StreamInterrupted),
        ),
        (
            "text/event-stream",
            [TEXT, DONE].concat(),
            true,
            Err(ProtocolError),
        ),
        (
            "text/event-stream",
            [ROLE_ONLY, STOP, DONE].concat(),
            false,
            Err(EmptyOutput),
        ),
        (
            "text/event-stream",
            [filtered, DONE].concat(),
            false,
            Err(ContentFiltered),
        ),
        (
            "text/event-stream",
            [tools, DONE].concat(),
            false,
            Err(ProtocolError),
        ),
        (
            "text/event-stream",
            [tool_delta, tools, DONE].concat(),
            false,
            Err(ProtocolError),
        ),
        (
            "text/event-stream",
            [TEXT, STOP, TEXT, DONE].concat(),
            true,
            Err(ProtocolError),
        ),
        (
            "text/event-stream",
            [TEXT, STOP, bad_usage, DONE].concat(),
            true,
            Err(ProtocolError),
        ),
        (
            "text/event-stream",
            "data: invalid json\n\n".to_owned(),
            false,
            Err(ProtocolError),
        ),
        (
            "text/event-stream",
            format!("data: {{\"error\":{{\"message\":\"{PRIVATE_BODY}\"}}}}\n\n"),
            false,
            Err(ProtocolError),
        ),
    ];
    for (index, (media_type, body, text, terminal)) in samples.into_iter().enumerate() {
        let call_id = index as u64 + 1;
        let stream = provider
            .stream_chat(request(local.base(), call_id))
            .unwrap();
        let (_, events) = tokio::join!(
            serve_bytes(&local, "200 OK", media_type, "", body.as_bytes()),
            collect(stream, call_id),
        );
        let mut expected = Vec::new();
        if text {
            expected.push(EventKind::TextDelta("你好".to_owned()));
        }
        expected.push(match terminal {
            Ok(reason) => EventKind::Finished {
                reason,
                usage: None,
            },
            Err(code) => EventKind::Failed(Failure {
                code,
                http_status: Some(200),
                timeout_stage: None,
                retry_after: None,
            }),
        });
        assert_eq!(events, expected, "terminal sample {index}");
        assert!(!format!("{events:?}").contains(PRIVATE_BODY));
    }
}

#[tokio::test]
async fn http_errors_are_bounded_normalized_and_not_retried() {
    use ErrorCode::*;
    let local = LocalTls::bind().await;
    let provider = local.provider(Timeouts::default());
    let samples = [
        (401, None, Unauthenticated),
        (403, None, ProviderForbidden),
        (404, None, NotFound),
        (404, Some("model_not_found"), ModelNotFound),
        (404, Some("endpoint_not_found"), EndpointNotFound),
        (400, Some("context_length_exceeded"), ContextLimit),
        (422, None, InvalidRequest),
        (429, Some("rate_limit_exceeded"), RateLimited),
        (429, Some("insufficient_quota"), QuotaExhausted),
        (429, Some("unverified_code"), LimitUnknown),
        (503, None, UpstreamUnavailable),
    ];
    for (index, (status, code, expected)) in samples.into_iter().enumerate() {
        let call_id = index as u64 + 1;
        let stream = provider
            .stream_chat(request(local.base(), call_id))
            .unwrap();
        let head = format!("{status} Test");
        let body = json!({"error": {"code": code, "message": format!("insufficient_quota {PRIVATE_BODY} {KEY}")}}).to_string();
        let headers = if status == 429 {
            "Retry-After: 17\r\n"
        } else {
            ""
        };
        let (_, events) = tokio::join!(
            serve_bytes(&local, &head, "application/json", headers, body.as_bytes()),
            collect(stream, call_id),
        );
        let failure = only_failure(&events);
        assert_eq!(failure.code, expected);
        assert_eq!(failure.http_status, Some(status));
        assert_eq!(
            failure.retry_after,
            (status == 429).then(|| Duration::from_secs(17))
        );
        let diagnostic = format!("{failure} {failure:?}");
        assert!(!diagnostic.contains(KEY) && !diagnostic.contains(PRIVATE_BODY));
    }
    let stream = provider.stream_chat(request(local.base(), 100)).unwrap();
    let oversize =
        json!({"error": {"code": "insufficient_quota", "message": "x".repeat(20 * 1024)}})
            .to_string();
    let (_, events) = tokio::join!(
        serve_bytes(
            &local,
            "429 Test",
            "application/json",
            "",
            oversize.as_bytes()
        ),
        collect(stream, 100),
    );
    assert_eq!(only_failure(&events).code, LimitUnknown);
    local.assert_quiet().await;
}

#[tokio::test]
async fn an_untrusted_root_or_wrong_server_name_fails_tls() {
    for (call_id, name, trust) in [(1, "127.0.0.1", false), (2, "localhost", true)] {
        let local = LocalTls::bind_with_name(name).await;
        let provider = ChatCompletions::new(
            "local",
            local.base(),
            || Some(KEY.to_owned()),
            Options {
                root_ca_pem: trust.then(|| local.root_ca_pem.clone()),
                ..Options::default()
            },
        )
        .unwrap();
        let stream = provider
            .stream_chat(request(local.base(), call_id))
            .unwrap();
        let reject = timeout(GUARD, async {
            let (tcp, _) = local.listener.accept().await.unwrap();
            assert!(local.acceptor.accept(tcp).await.is_err());
        });
        let (rejected, events) = tokio::join!(reject, collect(stream, call_id));
        rejected.unwrap();
        let failure = only_failure(&events);
        assert_eq!(failure.code, ErrorCode::Tls);
        assert_eq!(failure.http_status, None);
        local.assert_quiet().await;
    }
}

#[tokio::test]
async fn a_stalled_tls_handshake_is_a_connect_timeout() {
    let local = LocalTls::bind().await;
    let provider = local.provider(Timeouts {
        connect: Duration::from_millis(150),
        ..Timeouts::default()
    });
    let stream = provider.stream_chat(request(local.base(), 1)).unwrap();
    let (_tcp, _) = timeout(GUARD, local.listener.accept())
        .await
        .unwrap()
        .unwrap();
    let failure = only_failure(&collect(stream, 1).await);
    assert_eq!(failure.code, ErrorCode::Timeout);
    assert_eq!(failure.timeout_stage, Some(TimeoutStage::Connect));
    assert_eq!(failure.http_status, None);
}

#[tokio::test]
async fn heartbeats_extend_idle_but_not_first_text_or_total() {
    for (call_id, first_text, total, stage) in [
        (
            1,
            Duration::from_millis(450),
            GUARD,
            TimeoutStage::FirstText,
        ),
        (2, GUARD, Duration::from_millis(450), TimeoutStage::Total),
    ] {
        let local = LocalTls::bind().await;
        let provider = local.provider(Timeouts {
            first_text,
            total,
            idle: Duration::from_millis(200),
            ..Timeouts::default()
        });
        let (done, mut stop) = oneshot::channel();
        let server = async {
            let (mut tls, _) = local.accept().await;
            sse_head(&mut tls).await;
            if stage == TimeoutStage::Total {
                chunk(&mut tls, TEXT.as_bytes()).await.unwrap();
            }
            loop {
                tokio::select! {
                    _ = &mut stop => return,
                    _ = sleep(Duration::from_millis(25)) => {
                        if chunk(&mut tls, b": ping\r\n\r\n").await.is_err() {
                            return;
                        }
                    }
                }
            }
        };
        let stream = provider
            .stream_chat(request(local.base(), call_id))
            .unwrap();
        let client = async {
            let events = collect(stream, call_id).await;
            let _ = done.send(());
            events
        };
        let (_, events) = tokio::join!(server, client);
        let tail = if stage == TimeoutStage::Total {
            assert_eq!(events[0], EventKind::TextDelta("你好".to_owned()));
            &events[1..]
        } else {
            events.as_slice()
        };
        let failure = only_failure(tail);
        assert_eq!(failure.code, ErrorCode::Timeout);
        assert_eq!(failure.http_status, Some(200));
        assert_eq!(failure.timeout_stage, Some(stage));
    }
}

#[tokio::test]
async fn stalled_sse_after_text_or_no_headers_times_out_in_the_correct_stage() {
    for headers in [true, false] {
        let local = LocalTls::bind().await;
        let provider = local.provider(Timeouts {
            first_text: Duration::from_millis(450),
            idle: Duration::from_millis(150),
            ..Timeouts::default()
        });
        let stream = provider.stream_chat(request(local.base(), 1)).unwrap();
        let server = async {
            let (mut tls, _) = local.accept().await;
            if headers {
                sse_head(&mut tls).await;
                chunk(&mut tls, TEXT.as_bytes()).await.unwrap();
            }
            assert_connection_closed(&mut tls).await;
        };
        let (_, events) = tokio::join!(server, collect(stream, 1));
        let tail = if headers {
            assert_eq!(events[0], EventKind::TextDelta("你好".to_owned()));
            &events[1..]
        } else {
            events.as_slice()
        };
        let failure = only_failure(tail);
        assert_eq!(failure.code, ErrorCode::Timeout);
        assert_eq!(failure.http_status, headers.then_some(200));
        assert_eq!(
            failure.timeout_stage,
            Some(if headers {
                TimeoutStage::Idle
            } else {
                TimeoutStage::FirstText
            })
        );
    }
}

#[tokio::test]
async fn cancel_with_buffered_text_closes_the_connection_and_disallows_late_events() {
    let local = LocalTls::bind().await;
    let provider = local.provider(Timeouts::default());
    let mut stream = provider.stream_chat(request(local.base(), 1)).unwrap();
    let (send_more, receive_more) = oneshot::channel();
    let (written, wait_for_write) = oneshot::channel();
    let server = async {
        let (mut tls, _) = local.accept().await;
        sse_head(&mut tls).await;
        chunk(&mut tls, TEXT.as_bytes()).await.unwrap();
        timeout(GUARD, receive_more).await.unwrap().unwrap();
        let late = TEXT.repeat(16);
        chunk(&mut tls, late.as_bytes()).await.unwrap();
        written.send(()).unwrap();
        assert_connection_closed(&mut tls).await;
    };
    let client = async {
        let first = timeout(GUARD, stream.recv()).await.unwrap().unwrap();
        assert_eq!(
            first,
            ModelEvent {
                call_id: 1,
                seq: 1,
                kind: EventKind::TextDelta("你好".to_owned())
            }
        );
        assert_eq!(
            provider.stream_chat(request(local.base(), 1)).err(),
            Some(StartError::DuplicateCallId)
        );
        assert!(!provider.cancel(2));
        send_more.send(()).unwrap();
        timeout(GUARD, wait_for_write).await.unwrap().unwrap();
        sleep(Duration::from_millis(50)).await;
        assert!(provider.cancel(1));
        assert!(!provider.cancel(1));
        let last = timeout(Duration::from_secs(1), stream.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            last,
            ModelEvent {
                call_id: 1,
                seq: 2,
                kind: EventKind::Cancelled
            }
        );
        assert_eq!(stream.recv().await, None);
    };
    tokio::join!(server, client);
    let fresh = provider.stream_chat(request(local.base(), 2)).unwrap();
    let sse = [TEXT, STOP, DONE].concat();
    let (_, events) = tokio::join!(
        serve_bytes(&local, "200 OK", "text/event-stream", "", sse.as_bytes()),
        collect(fresh, 2),
    );
    assert_eq!(
        events[1],
        EventKind::Finished {
            reason: FinishReason::Stop,
            usage: None
        }
    );
    assert!(!provider.cancel(2));
}

#[tokio::test]
async fn dropping_the_stream_closes_a_hung_response() {
    let local = LocalTls::bind().await;
    let provider = local.provider(Timeouts::default());
    let mut stream = provider.stream_chat(request(local.base(), 1)).unwrap();
    let server = async {
        let (mut tls, _) = local.accept().await;
        sse_head(&mut tls).await;
        chunk(&mut tls, TEXT.as_bytes()).await.unwrap();
        assert_connection_closed(&mut tls).await;
    };
    let client = async {
        assert!(matches!(
            timeout(GUARD, stream.recv()).await.unwrap().unwrap().kind,
            EventKind::TextDelta(_)
        ));
        drop(stream);
    };
    tokio::join!(server, client);
}

#[tokio::test]
async fn a_refused_connection_is_network_not_offline_or_tls() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = ApiBase::parse(&format!("https://{}", listener.local_addr().unwrap())).unwrap();
    drop(listener);
    let provider = ChatCompletions::new(
        "local",
        base.clone(),
        || Some(KEY.to_owned()),
        Options::default(),
    )
    .unwrap();
    let stream = provider.stream_chat(request(base, 1)).unwrap();
    let failure = only_failure(&collect(stream, 1).await);
    assert_eq!(failure.code, ErrorCode::Network);
    assert_eq!(failure.http_status, None);
}
