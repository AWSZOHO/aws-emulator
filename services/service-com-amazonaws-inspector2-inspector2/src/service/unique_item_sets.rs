// SPDX-License-Identifier: CC0-1.0

//! A list member the model declares `@uniqueItems` is a SET.
//!
//! # The rule
//!
//! `@uniqueItems` states that the member's elements are a set rather than a sequence: the
//! same element named twice is the same element, so a request that names it twice names it
//! once. AWS serves such a request — the answer reports the element once — rather than
//! refusing the call, because there is nothing about the request to refuse: a set holding one
//! element is exactly what the caller asked about.
//!
//! The framework's constraint walk reads the member the other way, as a sequence whose
//! elements have to differ, and refuses a repeated element with a `ValidationException`
//! before any handler runs. [`with_sets_collapsed`] closes that gap by reading the request
//! as the one it states: a repeated element is dropped, the first occurrence keeping its
//! place, and the request that reaches the deserializer, the constraint walk and the handler
//! is that one. Nothing else about the body is touched, so the only difference a caller can
//! observe is the one `@uniqueItems` declares.
//!
//! # Which members
//!
//! WHICH members are sets is read off the operation's own input schema — codegen attaches
//! `@uniqueItems` to the member that declares it — so the rule reaches whatever member of
//! whatever operation of this model declares the trait, under the KEY the codec resolves for
//! it (its `@jsonName` where it declares one, its own name otherwise). A member schema carries
//! its own traits and not the members of the shape it targets, so the members read are the
//! operation input's OWN: a set nested inside a structure keeps the framework's reading, which
//! is the depth this model declares none at. A set bound to the query string or to a header
//! rather than to the body keeps it too — this model binds none — since what is read here is
//! the body.
//!
//! A body that is not a JSON object, a member that is not an array, an array with no repeated
//! element, and a request whose body cannot be replayed are all handed on unchanged — this
//! module can only ever drop a repeat. Two elements are the same element when their JSON
//! renderings are, which is exact for the scalar elements this model's sets hold; a set of
//! structures, which this model declares none of, would need a canonicalising comparison
//! instead.

use ::aws_smithy_runtime_api::http::Request as WireRequest;
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::UniqueItemsTrait;
use ::aws_smithy_types::body::SdkBody;
use ::serde_json::{Map, Value};
use ::std::collections::HashSet;

