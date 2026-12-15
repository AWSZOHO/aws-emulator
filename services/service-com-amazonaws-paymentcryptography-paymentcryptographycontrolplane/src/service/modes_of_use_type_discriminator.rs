// SPDX-License-Identifier: CC0-1.0

//! The type discriminator a served `KeyModesOfUse` object carries, which this crate's
//! checked-in Smithy model declares no member for.
//!
//! # The gap this closes
//!
//! `KeyModesOfUse` declares nine `PrimitiveBoolean` members and nothing else
//! (`smithy_query(query="shape",shape="KeyModesOfUse",
//! model_path="services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/smithy-model/com-amazonaws-paymentcryptography-paymentcryptographycontrolplane.json")`),
//! while every answer this control plane serializes that structure in carries a tenth
//! member beside those flags: the member an AWS JSON document names a structure's own
//! shape by, holding the fully qualified id of the structure this service resolves the
//! modes of use to. It is fixed text identifying a SHAPE — the same string for every key,
//! every operation and every caller — rather than anything derived from a request or from
//! stored state.
//!
//! A client that keys off that member — a deserializer that branches on it, or anything
//! that round-trips a document and compares it — otherwise reads a modes-of-use object AWS
//! never writes.
//!
//! # The rule
//!
//! WHEREVER a body this service answers serializes a modes-of-use object, that object
//! carries the discriminator beside the modelled flags. The rule is the SHAPE's, not one
//! operation's, so it is stated over the whole document rather than per answer: the key a
//! create, a read, a usage change, a scheduled deletion or a restore answers, the summary
//! each entry of a list page carries, and any member of either that nests one.
//!
//! An object that already carries the member keeps the value it carries, so a model
//! refreshed to declare the member leaves this rewrite writing nothing, and rewriting
//! twice rewrites once.
//!
//! # Why it is written here
//!
//! A member the model declares nowhere cannot be a field of a generated shape
//! (`smithy_macros::smithy` refuses a field no Smithy member backs), so neither a handler
//! nor the schema serializer in this crate can write it; the serializer that renders the
//! body is the framework's, in the agent-immutable `vendor/` tree. It is therefore written
//! over the rendered body, at the one seam this service owns over every answer it writes —
//! its operation wrapper in [`super`] — beside the rule that owns which member a FAILURE
//! body carries its text in ([`super::message_member`]).
//!
//! That seam is also the one a model refresh cannot take back: `src/ops/types/` is rendered
//! from the model and rewritten whole by the next refresh, so a rule stated there is lost
//! with it, while this file is one the generator does not write.
//!
//! The rewrite ITSELF is not this module's: the body is read and written back value by
//! value through the shared plumbing every service whose wire carries an unmodelled member
//! uses ([`::service_common::success_body_members`]), so every value the renderer wrote —
//! each timestamp's own digits above all — is written back byte for byte, and a response
//! this rule owns nothing about (a failure, a streamed body, an answer carrying no modes of
//! use) is left exactly as the renderer wrote it. What it does not preserve is the ORDER of
//! the members of each object it rewrites, which carries no meaning on this protocol.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::serde_json::value::RawValue;
use ::service_common::success_body_members::{raw_value, with_rewritten_success_body, RawObject};
use ::std::collections::BTreeMap;

/// The member every body that reports a key's modes of use carries them under:
/// `KeyAttributes$KeyModesOfUse`, which carries no `@jsonName`, so it goes on the wire
/// under its Smithy name.
const MODES_OF_USE_MEMBER: &str = "KeyModesOfUse";

/// The member an AWS JSON document names a structure's own shape by.
const SHAPE_DISCRIMINATOR: &str = "__type";

/// The fully qualified id of the structure this service resolves the modes of use to —
/// `com.amazonaws.magnus#KeyModesOfUse`, fixed text naming a shape — written as the JSON
/// string the member holds on the wire, so the value is inserted as the bytes it is read
/// as rather than re-rendered per answer.
const MODES_OF_USE_SHAPE_ID_JSON: &str = "\"com.amazonaws.magnus#KeyModesOfUse\"";

/// The first byte of `value`, which is what says whether it is a JSON object or array.
fn opening_byte(value: &RawValue) -> Option<u8> {
    value.get().trim_start().bytes().next()
}

