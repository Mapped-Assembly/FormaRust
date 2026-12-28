//! Scan the original JSON before typed decoding can discard unknown fields or
//! collapse duplicate keys. Never echo private field names or values.
use super::{fail, Error};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

const MESSAGE: &str = "Remove credentials from live checkpoint inputs";

pub(super) fn check(bytes: &[u8]) -> Result<(), Error> {
    serde_json::from_slice::<Checked>(bytes)
        .map(|_| ())
        .map_err(|e| {
            if e.to_string().starts_with(MESSAGE) {
                fail(MESSAGE)
            } else {
                fail("Malformed checkpoint JSON")
            }
        })
}

struct Checked;

impl<'de> Deserialize<'de> for Checked {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        decoder.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for Checked {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("credential-free JSON")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self, M::Error> {
        while let Some(key) = map.next_key::<String>()? {
            if crate::portable::credential_key(&key) {
                return Err(de::Error::custom(MESSAGE));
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
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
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
