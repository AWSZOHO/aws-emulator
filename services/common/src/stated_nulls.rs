// SPDX-License-Identifier: CC0-1.0

//! A member a request STATES WITH NULL, which is a member it does not state.
//!
//! # The rule this module implements
//!
//! A JSON body naming a member with `null` carries no value for it: AWS reads such a request
//! as one that left the member unstated, and refuses it for the member's ABSENCE — there is
//! no value to judge. The framework's codec reads it the other way: a scalar member is read
//! by its own leaf reader, which takes the null token for a value of the wrong type and
//! fails the whole read (`vendor/smithy-schema-server`'s JSON deserializer), so no member is
//! built and no violation names one. A request stating a required member with null therefore
//! reaches a service's pre-handler seam with NOTHING to decide on — the collecting walk
//! ([`crate::validation::refusing_violations`]) reports an empty list for a body the codec
//! could not read — and is answered by the framework rather than by the service.
//!
//! [`with_nulls_unstated`] closes that gap by UNSTATING those members: the request is rebuilt
//! without the members its body states as null, and the service reads that request. Nothing
//! here decides whether a member is required, what its absence means or how it is worded —
//! the rebuilt request goes through the same deserializer and the same constraint walk as any
//! other, so a member the model requires is reported absent by the framework's own machinery,
//! and one the model does not require is simply unset, which is what a null states for it.
//!
//! # What a null is read as, and where
//!
//! A member states a null wherever a record sits, so the rule holds at every depth of a
//! body: the members of the request, the members of a record nested under one, and the
//! members of every record a list or a map of them carries.
//!
//! What a JSON object IS — a record's members or a map's entries — the body alone does not
//! say, and this walk reads the body rather than the model, so a null is dropped in both. A
//! map entry is the case that makes that right as well as unavoidable: the codec reads a
//! null entry with the value's own leaf reader and fails the whole read, where a map whose
//! model does not declare it `@sparse` carries no null value at all, so an entry stated with
//! one is an entry that states nothing.
//!
//! A null ELEMENT of a list is left exactly as the caller sent it: an element is a value of
//! the collection and its position is part of what the request states, so dropping one would
//! renumber the elements after it.
//!
//! A body that is not a JSON object, one that states no null at all, and a request whose
//! body cannot be replayed are all handed on unchanged, so this module can only ever remove a
//! null.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;
use serde_json::{Map, Value};

/// The token a body states a member with nothing by. A body that does not carry it states no
/// member as null, so it is handed on without being read as a document at all — the ordinary
/// request, which every gated call pays for.
const NULL_TOKEN: &[u8] = b"null";

/// `req` with every member its body states as JSON `null` removed, at every depth of the
/// body, or `None` when it states none — in which case the request is read exactly as it
/// arrived.
#[must_use]
pub fn with_nulls_unstated(req: &RtRequest) -> Option<RtRequest> {
    let stated = req.body().bytes()?;
    if !stated.windows(NULL_TOKEN.len()).any(|at| at == NULL_TOKEN) {
        return None;
    }
    let mut members: Map<String, Value> = serde_json::from_slice(stated).ok()?;
    if !unstated_in_members(&mut members) {
        return None;
    }
    let mut rebuilt = req.try_clone()?;
    let body = Value::Object(members).to_string();
    // The declared length belongs to the body it declares, so a request carrying one carries
    // the rebuilt body's length.
    if rebuilt.headers().get("content-length").is_some() {
        rebuilt
            .headers_mut()
            .insert("content-length", body.len().to_string());
    }
    *rebuilt.body_mut() = SdkBody::from(body);
    Some(rebuilt)
}

/// Remove every member of `members` stated as null, and of every record nested under them;
/// `true` when any was removed.
///
/// `members` is a JSON object, which is a record's members or a map's entries — the body does
/// not say which, and both state nothing with a null (see the module header).
fn unstated_in_members(members: &mut Map<String, Value>) -> bool {
    let stated = members.len();
    members.retain(|_, value| !value.is_null());
    let mut unstated = members.len() != stated;
    for value in members.values_mut() {
        unstated |= unstated_in(value);
    }
    unstated
}