/// `modes` as this service serializes a modes-of-use object — the discriminator beside the
/// members it already carries — or `None` when this rule owns nothing about it: a value
/// that is not a JSON object, or one that already names its shape.
fn discriminated_modes_of_use(modes: &RawValue) -> Option<Vec<u8>> {
    let mut object: RawObject = ::serde_json::from_str(modes.get()).ok()?;
    if object.contains_key(SHAPE_DISCRIMINATOR) {
        return None;
    }
    object.insert(
        SHAPE_DISCRIMINATOR.to_string(),
        raw_value(MODES_OF_USE_SHAPE_ID_JSON.as_bytes())?,
    );
    ::serde_json::to_vec(&object).ok()
}

/// `value` with every modes-of-use object anywhere inside it discriminated, or `None` when
/// there is none to rewrite — in which case the caller writes the value's own bytes back.
fn discriminated_value(value: &RawValue) -> Option<Vec<u8>> {
    match opening_byte(value)? {
        b'{' => discriminated_object(value.get()),
        b'[' => discriminated_array(value.get()),
        // A scalar nests nothing, so nothing inside it can be a modes-of-use object.
        _ => None,
    }
}

/// `text`, one JSON object, with every modes-of-use object it carries or nests
/// discriminated, or `None` when it carries and nests none.
fn discriminated_object(text: &str) -> Option<Vec<u8>> {
    let object: RawObject = ::serde_json::from_str(text).ok()?;
    // The rewritten members, each as its own bytes, taken first so they outlive the object
    // that carries them.
    let rewritten: BTreeMap<String, Vec<u8>> = object
        .iter()
        .filter_map(|(member, value)| {
            let discriminated = if member == MODES_OF_USE_MEMBER {
                discriminated_modes_of_use(value)
            } else {
                discriminated_value(value)
            }?;
            Some((member.clone(), discriminated))
        })
        .collect();
    if rewritten.is_empty() {
        return None;
    }
    let mut discriminated = object;
    for (member, value) in &rewritten {
        discriminated.insert(member.clone(), raw_value(value)?);
    }
    ::serde_json::to_vec(&discriminated).ok()
}

/// `text`, one JSON array, with every modes-of-use object its elements carry or nest
/// discriminated — the list page's own entries above all — or `None` when they carry and
/// nest none.
fn discriminated_array(text: &str) -> Option<Vec<u8>> {
    let items: Vec<&RawValue> = ::serde_json::from_str(text).ok()?;
    // As above: the rewritten elements own their bytes, which the array then borrows.
    let rewritten: Vec<Option<Vec<u8>>> =
        items.iter().map(|item| discriminated_value(item)).collect();
    if rewritten.iter().all(Option::is_none) {
        return None;
    }
    let mut discriminated: Vec<&RawValue> = Vec::with_capacity(items.len());
    for (item, rewrite) in items.iter().zip(&rewritten) {
        discriminated.push(match rewrite {
            Some(bytes) => raw_value(bytes)?,
            None => item,
        });
    }
    ::serde_json::to_vec(&discriminated).ok()
}

/// `body` as this service sends it — every modes-of-use object in it naming its shape — or
/// `None` when this rule owns nothing about it: a body that is not a JSON object, one that
/// reports no modes of use at all, or one whose modes of use already name their shape.
#[must_use]
pub(super) fn served_success_body(body: &[u8]) -> Option<Vec<u8>> {
    let text = ::std::str::from_utf8(body).ok()?;
    discriminated_object(text)
}

/// `resp` as this service answers it: a success whose every modes-of-use object carries the
/// discriminator ([`served_success_body`]).
#[must_use]
pub(super) fn with_served_success_body(resp: RtResponse) -> RtResponse {
    with_rewritten_success_body(resp, served_success_body)
}

#[cfg(test)]
mod tests {
    //! The rewriting rule, driven on bodies built by hand. The wire behaviour it adds up
    //! to — what each served operation answers for a key of every family, over this
    //! service's own wire — is `tests/all/key_modes_of_use_discriminator.rs`.

    use super::*;
    use ::serde_json::Value;

