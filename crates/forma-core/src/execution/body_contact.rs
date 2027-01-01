//! A sparse pair is meaningful only while both bodies are observable.
use super::{fail, Feedback};
use crate::{observation::contact_key, Error};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct BodyContact {
    key: String,
    markers: [String; 2],
}

impl BodyContact {
    fn new(a: &str, b: &str) -> Option<Self> {
        if a == b || a.is_empty() || b.is_empty() {
            return None;
        }
        let pair = if a < b { [a, b] } else { [b, a] };
        Some(Self {
            key: contact_key(a, b).replacen("contact:", "body_contact:", 1),
            markers: pair.map(|id| format!("body:{id}:x_mm")),
        })
    }

    /// Check the initial observation and cache the keys for later samples.
    pub(super) fn bind(f: &Feedback, a: &str, b: &str) -> Result<Self, Error> {
        let pair = Self::new(a, b).ok_or_else(|| fail("Expected distinct contact bodies"))?;
        pair.force(f)?;
        Ok(pair)
    }

    /// One-off queries can provide body names directly.
    pub(super) fn between(f: &Feedback, a: &str, b: &str) -> Option<f64> {
        Self::new(a, b)?.read(f)
    }

    /// Dynamic conditions use the same coverage rules as pinned controllers.
    pub(super) fn observed(f: &Feedback, key: &str) -> Option<f64> {
        let [a, b]: [String; 2] = serde_json::from_str(key.strip_prefix("body_contact:")?).ok()?;
        let pair = Self::new(&a, &b)?;
        if pair.key != key {
            return None;
        }
        pair.read(f)
    }

    pub(super) fn complete(f: &Feedback) -> bool {
        f.observations.get("contact_pairs_complete") == Some(&1.)
            && f.observations.get("body_contact_pairs_complete") == Some(&1.)
    }

    /// None withholds evidence, including an explicit force on a partial frame.
    pub(super) fn read(&self, f: &Feedback) -> Option<f64> {
        if !Self::complete(f)
            || !self
                .markers
                .iter()
                .all(|k| f.observations.get(k).is_some_and(|x| x.is_finite()))
        {
            return None;
        }
        let n = f.observations.get(&self.key).copied().unwrap_or(0.);
        (n.is_finite() && n >= 0.).then_some(n)
    }

    /// Controllers requiring continuous evidence reject an unknown sample.
    pub(super) fn force(&self, f: &Feedback) -> Result<f64, Error> {
        self.read(f)
            .ok_or_else(|| fail(&format!("Incomplete contact evidence for {}", self.key)))
    }

    #[cfg(test)]
    pub(super) fn key(&self) -> &str {
        &self.key
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::{observed, Map};

    #[test]
    fn sparse_and_explicit_pairs_require_current_coverage() {
        let mut f = Feedback {
            time_s: 0.,
            positions: Map::new(),
            joints: vec![],
            fault: None,
            observations: Map::from([
                ("contact_pairs_complete".into(), 1.),
                ("body_contact_pairs_complete".into(), 1.),
                ("body:a:x_mm".into(), 0.),
                ("body:b:x_mm".into(), 42.),
            ]),
        };
        let key = r#"body_contact:["a","b"]"#;
        let pair = BodyContact::bind(&f, "b", "a").unwrap();
        assert!(BodyContact::bind(&f, "a", "a").is_err());
        for force in [None, Some(0.), Some(12.)] {
            if let Some(n) = force {
                f.observations.insert(key.into(), n);
            }
            for required in [
                "body:a:x_mm",
                "body:b:x_mm",
                "contact_pairs_complete",
                "body_contact_pairs_complete",
            ] {
                let value = f.observations.remove(required).unwrap();
                assert_eq!(pair.read(&f), None);
                assert_eq!(observed(&f, key), None);
                assert!(BodyContact::bind(&f, "a", "b").is_err());
                f.observations.insert(required.into(), value);
                assert_eq!(pair.read(&f), Some(force.unwrap_or(0.)));
                assert_eq!(observed(&f, key), pair.read(&f));
            }
        }
        let reversed = r#"body_contact:["b","a"]"#;
        f.observations.insert(reversed.into(), 1.);
        assert_eq!(observed(&f, reversed), None);
        for invalid in [f64::NAN, f64::INFINITY, -1.] {
            f.observations.insert(key.into(), invalid);
            assert_eq!(pair.read(&f), None);
        }
    }
}
