use super::SubjectRef;

use serde::{Deserialize, Serialize};

/// What a consumer sends a peer to resolve a subject (FED-12)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionRequest {
    /// The peer's `local_subject_ref` of the link
    pub subject_ref: SubjectRef,
}

/// A peer's answer to a resolution request
///
/// `Unknown` covers every reference without an active link with the caller,
/// so the answer reveals nothing else (R-9).
///
/// An issuer signing in `dual` mode adds `assertionPq`: a second compact JWS
/// (`alg: ML-DSA-65`) over the same claims as `jws`. It is absent otherwise,
/// and an answer without it still reads.
///
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum ResolutionAnswer {
    Assertion {
        jws: String,
        #[serde(
            default,
            rename = "assertionPq",
            skip_serializing_if = "Option::is_none"
        )]
        assertion_pq: Option<String>,
    },
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Pins the wire form of `off`: no member is added to the answer
    #[test]
    fn a_classical_answer_serialises_exactly_as_before() {
        let answer = ResolutionAnswer::Assertion {
            jws: "a.b.c".to_string(),
            assertion_pq: None,
        };

        assert_eq!(
            serde_json::to_string(&answer).unwrap(),
            r#"{"outcome":"assertion","jws":"a.b.c"}"#
        );
        assert_eq!(
            serde_json::to_string(&ResolutionAnswer::Unknown).unwrap(),
            r#"{"outcome":"unknown"}"#
        );
    }

    #[test]
    fn an_old_shape_answer_still_reads() {
        let answer: ResolutionAnswer =
            serde_json::from_value(json!({"outcome": "assertion", "jws": "a"}))
                .unwrap();

        assert_eq!(
            answer,
            ResolutionAnswer::Assertion {
                jws: "a".to_string(),
                assertion_pq: None,
            }
        );
    }

    #[test]
    fn a_dual_answer_carries_the_second_signature_beside_the_first() {
        let answer = ResolutionAnswer::Assertion {
            jws: "a".to_string(),
            assertion_pq: Some("b".to_string()),
        };
        let wire = serde_json::to_value(&answer).unwrap();

        assert_eq!(
            wire,
            json!({"outcome": "assertion", "jws": "a", "assertionPq": "b"})
        );
        assert_eq!(
            serde_json::from_value::<ResolutionAnswer>(wire).unwrap(),
            answer
        );
    }
}
