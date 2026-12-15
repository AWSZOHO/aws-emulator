// SPDX-License-Identifier: CC0-1.0

//! A flow's CONTENT: the checksum it is reported with, and the rule a published content is
//! held to.
//!
//! One concern, so one file. Both halves follow from the same member: `ContactFlowContent`
//! is documented as "The JSON string that represents the content of the flow", pointing at
//! the published Amazon Connect Flow language, so a content the service accepts is a
//! document of that language and the checksum a read reports is a function of the bytes that
//! were stored. Every operation that writes a flow's content (`CreateContactFlow`,
//! `UpdateContactFlowContent`) judges it here, so the two cannot disagree about what a flow
//! definition is, and every operation that reports one derives the checksum here.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};

/// The checksum Connect reports for a flow's content: the SHA-256 of the content
/// bytes, lowercase hex — 64 characters, which is the only form the modelled
/// `FlowContentSha256` (`^[a-zA-Z0-9]{64}$`) can take. Derived from the stored
/// content, so the same content always checksums the same and a changed content
/// always changes the checksum.
pub fn flow_content_sha256(content: &str) -> String {
    hex::encode(Sha256::digest(content.as_bytes()))
}

/// The members a flow document declares, as the Amazon Connect Flow language defines one:
/// the language version, the identifier of the action the contact enters the flow at, and
/// the actions themselves. A document missing any of them is not a flow.
const FLOW_DOCUMENT_MEMBERS: [&str; 3] = ["Version", "StartAction", "Actions"];

/// The members one ACTION of a flow document declares: its identifier, which the flow's
/// `StartAction` and the other actions' transitions refer to it by, and its type.
const FLOW_ACTION_MEMBERS: [&str; 2] = ["Identifier", "Type"];

/// What is wrong with a flow content, for the validation a PUBLISHED flow's content runs
/// through.
///
/// `Ok(())` for a document of the Amazon Connect Flow language — a JSON object declaring
/// [`FLOW_DOCUMENT_MEMBERS`], whose `Actions` is a non-empty list of objects each declaring
/// [`FLOW_ACTION_MEMBERS`] under a distinct identifier, and whose `StartAction` names one of
/// those actions — otherwise the problem to report, derived from the content itself.
///
/// "The PUBLISHED status will initiate validation on the content. SAVED does not initiate
/// validation of the content" (the model's `ContactFlowStatus`-carrying members): a caller
/// reaches this only for the writes that publish, so a flow kept in `SAVED` is stored
/// whatever its content says. The checks are structural and bounded by the document the
/// request carried — the flow language's own required members, not a list of action types —
/// so a flow the service has never seen the actions of is still accepted.
pub fn flow_content_problem(content: &str) -> Result<(), String> {
    let document = match ::serde_json::from_str::<::serde_json::Value>(content) {
        Ok(::serde_json::Value::Object(document)) => document,
        Ok(other) => {
            return Err(format!(
                "The flow content must be a JSON object, got {}",
                json_kind(&other)
            ))
        }
        Err(error) => return Err(format!("The flow content is not valid JSON: {error}")),
    };

    // Every lookup below goes through `get`, so a member the document does not declare is
    // reported as the problem it is rather than reached for: nothing here can fail on a
    // content a caller controls.
    for member in FLOW_DOCUMENT_MEMBERS {
        if document.get(member).is_none() {
            return Err(format!("The flow content must declare {member}"));
        }
    }

    let actions = document
        .get("Actions")
        .and_then(::serde_json::Value::as_array)
        .ok_or_else(|| "The flow content's Actions must be a list".to_string())?;
    if actions.is_empty() {
        return Err("The flow content must declare at least one action".to_string());
    }

    let mut identifiers: BTreeSet<&str> = BTreeSet::new();
    for action in actions {
        let Some(action) = action.as_object() else {
            return Err(format!(
                "Every action of the flow content must be a JSON object, got {}",
                json_kind(action)
            ));
        };
        for member in FLOW_ACTION_MEMBERS {
            let declared = action
                .get(member)
                .and_then(::serde_json::Value::as_str)
                .filter(|value| !value.is_empty());
            if declared.is_none() {
                return Err(format!(
                    "Every action of the flow content must declare a non-empty {member}"
                ));
            }
        }
        let identifier = action
            .get("Identifier")
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        if !identifiers.insert(identifier) {
            return Err("Two actions of the flow content carry the same Identifier".to_string());
        }
    }

    let start_action = document
        .get("StartAction")
        .and_then(::serde_json::Value::as_str)
        .ok_or_else(|| "The flow content's StartAction must be an action identifier".to_string())?;
    if !identifiers.contains(start_action) {
        return Err("The flow content's StartAction must name one of its actions".to_string());
    }

    Ok(())
}