    /// The shape id the discriminator names, as a client reads it out of the member.
    /// `the_discriminator_value_is_the_shape_id_as_json` pins it against what this module
    /// writes.
    const MODES_OF_USE_SHAPE_ID: &str = "com.amazonaws.magnus#KeyModesOfUse";

    /// The nine modelled flags of a modes-of-use object as a caller's key carries them,
    /// rendered the way the framework's serializer writes them: every member present,
    /// whether the request named it or not (each is `@default false`).
    const RENDERED_MODES: &str = r#"{"Encrypt":true,"Decrypt":true,"Wrap":false,"Unwrap":false,
        "Generate":false,"Sign":false,"Verify":false,"DeriveKey":false,"NoRestrictions":false}"#;

    /// `body` rewritten, as a JSON document.
    fn served(case: &str, body: &str) -> Value {
        let rewritten = served_success_body(body.as_bytes())
            .unwrap_or_else(|| panic!("case {case}: expected a rewritten body, got {body}"));
        ::serde_json::from_slice(&rewritten).expect("the rewritten body is JSON")
    }

    /// Every modes-of-use object `document` carries, with the path it sits at.
    fn modes_objects(path: &str, document: &Value) -> Vec<(String, Value)> {
        let mut found = Vec::new();
        match document {
            Value::Object(members) => {
                for (member, value) in members {
                    let child = format!("{path}.{member}");
                    if member == MODES_OF_USE_MEMBER {
                        found.push((child.clone(), value.clone()));
                    }
                    found.extend(modes_objects(&child, value));
                }
            }
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    found.extend(modes_objects(&format!("{path}[{index}]"), item));
                }
            }
            _ => {}
        }
        found
    }

    /// The JSON the member holds is the shape id this module names, so the two spellings
    /// cannot drift apart.
    #[test]
    fn the_discriminator_value_is_the_shape_id_as_json() {
        let parsed: Value =
            ::serde_json::from_str(MODES_OF_USE_SHAPE_ID_JSON).expect("the value is JSON");
        assert_eq!(
            parsed.as_str(),
            Some(MODES_OF_USE_SHAPE_ID),
            "the inserted value must be the shape id as a JSON string, got {parsed}"
        );
    }

    /// RULE: every modes-of-use object a body carries names its shape, wherever in the
    /// document it sits. The rows differ along where the object sits — a key's attributes,
    /// each entry of a list page, a body carrying several — and along how deeply it nests.
    #[test]
    fn every_modes_of_use_object_in_a_body_names_its_shape() {
        for (case, body, expected) in [
            (
                "a key's attributes",
                format!(
                    r#"{{"Key":{{"KeyArn":"a",
                        "KeyAttributes":{{"KeyModesOfUse":{RENDERED_MODES}}}}}}}"#
                ),
                1,
            ),
            (
                "a list page of two summaries",
                format!(
                    r#"{{"Keys":[{{"KeyArn":"a","KeyAttributes":{{"KeyModesOfUse":{RENDERED_MODES}}}}},
                        {{"KeyArn":"b","KeyAttributes":{{"KeyModesOfUse":{RENDERED_MODES}}}}}]}}"#
                ),
                2,
            ),
            (
                "an empty modes-of-use object, which the flags' defaults make possible",
                r#"{"Key":{"KeyAttributes":{"KeyModesOfUse":{}}}}"#.to_string(),
                1,
            ),
        ] {
            let answered = served(case, &body);
            let found = modes_objects("$", &answered);
            assert_eq!(
                found.len(),
                expected,
                "case {case}: expected {expected} modes-of-use objects, got {answered}"
            );
            for (path, modes) in found {
                assert_eq!(
                    modes.get(SHAPE_DISCRIMINATOR).and_then(Value::as_str),
                    Some(MODES_OF_USE_SHAPE_ID),
                    "case {case}: expected {path} to name its shape, got {modes}"
                );
            }
        }
    }

    /// RULE: the flags the renderer wrote are written back unchanged, and so is every other
    /// value in the body — a timestamp's own digits above all. The rows differ along the
    /// kind of value sitting beside the modes of use.
    #[test]
    fn every_value_the_body_already_carried_is_written_back_unchanged() {
        for (case, body, kept) in [
            (
                "a timestamp of many digits",
                format!(
                    r#"{{"Key":{{"CreateTimestamp":1794894495.9506013,
                        "KeyAttributes":{{"KeyModesOfUse":{RENDERED_MODES}}}}}}}"#
                ),
                "1794894495.9506013",
            ),
            (
                "a trailing zero a shorter rendering would drop",
                format!(
                    r#"{{"Key":{{"CreateTimestamp":1794894495.4231250,
                        "KeyAttributes":{{"KeyModesOfUse":{RENDERED_MODES}}}}}}}"#
                ),
                "1794894495.4231250",
            ),
            (
                "escaped text",
                format!(
                    r#"{{"Key":{{"KeyArn":"a \"quoted\" arn",
                        "KeyAttributes":{{"KeyModesOfUse":{RENDERED_MODES}}}}}}}"#
                ),
                r#"a \"quoted\" arn"#,
            ),
        ] {
            let rewritten = served_success_body(body.as_bytes())
                .unwrap_or_else(|| panic!("case {case}: expected a rewritten body"));
            let text = String::from_utf8(rewritten).expect("the rewritten body is text");
            assert!(
                text.contains(kept),
                "case {case}: expected {kept:?} written back unchanged, got {text}"
            );
            // And the flags themselves: each modelled member keeps the value it was
            // rendered with, beside the discriminator.
            let answered = served(case, &body);
            let modes = modes_objects("$", &answered)
                .pop()
                .unwrap_or_else(|| panic!("case {case}: expected a modes-of-use object"))
                .1;
            let rendered: Value =
                ::serde_json::from_str(RENDERED_MODES).expect("the rendered flags are JSON");
            for (member, flag) in rendered.as_object().expect("an object") {
                assert_eq!(
                    modes.get(member),
                    Some(flag),
                    "case {case}: expected {member} to keep {flag}, got {modes}"
                );
            }
        }
    }

    /// Nothing to rewrite: a body reporting no modes of use (every operation that answers
    /// no key), a modes-of-use value that is not an object, one already naming its shape,
    /// and a body that is not a JSON object at all.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        for (case, body) in [
            ("an alias answer", r#"{"Alias":{"AliasName":"alias/a","KeyArn":"a"}}"#),
            ("an empty answer", "{}"),
            ("a modes-of-use value that is not an object", r#"{"KeyModesOfUse":null}"#),
            (
                "modes of use already naming their shape",
                r#"{"Key":{"KeyAttributes":{"KeyModesOfUse":
                    {"__type":"com.amazonaws.magnus#KeyModesOfUse","Encrypt":true}}}}"#,
            ),
            ("not an object", "[]"),
            ("not JSON", "<Error/>"),
        ] {
            assert!(
                served_success_body(body.as_bytes()).is_none(),
                "case {case}: the body must be left alone"
            );
        }
    }

    /// A failure is never rewritten: its body is this service's own refusal, whose wording
    /// and members belong to the error path.
    #[test]
    fn a_failure_body_is_left_alone() {
        let refusal =
            format!(r#"{{"__type":"ValidationException","KeyModesOfUse":{RENDERED_MODES}}}"#);
        let resp = RtResponse::new(
            ::aws_smithy_runtime_api::http::StatusCode::try_from(400u16).expect("a status"),
            ::aws_smithy_types::body::SdkBody::from(refusal.clone()),
        );
        let answered = with_served_success_body(resp);
        assert_eq!(
            answered.body().bytes().expect("bytes"),
            refusal.as_bytes(),
            "a failure body must be byte-identical"
        );
    }

    /// RULE: rewriting is idempotent — a body that went through it once is left alone the
    /// second time, so the member can never be written twice or overwritten.
    #[test]
    fn rewriting_a_served_body_twice_rewrites_it_once() {
        let body =
            format!(r#"{{"Key":{{"KeyAttributes":{{"KeyModesOfUse":{RENDERED_MODES}}}}}}}"#);
        let once = served_success_body(body.as_bytes()).expect("the first rewrite");
        assert!(
            served_success_body(&once).is_none(),
            "a served body must be left alone, got {:?}",
            String::from_utf8_lossy(&once)
        );
    }
}
