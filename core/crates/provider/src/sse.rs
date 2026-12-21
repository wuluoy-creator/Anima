use serde::Deserialize;
use serde_json::value::RawValue;

use crate::{ErrorCode, FinishReason, Usage};

pub(crate) const MAX_EVENT_BYTES: usize = 64 * 1024;
pub(crate) const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_WIRE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Decoder {
    line: Vec<u8>,
    data: Option<String>,
    event_bytes: usize,
    wire_bytes: usize,
}

impl Decoder {
    pub(crate) fn next_payload(&mut self, input: &mut &[u8]) -> Result<Option<String>, ErrorCode> {
        while let Some((&byte, rest)) = input.split_first() {
            *input = rest;
            self.event_bytes += 1;
            self.wire_bytes += 1;
            if self.event_bytes > MAX_EVENT_BYTES || self.wire_bytes > MAX_WIRE_BYTES {
                return Err(ErrorCode::ProtocolError);
            }
            if byte != b'\n' {
                self.line.push(byte);
                continue;
            }
            let line = if self.wire_bytes == self.line.len() + 1 {
                self.line
                    .strip_prefix(b"\xef\xbb\xbf")
                    .unwrap_or(&self.line)
            } else {
                &self.line
            };
            let line = std::str::from_utf8(line).map_err(|_| ErrorCode::ProtocolError)?;
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.is_empty() {
                self.line.clear();
                self.event_bytes = 0;
                return Ok(self.data.take());
            }
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            if field == "data" {
                let value = value.strip_prefix(' ').unwrap_or(value);
                if let Some(data) = &mut self.data {
                    data.push('\n');
                    data.push_str(value);
                } else {
                    self.data = Some(value.to_owned());
                }
            }
            self.line.clear();
        }
        Ok(None)
    }
}

#[derive(Default)]
pub(crate) struct ChatStream {
    end: Option<EndReason>,
    usage: Option<Usage>,
    output_bytes: usize,
    has_text: bool,
}

pub(crate) enum Frame {
    More,
    Text(String),
    Done(FinishReason, Option<Usage>),
}

#[derive(Clone, Copy)]
enum EndReason {
    Stop,
    Length,
    Filtered,
    Unsupported,
}

#[derive(Deserialize)]
struct Chunk<'a> {
    #[serde(borrow)]
    choices: Vec<Choice<'a>>,
    #[serde(borrow)]
    usage: Option<&'a RawValue>,
    #[serde(borrow)]
    error: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Choice<'a> {
    index: u64,
    #[serde(borrow)]
    delta: Option<&'a RawValue>,
    #[serde(borrow)]
    finish_reason: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Delta<'a> {
    content: Option<String>,
    #[serde(borrow)]
    tool_calls: Option<&'a RawValue>,
    #[serde(borrow)]
    function_call: Option<&'a RawValue>,
}

