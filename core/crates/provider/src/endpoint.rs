use percent_encoding::percent_decode_str;
use reqwest::Url;

use crate::ConfigError;

#[derive(Clone, PartialEq, Eq)]
pub struct ApiBase(Url);

impl ApiBase {
    pub fn parse(input: &str) -> Result<Self, ConfigError> {
        let invalid = ConfigError::InvalidApiBase;
        let (scheme, rest) = input.split_once("://").ok_or(invalid)?;
        if !scheme.eq_ignore_ascii_case("https")
            || input.contains(['?', '#', '\\'])
            || input
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(invalid);
        }
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        if authority.is_empty() || authority.contains('@') {
            return Err(invalid);
        }
        let mut last = None;
        for part in path.split('/').filter(|part| !part.is_empty()) {
            let decoded = percent_decode_str(part)
                .decode_utf8()
                .map_err(|_| invalid)?;
            if matches!(decoded.as_ref(), "." | "..")
                || decoded.contains(['/', '\\'])
                || decoded.chars().any(char::is_control)
            {
                return Err(invalid);
            }
            last = Some(decoded);
        }
        if let Some(last) = last {
            if matches!(
                last.to_ascii_lowercase().as_str(),
                "completions" | "responses" | "models" | "messages" | "embeddings" | "moderations"
            ) {
                return Err(invalid);
            }
        }
        let mut root = Url::parse(input).map_err(|_| invalid)?;
        if root.host().is_none() || !root.username().is_empty() || root.password().is_some() {
            return Err(invalid);
        }
        let path = root.path().trim_end_matches('/').to_owned();
        root.set_path(&path);
        Ok(Self(root))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub(crate) fn chat_endpoint(&self) -> Url {
        let mut endpoint = self.0.clone();
        endpoint
            .path_segments_mut()
            .expect("an HTTPS API base has a path")
            .pop_if_empty()
            .extend(["chat", "completions"]);
        endpoint
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_gateway_path_and_normalizes_trailing_slashes() {
        for input in [
            "https://example.test/a%20b//v1",
            "HTTPS://EXAMPLE.TEST:443/a%20b//v1/",
            "https://example.test/a%20b//v1///",
        ] {
            let base = ApiBase::parse(input).unwrap();
            assert_eq!(base.as_str(), "https://example.test/a%20b//v1");
            assert_eq!(base.chat_endpoint().path(), "/a%20b//v1/chat/completions");
        }
        assert_eq!(
            ApiBase::parse("https://[::1]:8443")
                .unwrap()
                .chat_endpoint()
                .as_str(),
            "https://[::1]:8443/chat/completions"
        );
    }

    #[test]
    fn rejects_ambiguous_urls_credentials_and_operation_paths() {
        for input in [
            "http://example.test/v1",
            "https:/example.test/v1",
            "https:///example.test/v1",
            " https://example.test/v1",
            "https://exa\tmple.test/v1",
            "https://example.test\\v1",
            "https://user:secret@example.test/v1",
            "https://@example.test/v1",
            "https://example.test/v1?",
            "https://example.test/v1#",
            "https://example.test/v1/chat/completions/",
            "https://example.test/v1/chat/%63ompletions",
            "https://example.test/v1/chat%2fcompletions",
            "https://example.test/v1/Models",
            "https://example.test/v1/responses",
            "https://example.test/v1/./a",
            "https://example.test/v1/%2e%2e/a",
        ] {
            assert_eq!(
                ApiBase::parse(input).err(),
                Some(ConfigError::InvalidApiBase)
            );
        }
    }
}