/// `req` with every repeated element of a set member of `input_schema` dropped, or `None`
/// when the request states none — in which case it is served exactly as it arrived.
#[must_use]
pub(super) fn with_sets_collapsed(req: &WireRequest, input_schema: &Schema) -> Option<WireRequest> {
    // The SCHEMA is read first, and for an operation whose input declares no set member that
    // is the whole of this layer's work: the body is not read as a document at all.
    let set_members = set_members(input_schema);
    if set_members.is_empty() {
        return None;
    }
    let stated = req.body().bytes()?;
    let mut members: Map<String, Value> = ::serde_json::from_slice(stated).ok()?;
    let mut collapsed = false;
    for member in set_members {
        if let Some(Value::Array(elements)) = members.get_mut(&member) {
            let held = elements.len();
            // Membership through a SET of the elements' own renderings rather than a scan of
            // the ones kept: the member is bounded by the request body the endpoint admits
            // rather than by its modelled `@length` — the bound is checked after this — so a
            // scan per element would cost a caller one request and this emulator a quadratic
            // walk of it. The set grows with what it holds rather than being sized up front.
            let mut seen: HashSet<String> = HashSet::new();
            elements.retain(|element| seen.insert(element.to_string()));
            collapsed |= elements.len() != held;
        }
    }
    if !collapsed {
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

/// The members of `input_schema` the model declares `@uniqueItems`, each under the KEY the
/// body names it by.
///
/// The key is resolved the way this protocol's codec resolves one — the member's `@jsonName`
/// where it declares one, and its own name otherwise — so a member the model renames on the
/// wire is found under the name the request actually carries.
fn set_members(input_schema: &Schema) -> Vec<String> {
    input_schema
        .members()
        .iter()
        .filter(|member| {
            member
                .traits()
                .is_some_and(|traits| traits.get(&UniqueItemsTrait::TRAIT_ID).is_some())
        })
        .filter_map(|member| {
            member
                .json_name()
                .map(|name| name.value().to_string())
                .or_else(|| member.member_name().map(str::to_string))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request carrying `body` as its JSON payload, as the wrapper is handed it.
    fn request(body: &str) -> WireRequest {
        let mut req = WireRequest::new(SdkBody::from(body.to_string()));
        req.headers_mut()
            .insert("content-length", body.len().to_string());
        req
    }

    /// The body of `req` as text.
    fn body_of(req: &WireRequest) -> String {
        String::from_utf8(req.body().bytes().expect("a replayable body").to_vec())
            .expect("a UTF-8 body")
    }

    /// RULE: a repeated element of a member the model declares `@uniqueItems` is dropped, the
    /// first occurrence keeping its place, and every other part of the body is served exactly
    /// as it arrived.
    ///
    /// The rows span what the rule generalises over: how many times an element repeats, where
    /// the repeat sits, how many elements the member holds, a member with no repeat at all, a
    /// member that is not an array, a body carrying a member the schema does not declare a set,
    /// and the body forms this module hands on untouched.
    #[test]
    fn a_repeated_element_of_a_set_member_is_read_once() {
        // The one `@uniqueItems` member of this operation's input is `accountIds`.
        // Source: `smithy_query(query="shape", shape="AccountIdSet")`.
        let schema = crate::ops::types::BATCH_GET_ACCOUNT_STATUS_INPUT_SCHEMA;
        // (case, the body as sent, the body the request is read as)
        let rows: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "one element twice",
                r#"{"accountIds":["000000000000","000000000000"]}"#,
                Some(r#"{"accountIds":["000000000000"]}"#),
            ),
            (
                "one element four times",
                r#"{"accountIds":["1","1","1","1"]}"#,
                Some(r#"{"accountIds":["1"]}"#),
            ),
            (
                "a repeat before a distinct element, which keeps its place",
                r#"{"accountIds":["a","a","b"]}"#,
                Some(r#"{"accountIds":["a","b"]}"#),
            ),
            (
                "a repeat after a distinct element",
                r#"{"accountIds":["a","b","a"]}"#,
                Some(r#"{"accountIds":["a","b"]}"#),
            ),
            (
                "two elements each repeated",
                r#"{"accountIds":["a","b","a","b"]}"#,
                Some(r#"{"accountIds":["a","b"]}"#),
            ),
            (
                "distinct elements, which are already a set",
                r#"{"accountIds":["a","b"]}"#,
                None,
            ),
            ("one element", r#"{"accountIds":["a"]}"#, None),
            ("no element at all", r#"{"accountIds":[]}"#, None),
            ("the member absent", "{}", None),
            (
                "a member the schema declares no set, repeated",
                r#"{"other":["a","a"]}"#,
                None,
            ),
            (
                "a set member that is not an array",
                r#"{"accountIds":"000000000000"}"#,
                None,
            ),
            ("a body that is not an object", r#"["accountIds"]"#, None),
            ("a body that is not JSON at all", "not-json", None),
        ];

        for (case, sent, expected) in rows {
            let collapsed = with_sets_collapsed(&request(sent), schema);
            match expected {
                None => assert!(
                    collapsed.is_none(),
                    "case {case:?}: expected the request to be served as it arrived, got {:?}",
                    collapsed.as_ref().map(body_of)
                ),
                Some(expected) => {
                    let collapsed = collapsed.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the repeat to be read once")
                    });
                    let body = body_of(&collapsed);
                    assert_eq!(
                        body, expected,
                        "case {case:?}: expected {expected}, got {body}"
                    );
                    assert_eq!(
                        collapsed.headers().get("content-length"),
                        Some(body.len().to_string().as_str()),
                        "case {case:?}: expected the rebuilt body's own length, got {body}"
                    );
                }
            }
        }
    }

    /// RULE: which members are sets is read off the schema, so an operation whose input
    /// declares none has nothing collapsed however its body repeats.
    #[test]
    fn the_set_members_are_the_ones_the_schema_declares() {
        assert_eq!(
            set_members(crate::ops::types::BATCH_GET_ACCOUNT_STATUS_INPUT_SCHEMA),
            vec!["accountIds".to_string()],
            "the account-status read declares one set member"
        );
        assert!(
            set_members(crate::ops::types::LIST_FILTERS_INPUT_SCHEMA).is_empty(),
            "the filter listing declares none, got {:?}",
            set_members(crate::ops::types::LIST_FILTERS_INPUT_SCHEMA)
        );
    }
}