impl ChatStream {
    pub(crate) fn push(&mut self, payload: &str) -> Result<Frame, ErrorCode> {
        use ErrorCode::*;
        if payload == "[DONE]" {
            let reason = match self.end {
                Some(EndReason::Stop) if self.has_text => FinishReason::Stop,
                Some(EndReason::Stop) => return Err(EmptyOutput),
                Some(EndReason::Length) => FinishReason::Length,
                Some(EndReason::Filtered) => return Err(ContentFiltered),
                _ => return Err(ProtocolError),
            };
            return Ok(Frame::Done(reason, self.usage));
        }
        let chunk: Chunk<'_> = serde_json::from_str(payload).map_err(|_| ProtocolError)?;
        if chunk.error.is_some() {
            return Err(ProtocolError);
        }
        if chunk.choices.is_empty() {
            if let Some(usage) = chunk.usage {
                if self.usage.is_some() {
                    return Err(ProtocolError);
                }
                self.usage = Some(serde_json::from_str(usage.get()).map_err(|_| ProtocolError)?);
            }
            return Ok(Frame::More);
        }
        let mut choices = chunk.choices.into_iter().filter(|choice| choice.index == 0);
        let Some(choice) = choices.next() else {
            return Ok(Frame::More);
        };
        if choices.next().is_some() || self.end.is_some() {
            return Err(ProtocolError);
        }
        let mut content = None;
        if let Some(delta) = choice.delta {
            let delta: Delta<'_> = serde_json::from_str(delta.get()).map_err(|_| ProtocolError)?;
            if delta.tool_calls.is_some() || delta.function_call.is_some() {
                return Err(ProtocolError);
            }
            content = delta.content.filter(|text| !text.is_empty());
        }
        if let Some(reason) = choice.finish_reason {
            let reason: String = serde_json::from_str(reason.get()).map_err(|_| ProtocolError)?;
            self.end = Some(match reason.as_str() {
                "stop" => EndReason::Stop,
                "length" => EndReason::Length,
                "content_filter" => EndReason::Filtered,
                _ => EndReason::Unsupported,
            });
        }
        if let Some(content) = content {
            self.output_bytes += content.len();
            if self.output_bytes > MAX_OUTPUT_BYTES {
                return Err(ProtocolError);
            }
            self.has_text |= !content.trim().is_empty();
            Ok(Frame::Text(content))
        } else {
            Ok(Frame::More)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = concat!(
        ": heartbeat\r\n\r\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\"}}]}\r\n\r\n",
        "data:{\"choices\":[{\"index\":1,\"delta\":{\"content\":[]}},\n",
        "data: {\"index\":0,\"delta\":{\"content\":\"你好\",\"reasoning_content\":\"hidden\"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":3,\"total_tokens\":5}}\n\n",
        "data: [DONE]\r\n\r\n",
    );

    fn decode(chunks: impl IntoIterator<Item = impl AsRef<[u8]>>) -> (String, FinishReason, Usage) {
        let mut decoder = Decoder::default();
        let mut state = ChatStream::default();
        let mut text = String::new();
        for chunk in chunks {
            let mut bytes = chunk.as_ref();
            while !bytes.is_empty() {
                if let Some(payload) = decoder.next_payload(&mut bytes).unwrap() {
                    match state.push(&payload).unwrap() {
                        Frame::More => {}
                        Frame::Text(delta) => text.push_str(&delta),
                        Frame::Done(reason, usage) => return (text, reason, usage.unwrap()),
                    }
                }
            }
        }
        panic!("missing terminal event");
    }

    #[test]
    fn every_byte_split_preserves_chinese_multiline_and_usage() {
        let sample = SAMPLE.as_bytes();
        let expected = (
            "你好".to_owned(),
            FinishReason::Stop,
            Usage {
                prompt_tokens: 2,
                completion_tokens: 3,
                total_tokens: 5,
            },
        );
        assert_eq!(decode([sample]), expected);
        assert_eq!(decode(sample.chunks(1)), expected);
        for index in 0..=sample.len() {
            let (before, after) = sample.split_at(index);
            assert_eq!(decode([before, after]), expected, "split at {index}");
        }
    }

    #[test]
    fn enforces_event_size_even_without_data_or_newline() {
        let mut decoder = Decoder::default();
        let mut chunk = vec![b':'; MAX_EVENT_BYTES];
        assert!(decoder
            .next_payload(&mut chunk.as_slice())
            .unwrap()
            .is_none());
        chunk.truncate(1);
        assert_eq!(
            decoder.next_payload(&mut chunk.as_slice()),
            Err(ErrorCode::ProtocolError)
        );
    }

    #[test]
    fn enforces_total_wire_bytes_even_for_heartbeats() {
        let mut decoder = Decoder::default();
        let mut heartbeat = vec![b':'; MAX_EVENT_BYTES];
        heartbeat[MAX_EVENT_BYTES - 2..].copy_from_slice(b"\n\n");
        for _ in 0..MAX_WIRE_BYTES / MAX_EVENT_BYTES {
            assert!(decoder
                .next_payload(&mut heartbeat.as_slice())
                .unwrap()
                .is_none());
        }
        assert_eq!(
            decoder.next_payload(&mut b":".as_slice()),
            Err(ErrorCode::ProtocolError)
        );
    }

    #[test]
    fn enforces_total_visible_output_in_utf8_bytes() {
        let mut state = ChatStream::default();
        let part = "中".repeat(4096);
        let payload =
            serde_json::json!({ "choices": [{ "index": 0, "delta": { "content": part } }] });
        let payload = payload.to_string();
        for _ in 0..MAX_OUTPUT_BYTES / (4096 * 3) {
            assert!(matches!(state.push(&payload), Ok(Frame::Text(_))));
        }
        assert!(matches!(
            state.push(&payload),
            Err(ErrorCode::ProtocolError)
        ));
    }

    #[test]
    fn rejects_invalid_utf8_in_an_event() {
        let mut decoder = Decoder::default();
        let mut input = b"data: \xff\n\n".as_slice();
        assert_eq!(
            decoder.next_payload(&mut input),
            Err(ErrorCode::ProtocolError)
        );
    }
}
