//! Keyword shortcuts that open a URL or folder, optionally with typed text filled in.

use crate::features::config::schema::QuicklinkConfig;

const PLACEHOLDER: &str = "{query}";

impl QuicklinkConfig {
    pub fn takes_query(&self) -> bool {
        self.url.contains(PLACEHOLDER)
    }

    /// Text after the keyword, if `input` starts with it: `yt lagu` gives `lagu`.
    pub fn argument<'a>(&self, input: &'a str) -> Option<&'a str> {
        let (keyword, rest) = input
            .split_once(char::is_whitespace)
            .unwrap_or((input, ""));
        (!self.keyword.is_empty() && keyword.eq_ignore_ascii_case(&self.keyword))
            .then(|| rest.trim())
    }

    pub fn target(&self, query: &str) -> String {
        if self.url.contains("://") {
            self.url.replace(PLACEHOLDER, &percent_encode(query))
        } else {
            self.url.replace(PLACEHOLDER, query)
        }
    }
}

/// Encodes everything except the characters RFC 3986 calls unreserved, so typed text can
/// never add its own parameters or path segments.
fn percent_encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn youtube() -> QuicklinkConfig {
        QuicklinkConfig {
            name: "YouTube".into(),
            keyword: "yt".into(),
            url: "https://www.youtube.com/results?search_query={query}".into(),
        }
    }

    #[test]
    fn keyword_must_be_the_whole_first_word() {
        let link = youtube();
        assert_eq!(link.argument("yt  lagu baru "), Some("lagu baru"));
        assert_eq!(link.argument("YT"), Some(""));
        assert_eq!(link.argument("ytmusic"), None);
        assert_eq!(link.argument("lagu yt"), None);
    }

    #[test]
    fn typed_text_is_encoded_for_urls_but_not_for_folders() {
        assert_eq!(
            youtube().target("a&b=c é/?"),
            "https://www.youtube.com/results?search_query=a%26b%3Dc%20%C3%A9%2F%3F"
        );
        let folder = QuicklinkConfig {
            url: "D:\\Proyek\\{query}".into(),
            ..youtube()
        };
        assert_eq!(folder.target("Situs Baru"), "D:\\Proyek\\Situs Baru");
    }
}