/// Remove every member stated as null from the records `value` holds — itself, if it is one,
/// and the elements or entries of a collection of them; `true` when any was removed.
///
/// The recursion follows the DOCUMENT the caller sent, so its depth is the body's own, which
/// the codec that parsed the body already bounded.
fn unstated_in(value: &mut Value) -> bool {
    match value {
        Value::Object(members) => unstated_in_members(members),
        Value::Array(elements) => elements.iter_mut().fold(false, |unstated, element| {
            unstated | unstated_in(element)
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request carrying `body` as its JSON payload, as a gate is handed it.
    fn request(body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.headers_mut()
            .insert("content-length", body.len().to_string());
        req
    }

    /// The body of `req` as text.
    fn body_of(req: &RtRequest) -> String {
        String::from_utf8(req.body().bytes().expect("a replayable body").to_vec())
            .expect("a UTF-8 body")
    }

    /// RULE: a member stated with null is removed from every JSON object of the body — a
    /// record's members and a map's entries alike — and every member stated with a value, and
    /// every element of a list, is kept exactly as sent.
    ///
    /// The rows differ along what the rule generalises over: the depth the null sits at, how
    /// many members state one, whether the object is carried directly or as an element of a
    /// list, whether it is a record or a map, and the forms that state no null at all.
    #[test]
    fn a_member_stated_with_null_is_removed_at_every_depth_and_the_rest_are_kept() {
        // (case, the body as sent, the body the request is read as)
        let rows: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "one member of the request stated null",
                r#"{"trackingId":null,"sessionId":"s"}"#,
                Some(r#"{"sessionId":"s"}"#),
            ),
            (
                "every member of the request stated null",
                r#"{"trackingId":null,"sessionId":null}"#,
                Some("{}"),
            ),
            (
                "a member of a nested record stated null",
                r#"{"metricAttribution":{"eventAttributionSource":null}}"#,
                Some(r#"{"metricAttribution":{}}"#),
            ),
            (
                "a member of a record carried as a list element",
                r#"{"items":[{"itemId":null,"properties":"{}"}]}"#,
                Some(r#"{"items":[{"properties":"{}"}]}"#),
            ),
            (
                "a member of the second record of a list",
                r#"{"items":[{"itemId":"i"},{"itemId":null}]}"#,
                Some(r#"{"items":[{"itemId":"i"},{}]}"#),
            ),
            (
                "a member of a record carried as a map value",
                r#"{"byKey":{"a":{"itemId":null}}}"#,
                Some(r#"{"byKey":{"a":{}}}"#),
            ),
            (
                "a member stated null three records deep",
                r#"{"a":{"b":[{"c":{"itemId":null}}]}}"#,
                Some(r#"{"a":{"b":[{"c":{}}]}}"#),
            ),
            (
                "an entry of a map stated null, which states nothing either",
                r#"{"byKey":{"k":null,"j":{"itemId":"i"}}}"#,
                Some(r#"{"byKey":{"j":{"itemId":"i"}}}"#),
            ),
            (
                "a null element of a list, which is a value rather than a member",
                r#"{"items":[null]}"#,
                None,
            ),
            (
                "a null element beside a record whose member states null",
                r#"{"items":[null,{"itemId":null}]}"#,
                Some(r#"{"items":[null,{}]}"#),
            ),
            (
                "no member stated null",
                r#"{"trackingId":"t","sessionId":"s"}"#,
                None,
            ),
            ("an empty body", "{}", None),
            (
                "a value whose text carries the token",
                r#"{"trackingId":"null-tracker"}"#,
                None,
            ),
            ("a body that is not an object", r#"["trackingId"]"#, None),
            ("a body that is not JSON at all", "not-json", None),
        ];

        for (case, sent, expected) in rows {
            let rebuilt = with_nulls_unstated(&request(sent));
            match expected {
                None => assert!(
                    rebuilt.is_none(),
                    "case {case:?}: expected the request to be read as it arrived, got {:?}",
                    rebuilt.as_ref().map(body_of)
                ),
                Some(expected) => {
                    let rebuilt = rebuilt.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the request to be rebuilt")
                    });
                    let body = body_of(&rebuilt);
                    assert_eq!(
                        body, expected,
                        "case {case:?}: expected {expected}, got {body}"
                    );
                    assert_eq!(
                        rebuilt.headers().get("content-length"),
                        Some(body.len().to_string().as_str()),
                        "case {case:?}: expected the rebuilt body's own length, got {body}"
                    );
                }
            }
        }
    }
}
