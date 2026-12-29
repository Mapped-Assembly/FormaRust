//! Scan the original JSON before typed decoding can discard unknown fields or
//! collapse duplicate keys. Never echo private field names or values.
use super::{fail, Error};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

const MESSAGE: &str = "Remove credentials from live checkpoint inputs";

const LOCAL: &str = "Remove local paths or live session authority from HTML inputs";

// Preserve native checkpoint compatibility. The stricter rule applies only
// when the original bytes will be handed to another host inside an HTML file.
pub(super) fn check(bytes: &[u8]) -> Result<(), Error> {
    scan::<false>(bytes)
}

/// Reject private metadata before embedding JSON in an offline HTML file.
pub fn check_html(bytes: &[u8]) -> Result<(), Error> {
    scan::<true>(bytes)
}

fn scan<const HTML: bool>(bytes: &[u8]) -> Result<(), Error> {
    serde_json::from_slice::<Checked<HTML>>(bytes)
        .map(|_| ())
        .map_err(|e| {
            if e.to_string().starts_with(MESSAGE) {
                fail(MESSAGE)
            } else if e.to_string().starts_with(LOCAL) {
                fail(LOCAL)
            } else {
                fail("Malformed checkpoint JSON")
            }
        })
}

// MJCF comments and metadata can contain private source paths even when all
// file references have been resolved into the portable asset inventory.
fn local_path(s: &str) -> bool {
    s.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '=' | '(' | '['))
        .any(|part| {
            let bytes = part.as_bytes();
            part.starts_with('/') && !part.starts_with("/>") && part.len() > 1
                || part.starts_with('\\')
                || part.starts_with("~/")
                || part
                    .get(..5)
                    .is_some_and(|p| p.eq_ignore_ascii_case("file:"))
                || bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && matches!(bytes[2], b'/' | b'\\')
        })
}

pub(super) fn check_model(bytes: &[u8]) -> Result<(), Error> {
    let xml = std::str::from_utf8(bytes).map_err(|_| fail("Invalid MJCF encoding"))?;
    if local_path(xml) {
        return Err(fail(LOCAL));
    }
    Ok(())
}

struct Checked<const HTML: bool>;

impl<'de, const HTML: bool> Deserialize<'de> for Checked<HTML> {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        decoder.deserialize_any(Self)
    }
}

impl<'de, const HTML: bool> Visitor<'de> for Checked<HTML> {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("credential-free JSON")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self, M::Error> {
        while let Some(key) = map.next_key::<String>()? {
            if crate::portable::credential_key(&key) {
                return Err(de::Error::custom(MESSAGE));
            }
            if HTML
                && (local_path(&key)
                    || matches!(
                        key.to_ascii_lowercase()
                            .replace(['_', '-', '.', ' '], "")
                            .as_str(),
                        "sessionid"
                            | "sessionnonce"
                            | "agenttoken"
                            | "activesession"
                            | "agentsession"
                            | "liveauthority"
                            | "controlauthority"
                    ))
            {
                return Err(de::Error::custom(LOCAL));
            }
            map.next_value::<Self>()?;
        }
        Ok(self)
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self, S::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }
    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E: de::Error>(self, s: &str) -> Result<Self, E> {
        if HTML && local_path(s) {
            return Err(E::custom(LOCAL));
        }
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_excludes_private_paths_and_session_keys_without_changing_native_inputs() {
        for json in [
            r#"{"nested":{"Session-ID":"marker"},"nested":null}"#,
            r#"{"path":"C:\\Users\\marker\\file"}"#,
            r#"{"path":"file:///tmp/marker"}"#,
        ] {
            check(json.as_bytes()).unwrap();
            let error = check_html(json.as_bytes()).unwrap_err().to_string();
            assert!(error.contains(LOCAL) && !error.contains("marker"));
        }
        check_html(br#"{"unit":"rad/s","path":"models/arm.xml"}"#).unwrap();
        check_model(b"<mujoco><worldbody /></mujoco>").unwrap();
        assert!(check_model(b"<mujoco><!-- source /home/marker/file --></mujoco>").is_err());
    }

    #[test]
    fn rejects_nested_and_shadowed_fields_without_exposing_values() {
        for key in [
            "credentials",
            "API.Key",
            "api-key",
            "openai_api_key",
            "accessToken",
            "refresh_token",
            "Client Secret",
            "password",
            "Authorization",
            "private_key",
            "token",
            "api\\u005fkey",
        ] {
            let data = format!(r#"{{"meta":[{{"{key}":"synthetic-marker"}}],"meta":null}}"#);
            let error = check(data.as_bytes()).unwrap_err().to_string();
            assert!(error.contains(MESSAGE) && !error.contains("synthetic-marker"));
        }
        check(br#"{"token_count":1,"secretary":false,"description":"password","nested":[null,-1,1.2]}"#).unwrap();
    }
}