/// The JSON kind of a parsed content, for the problem messages above.
fn json_kind(value: &::serde_json::Value) -> &'static str {
    match value {
        ::serde_json::Value::Null => "null",
        ::serde_json::Value::Bool(_) => "a boolean",
        ::serde_json::Value::Number(_) => "a number",
        ::serde_json::Value::String(_) => "a string",
        ::serde_json::Value::Array(_) => "an array",
        ::serde_json::Value::Object(_) => "an object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document of the flow language is accepted and anything else is refused, with the
    /// problem reported in words of its own.
    ///
    /// The rows walk the document's own structure: each required member of
    /// [`FLOW_DOCUMENT_MEMBERS`] left out in turn, each required member of
    /// [`FLOW_ACTION_MEMBERS`] left out of an action, an `Actions` of the wrong kind and an
    /// empty one, a repeated identifier, a `StartAction` naming no action, and the forms a
    /// content can fail to be JSON or an object in.
    #[test]
    fn only_a_document_of_the_flow_language_is_accepted() {
        let action = r#"{"Identifier":"a1","Type":"DisconnectParticipant"}"#;
        let cases: Vec<(&str, String, bool)> = vec![
            (
                "the smallest document there is",
                format!(r#"{{"Version":"2019-10-30","StartAction":"a1","Actions":[{action}]}}"#),
                true,
            ),
            (
                "two actions and metadata",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Identifier":"a1","Type":"MessageParticipant","Transitions":{"NextAction":"a2"}},{"Identifier":"a2","Type":"DisconnectParticipant"}],"Metadata":{"x":1}}"#.to_string(),
                true,
            ),
            ("not JSON at all", "this is not a flow".to_string(), false),
            ("a truncated object", r#"{"Version":"#.to_string(), false),
            ("a JSON array", "[]".to_string(), false),
            ("a JSON string", "\"flow\"".to_string(), false),
            ("an empty object", "{}".to_string(), false),
            (
                "no Version",
                format!(r#"{{"StartAction":"a1","Actions":[{action}]}}"#),
                false,
            ),
            (
                "no StartAction",
                format!(r#"{{"Version":"2019-10-30","Actions":[{action}]}}"#),
                false,
            ),
            (
                "no Actions",
                r#"{"Version":"2019-10-30","StartAction":"a1"}"#.to_string(),
                false,
            ),
            (
                "an Actions that is not a list",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":{}}"#.to_string(),
                false,
            ),
            (
                "no actions at all",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[]}"#.to_string(),
                false,
            ),
            (
                "an action with no Identifier",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Type":"DisconnectParticipant"}]}"#.to_string(),
                false,
            ),
            (
                "an action with no Type",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Identifier":"a1"}]}"#
                    .to_string(),
                false,
            ),
            (
                "an action whose Identifier is empty",
                r#"{"Version":"2019-10-30","StartAction":"","Actions":[{"Identifier":"","Type":"DisconnectParticipant"}]}"#.to_string(),
                false,
            ),
            (
                "two actions under one identifier",
                format!(r#"{{"Version":"2019-10-30","StartAction":"a1","Actions":[{action},{action}]}}"#),
                false,
            ),
            (
                "a StartAction naming no action of the document",
                format!(
                    r#"{{"Version":"2019-10-30","StartAction":"nowhere","Actions":[{action}]}}"#
                ),
                false,
            ),
            (
                "a StartAction that is not a string",
                format!(r#"{{"Version":"2019-10-30","StartAction":7,"Actions":[{action}]}}"#),
                false,
            ),
        ];

        for (case, content, accepted) in cases {
            let problem = flow_content_problem(&content);
            assert_eq!(
                problem.is_ok(),
                accepted,
                "case {case:?}: expected accepted={accepted}, got {problem:?}"
            );
            if let Err(problem) = problem {
                assert!(
                    !problem.is_empty(),
                    "case {case:?}: a refusal reports a problem, got {problem:?}"
                );
            }
        }
    }

    /// The checksum is a function of the content bytes: the same content always checksums
    /// the same, a changed content always changes it, and the digest always has the form the
    /// modelled `FlowContentSha256` admits.
    #[test]
    fn the_checksum_follows_the_content() {
        let contents = [
            String::new(),
            "{}".to_string(),
            r#"{"Version":"2019-10-30"}"#.to_string(),
            "x".repeat(100_000),
        ];
        for content in &contents {
            let digest = flow_content_sha256(content);
            assert_eq!(
                digest,
                flow_content_sha256(content),
                "content {}: the same content checksums the same",
                content.len()
            );
            assert!(
                digest.len() == 64 && digest.chars().all(|c| c.is_ascii_alphanumeric()),
                "content {}: expected ^[a-zA-Z0-9]{{64}}$, got {digest:?}",
                content.len()
            );
            for other in &contents {
                assert_eq!(
                    digest == flow_content_sha256(other),
                    content == other,
                    "contents {} and {}: distinct contents checksum differently",
                    content.len(),
                    other.len()
                );
            }
        }
    }
}
