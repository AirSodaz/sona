use serde::de::{DeserializeOwned, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Arc;

/// Immutable JSON carried across the backup ports. Keep the encoded file, not
/// a tree per token. A cloned dataset shares the bytes and archive writers can
/// borrow them after the database snapshot transaction has been released.
#[derive(Clone, PartialEq, Eq)]
pub struct BackupDocument(Arc<str>);

impl BackupDocument {
    pub fn encode<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<Self> {
        serde_json::to_string(value).map(|json| Self(Arc::from(json)))
    }

    /// Validate even fields unknown to this version before accepting an external file.
    pub fn parse(bytes: &[u8]) -> serde_json::Result<Self> {
        serde_json::from_slice::<CheckedJson>(bytes)?;
        // The visitor checked every string (including keys); outside strings JSON is ASCII.
        let json = std::str::from_utf8(bytes).map_err(serde::de::Error::custom)?;
        Ok(Self(Arc::from(json.trim())))
    }

    pub fn decode<T: DeserializeOwned>(&self) -> serde_json::Result<T> {
        serde_json::from_str(&self.0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_array(&self) -> bool {
        self.0.starts_with('[')
    }

    pub fn is_object(&self) -> bool {
        self.0.starts_with('{')
    }
}

impl std::fmt::Debug for BackupDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupDocument")
            .field("bytes", &self.0.len())
            .finish()
    }
}

// IgnoredAny skips JSON number conversion and recursion limits. Use deserialize_any
// recursively instead: enforce the same parser limits as Value without retaining
// any arrays, maps or strings after they have been checked.
struct CheckedJson;

impl<'de> Deserialize<'de> for CheckedJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for CheckedJson {
    type Value = Self;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("valid JSON")
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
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
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<Self, Self>()?.is_some() {}
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn documents_validate_unrecognized_fields_and_share_encoded_storage() {
        let valid = br#" [ {"unknown":[-1,0,1.5,true,false,null,"a\nb",{"\u1234":1}]} ] "#;
        let doc = BackupDocument::parse(valid).unwrap();
        assert!(doc.is_array());
        assert_eq!(
            doc.decode::<Value>().unwrap(),
            serde_json::from_slice::<Value>(valid).unwrap()
        );
        assert!(Arc::ptr_eq(&doc.0, &doc.clone().0));
        for invalid in [
            br#"[{"unknown":1e999}]"#.as_slice(),
            br#"[{"unknown":"\uD800"}]"#,
            b"[\"\xff\"]",
            b"[] []",
            b"[]\x0b",
            b"[0,]",
            b"[1e]",
            format!("{}{}", "[".repeat(129), "]".repeat(129)).as_bytes(),
        ] {
            assert!(serde_json::from_slice::<Value>(invalid).is_err());
            assert!(BackupDocument::parse(invalid).is_err(), "{invalid:?}");
        }
    }
}
