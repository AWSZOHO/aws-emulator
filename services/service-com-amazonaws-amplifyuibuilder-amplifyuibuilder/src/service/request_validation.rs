// SPDX-License-Identifier: CC0-1.0

//! The layer ahead of this endpoint's handlers that validates a request's JSON BODY against
//! the operation's modelled input, and the document it answers for a body it will not
//! accept.
//!
//! A value outside the value set an enumerated type declares, carried in a request's BODY,
//! is not refused by this service at all: the fronting layer validates the body against the
//! shape ahead of the code that owns the modelled errors, and answers its OWN document — an
//! untyped HTTP 400 that names no error type and carries no top-level message (so a client
//! reading one finds the status and an empty message), with the offending members described
//! under `errors`:
//!
//! ```json
//! HTTP/1.1 400 Bad Request
//!
//! {"errors":{"message":"One or more request parameters were not valid",
//!            "fields":{"<the input member the body is bound to>":{
//!                "message":"Could not match the intersection against every type. Issues: \
//!                           [{\"<dotted member path>\":{\"message\":\"should be one of the \
//!                           following; ['<admitted>']\",\"value\":\"<what was sent>\"}}]",
//!                "value":<that member exactly as the client sent it>}}}}
//! ```
//!
//! Everything fixed in it is a constant below. Everything variable comes from the request
//! and the model: the field key is the top-level input member the body is bound to, one
//! issue entry per offending member keyed by that member's full dotted path, the value it
//! carried, and the values the member's target enum declares.
//!
//! A member of the BODY's OWN shape — one the request carries directly on the member the
//! body is bound to, rather than inside a structure or a collection nested in it — is named
//! by a field of its own as well, keyed by its full dotted member path and carrying that
//! member's issue:
//!
//! ```json
//! {"errors":{"message":"One or more request parameters were not valid",
//!            "fields":{"<the input member the body is bound to>":{"message":"…","value":…},
//!                      "<that member>.<the offending member>":{
//!                          "message":"should be one of the following; ['<admitted>']",
//!                          "value":"<what was sent>"}}}}
//! ```
//!
//! which is the machine-readable half of the refusal: a client reads `errors.fields` to tell
//! WHICH input member was rejected, and the prose of a message cannot say it. A member
//! reached through a nested structure gets no such field — the recorded refusal of one
//! carries the bound member's field alone, describing the offending member inside its issues
//! text.
//!
//! The rule that PLACES a violation — which half of the request carried the refused value —
//! the walk that finds the violations, and the per-operation seam that can tell the two
//! halves apart are the shared ones ([`::service_common::front_door`]), which is also the
//! only layer where that rule can live: the service's refusal seam is handed the violations
//! alone, with no operation, so it cannot tell a body member from one bound to the URI,
//! while a door wrapped around ONE operation reads each violated member's binding off that
//! operation's own input schema. This module holds the two per-service halves: the DOCUMENT
//! this endpoint's layer answers (the shared wordings answer a code and a message, which
//! cannot state a body with neither), and the table of operations served behind the door.
//!
//! # What it answers for, and what it leaves behind the door
//!
//! Only a value outside an enum's value set. Every other class the walk reports — an absent
//! required member, a value outside a declared `@length` / `@range` / `@pattern` bound, a
//! repeated element — is left to the service behind the door, which states it in the
//! exception its model declares for an invalid input value, with AWS's constraint-violation
//! sentence ([`super::EmulatedService::override_refusal`]): nothing recorded shows how this
//! layer words those classes, and inventing a sentence for them would be a guess. A body
//! that breaks a class from each side is left whole to the service, so no refusal is stated
//! half in one voice and half in the other. A value the request carries OUTSIDE its body is
//! not a body rejection either, so it stays with the service too, whatever bound it broke.
//!
//! # Echoing the member
//!
//! A rejected field quotes the member the client sent, which is the request body itself for
//! the `@httpPayload` member of this service's operations. The only bodies of this service
//! that hold a `@sensitive` member are the two token bodies
//! (`smithy_query(query="shape",shape="ExchangeCodeForTokenRequestBody,RefreshTokenRequestBody")`),
//! and neither declares a member with a value set, so no rejection can name one and no
//! secret a caller sent is ever quoted back; a violation on a sensitive member is declined
//! here in any case.

use std::sync::Arc;

use ::service_common::front_door::FrontDoorTable;
use ::service_common::validation::SubmittedEcho;
use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use aws_smithy_types::body::SdkBody;
use serde_json::{Map, Value};
use smithy_server_runtime::OperationRoutingTable;

/// The member the rejected fields hang under, and the members inside it.
const ERRORS_MEMBER: &str = "errors";
const FIELDS_MEMBER: &str = "fields";
const MESSAGE_MEMBER: &str = "message";
const VALUE_MEMBER: &str = "value";

/// The sentence the document states for the request as a whole.
const PARAMETERS_NOT_VALID: &str = "One or more request parameters were not valid";

/// What a rejected field's own message states ahead of its issue array.
const ISSUES_PREFIX: &str = "Could not match the intersection against every type. Issues: ";

/// What one issue states ahead of the values its member admits.
const ONE_OF_PREFIX: &str = "should be one of the following; ";

/// The status this layer refuses a body it will not accept with — a constraint failure is a
/// 400, as it is in every protocol envelope — and the media type the document is served
/// under. The charset parameter and the validator this service's front door puts on every
/// response it serves are added by [`super::front_door::served`], through which this
/// response leaves like every other.
const REJECTED_STATUS: u16 = 400;
const JSON_MEDIA_TYPE: &str = "application/json";

/// The values a member admits, as an issue lists them: each quoted, in the order the model
/// declares them.
///
/// The recorded refusal carries a one-value set (`['DataStore']`), so the quoting and the
/// brackets are recorded; the separator between two values is not, and `, ` is this
/// emulator's reading of that one-element form.
fn admitted(allowed: &[String]) -> String {
    let listed: Vec<String> = allowed.iter().map(|value| format!("'{value}'")).collect();
    format!("[{}]", listed.join(", "))
}

/// The value the caller submitted for one refused member, as an issue quotes it: the
/// restored echo, which is the text as SENT, falling back to the one the violation itself
/// carries (the framework elides a long value there, so it is the second choice).
///
/// `None` when there is no value to quote — an absent member, or a value this walk cannot
/// render — in which case the refusal is left to the service behind the door rather than
/// stated without the value it is about.
fn submitted(violation: &Violation, echo: &SubmittedEcho) -> Option<String> {
    match echo {
        SubmittedEcho::Rendered(sent) => Some(sent.clone()),
        SubmittedEcho::Absent | SubmittedEcho::Unrendered => violation.value.clone(),
    }
}

/// What one issue states about the member it is about: the values that member admits, and
/// the value the caller sent for it — or `None` when the violation is not one this layer
/// words: not an enum's value set, or a value it may not quote (a `@sensitive` member's, or
/// one with no submitted value at all).
fn described(violation: &Violation, echo: &SubmittedEcho) -> Option<Value> {
    let ViolationKind::EnumValue(allowed) = &violation.kind else {
        return None;
    };
    if violation.sensitive {
        return None;
    }
    let sent = submitted(violation, echo)?;
    let mut described = Map::new();
    described.insert(
        MESSAGE_MEMBER.to_string(),
        Value::String(format!("{ONE_OF_PREFIX}{}", admitted(allowed))),
    );
    described.insert(VALUE_MEMBER.to_string(), Value::String(sent));
    Some(Value::Object(described))
}

/// The input member one violation sits under and the issue entry describing it, or `None`
/// when the violation is not one this layer words (see [`described`]).
fn issue<'v>(violation: &'v Violation, echo: &SubmittedEcho) -> Option<(&'v str, Value)> {
    let described = described(violation, echo)?;
    // A violation's dotted path starts at the top-level input member the whole subtree
    // hangs off, which is the field the document names.
    let member = violation.path.split('.').next()?;
    let mut entry = Map::new();
    entry.insert(violation.path.clone(), described);
    Some((member, Value::Object(entry)))
}

/// Whether `input_schema` binds `member` as the whole request body (`@httpPayload`), in
/// which case the body IS that member's value. Any other body member is one key of the body
/// object, which is where [`member_as_sent`] then reads it.
fn is_the_whole_body(input_schema: &Schema, member: &str) -> bool {
    input_schema.members().iter().any(|declared| {
        declared
            .member_name()
            .is_some_and(|name| path::member(name) == member)
            && declared.http_payload().is_some()
    })
}

/// The value the client sent for `member`, exactly as it arrived, or `None` when the body is
/// not readable as JSON — in which case the field states its issues without quoting the
/// member.
fn member_as_sent(member: &str, req: &RtRequest, input_schema: &Schema) -> Option<Value> {
    let body: Value = serde_json::from_slice(req.body().bytes()?).ok()?;
    if is_the_whole_body(input_schema, member) {
        return Some(body);
    }
    body.get(member).cloned()
}

/// The fields a refused body names for the offending members of the BODY's own shape: one
/// entry per violated member the request carries directly on the member the body is bound
/// to, keyed by that member's FULL dotted input member path and carrying the member's own
/// issue ([`described`]) — what it admits, and the value the caller sent for it.
///
/// Recorded behaviour, and the machine-readable half of the refusal: a client (and the
/// Amplify Studio console) reads `errors.fields` to tell WHICH input member was rejected,
/// which the prose of a message cannot say. A member reached THROUGH a nested structure or a
/// collection inside the body is not named here — the recorded refusal of such a member
/// carries the field of the member the body is bound to and nothing else, and describes the
/// offending member inside that field's issues text instead ([`document`]).
fn offending_members(
    refused: &[(Violation, SubmittedEcho)],
    input_schema: &Schema,
) -> Map<String, Value> {
    let mut fields = Map::new();
    for (violation, echo) in refused {
        if !is_a_member_of_the_body(input_schema, &violation.path) {
            continue;
        }
        if let Some(described) = described(violation, echo) {
            fields.insert(violation.path.clone(), described);
        }
    }
    fields
}

/// Whether `violation_path` names a member of the BODY's own shape rather than one reached
/// through something inside it: the member the body is bound to, then one member name, and
/// nothing further (`formToCreate.formActionType`, but not
/// `codegenJobToCreate.renderConfig.react.module`).
fn is_a_member_of_the_body(input_schema: &Schema, violation_path: &str) -> bool {
    let mut segments = violation_path.split('.');
    let Some(bound) = segments.next() else {
        return false;
    };
    segments.next().is_some()
        && segments.next().is_none()
        && is_the_whole_body(input_schema, bound)
}

/// The document this layer answers for `refused`, or `None` when the refusal is not one it
/// words.
///
/// It is one of these rejections as a WHOLE or not at all: a body that also breaks a class
/// this layer does not word is left to the service behind the door entire, rather than
/// reporting half of itself in each voice.
fn document(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    input_schema: &Schema,
) -> Option<Value> {
    // One entry per field, in the order the walk found the first violation of each, so a
    // field's issues read in the order its members were visited.
    let mut rejected: Vec<(&str, Vec<Value>)> = Vec::new();
    for (violation, echo) in refused {
        let (member, issue) = issue(violation, echo)?;
        match rejected.iter_mut().find(|(name, _)| *name == member) {
            Some((_, issues)) => issues.push(issue),
            None => rejected.push((member, vec![issue])),
        }
    }
    if rejected.is_empty() {
        return None;
    }

    let mut fields = Map::new();
    for (member, issues) in rejected {
        // The issue array is carried as TEXT inside the field's message, so it is
        // serialized here — compactly, as this layer states it.
        let issues = serde_json::to_string(&Value::Array(issues)).ok()?;
        let mut field = Map::new();
        field.insert(
            MESSAGE_MEMBER.to_string(),
            Value::String(format!("{ISSUES_PREFIX}{issues}")),
        );
        if let Some(sent) = member_as_sent(member, req, input_schema) {
            field.insert(VALUE_MEMBER.to_string(), sent);
        }
        fields.insert(member.to_string(), Value::Object(field));
    }
    // Beside the field of the member the body is bound to, each offending member of that
    // member's OWN shape is named by its full dotted path ([`offending_members`]).
    fields.extend(offending_members(refused, input_schema));
    let mut errors = Map::new();
    errors.insert(
        MESSAGE_MEMBER.to_string(),
        Value::String(PARAMETERS_NOT_VALID.to_string()),
    );
    errors.insert(FIELDS_MEMBER.to_string(), Value::Object(fields));
    let mut document = Map::new();
    document.insert(ERRORS_MEMBER.to_string(), Value::Object(errors));
    Some(Value::Object(document))
}

/// How this endpoint's layer answers a body it refused
/// ([`::service_common::front_door::BodyAnswer`]): the status, the JSON media type and the
/// `errors` document as the whole body — so the answer names no error type and carries no
/// top-level message. `None` leaves the request to the service behind the door.
pub fn answer(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    input_schema: &'static Schema,
) -> Option<RtResponse> {
    let document = document(refused, req, input_schema)?;
    let body = serde_json::to_vec(&document).ok()?;
    let mut response = RtResponse::new(
        StatusCode::try_from(REJECTED_STATUS).expect("the status is a valid constant"),
        SdkBody::from(body),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_MEDIA_TYPE);
    Some(response)
}

/// Every modelled operation of this service, each wrapped in the shared front door and keyed
/// by its own modelled name (which [`FrontDoorTable`] reads off the operation), so the rule
/// is applied by ONE code path rather than per operation.
///
/// The service holds this table and serves every request through it
/// ([`super::EmulatedService::override_operation`], by way of
/// [`super::untyped_errors::UntypedErrorOperation`], which finishes each response the way
/// this service answers every one of them).
///
/// An operation that binds nothing to its body — a read whose only members are its path
/// labels — simply never has a body violation to find, which the door reads off its input
/// schema, so it is served here too and nothing has to decide which operations to list.
pub fn table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut door = FrontDoorTable::answering(answer);
    door.serve(crate::ops::create_component::CreateComponent::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::create_form::CreateForm::new(Arc::clone(engine)))
    .serve(crate::ops::create_theme::CreateTheme::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::delete_component::DeleteComponent::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::delete_form::DeleteForm::new(Arc::clone(engine)))
    .serve(crate::ops::delete_theme::DeleteTheme::new(Arc::clone(
        engine,
    )))
    .serve(
        crate::ops::exchange_code_for_token::ExchangeCodeForToken::new(Arc::clone(engine)),
    )
    .serve(crate::ops::export_components::ExportComponents::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::export_forms::ExportForms::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::export_themes::ExportThemes::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::get_codegen_job::GetCodegenJob::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::get_component::GetComponent::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::get_form::GetForm::new(Arc::clone(engine)))
    .serve(crate::ops::get_metadata::GetMetadata::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::get_theme::GetTheme::new(Arc::clone(engine)))
    .serve(crate::ops::list_codegen_jobs::ListCodegenJobs::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::list_components::ListComponents::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::list_forms::ListForms::new(Arc::clone(engine)))
    .serve(crate::ops::list_tags_for_resource::ListTagsForResource::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::list_themes::ListThemes::new(Arc::clone(engine)))
    .serve(crate::ops::put_metadata_flag::PutMetadataFlag::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::refresh_token::RefreshToken::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::start_codegen_job::StartCodegenJob::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::tag_resource::TagResource::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::untag_resource::UntagResource::new(Arc::clone(
        engine,
    )))
    .serve(crate::ops::update_component::UpdateComponent::new(
        Arc::clone(engine),
    ))
    .serve(crate::ops::update_form::UpdateForm::new(Arc::clone(engine)))
    .serve(crate::ops::update_theme::UpdateTheme::new(Arc::clone(
        engine,
    )));
    door.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path` holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// An out-of-enum violation at `path`, against the value set `allowed`, paired with the
    /// echo the walk restores for it.
    fn out_of_enum(path: &str, allowed: &[&str], value: &str) -> (Violation, SubmittedEcho) {
        (
            violation(
                path,
                ViolationKind::EnumValue(allowed.iter().map(|v| v.to_string()).collect()),
                Some(value),
            ),
            SubmittedEcho::Rendered(value.to_string()),
        )
    }

    /// The request the rejection answers, carrying `body`.
    fn request(body: &'static str) -> RtRequest {
        RtRequest::try_from(
            ::http::Request::builder()
                .method("POST")
                .uri("/app/d1234abcd/environment/staging/codegen-jobs")
                .body(SdkBody::from(body))
                .expect("a well-formed request"),
        )
        .expect("a runtime-api request")
    }

    /// The input schema of a real operation of this service, which binds one member as the
    /// whole body and two as path labels.
    fn input_schema() -> &'static Schema {
        <crate::ops::start_codegen_job::StartCodegenJob<engine::InMemoryEngine> as ::smithy_server_runtime::Operation>::INPUT_SCHEMA
    }

    /// The document built for `refused`, against a request carrying `body`.
    fn document_for(refused: &[(Violation, SubmittedEcho)], body: &'static str) -> Value {
        document(refused, &request(body), input_schema()).expect("a rejection document")
    }

    /// The issue array a field's message carries, parsed out of that message.
    fn issues(document: &Value, field: &str) -> Value {
        let message = document["errors"]["fields"][field]["message"]
            .as_str()
            .unwrap_or_else(|| panic!("field {field:?} must carry a message: {document:?}"));
        let array = message
            .strip_prefix(ISSUES_PREFIX)
            .unwrap_or_else(|| panic!("field {field:?} must state the issues: {message:?}"));
        serde_json::from_str(array).expect("the issues are JSON")
    }

    /// One enum member of the body, over the members and value sets the model declares: the
    /// document names the input member the body is bound to, and states one issue keyed by
    /// the member's dotted path, carrying what was sent and what is admitted.
    #[test]
    fn a_body_value_outside_its_enum_is_rejected_by_field_and_path() {
        // (case, dotted path, the values the target enum declares, what was sent)
        let rows: [(&str, &str, &[&str], &str); 5] = [
            (
                "a one-value enum",
                "codegenJobToCreate.genericDataSchema.dataSourceType",
                &["DataStore"],
                "Relational",
            ),
            (
                "a two-value enum one level deeper",
                "codegenJobToCreate.renderConfig.react.module",
                &["es2020", "esnext"],
                "commonjs",
            ),
            (
                "a three-value enum",
                "codegenJobToCreate.renderConfig.react.script",
                &["jsx", "tsx", "js"],
                "vue",
            ),
            (
                "another operation's payload member",
                "formToCreate.formActionType",
                &["create", "update"],
                "destroy",
            ),
            (
                // A map entry contributes its key and the collection step to the path
                // (`aws_smithy_schema_server::constraints::path`), so a model's field
                // inside `genericDataSchema.models` is named through both.
                "a member reached through two map entries",
                "codegenJobToCreate.genericDataSchema.models.Note.member.fields.id.member.dataType",
                // `CodegenGenericDataFieldDataType`
                // (`smithy_query(query="shape",shape="CodegenGenericDataFieldDataType")`).
                &[
                    "ID", "String", "Int", "Float", "AWSDate", "AWSTime", "AWSDateTime",
                    "AWSTimestamp", "AWSEmail", "AWSURL", "AWSIPAddress", "Boolean", "AWSJSON",
                    "AWSPhone", "Enum", "Model", "NonModel",
                ],
                "Decimal",
            ),
        ];

        for (case, path, allowed, sent) in rows {
            let document = document_for(&[out_of_enum(path, allowed, sent)], "{}");
            let field = path.split('.').next().expect("a field");
            assert_eq!(
                document["errors"][MESSAGE_MEMBER],
                Value::String(PARAMETERS_NOT_VALID.to_string()),
                "case {case:?}: the document must state the fixed sentence, got {document:?}"
            );
            let quoted: Vec<String> = allowed.iter().map(|value| format!("'{value}'")).collect();
            let expected = serde_json::json!([{
                path: {
                    "message": format!("should be one of the following; [{}]", quoted.join(", ")),
                    "value": sent,
                }
            }]);
            let actual = issues(&document, field);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the issues {expected:?}, got {actual:?}"
            );
        }
    }

    /// Several rejected members: one issue each, grouped under the field they sit under, in
    /// the order they were found.
    #[test]
    fn every_rejected_member_is_one_issue_under_its_field() {
        let document = document_for(
            &[
                out_of_enum(
                    "codegenJobToCreate.renderConfig.react.module",
                    &["es2020", "esnext"],
                    "commonjs",
                ),
                out_of_enum(
                    "codegenJobToCreate.genericDataSchema.dataSourceType",
                    &["DataStore"],
                    "Relational",
                ),
            ],
            "{}",
        );
        let actual = issues(&document, "codegenJobToCreate");
        let paths: Vec<String> = actual
            .as_array()
            .expect("an array")
            .iter()
            .map(|issue| {
                issue
                    .as_object()
                    .expect("an object")
                    .keys()
                    .next()
                    .expect("a key")
                    .clone()
            })
            .collect();
        assert_eq!(
            paths,
            vec![
                "codegenJobToCreate.renderConfig.react.module".to_string(),
                "codegenJobToCreate.genericDataSchema.dataSourceType".to_string(),
            ],
            "both members must be stated, in the order they were found, got {actual:?}"
        );
        let fields = document["errors"][FIELDS_MEMBER]
            .as_object()
            .expect("the fields");
        assert_eq!(
            fields.len(),
            1,
            "both members sit under one field, got {fields:?}"
        );
    }

    /// The issue array is compact: no space after a separator.
    #[test]
    fn the_issue_array_is_compact() {
        let document = document_for(
            &[out_of_enum(
                "codegenJobToCreate.genericDataSchema.dataSourceType",
                &["DataStore"],
                "Relational",
            )],
            "{}",
        );
        let message = document["errors"]["fields"]["codegenJobToCreate"]["message"]
            .as_str()
            .expect("a message");
        let array = message.strip_prefix(ISSUES_PREFIX).expect("the issues");
        assert!(
            !array.contains(", \"") && !array.contains(": "),
            "the issue array must be compact, got {array:?}"
        );
    }

    /// What this layer does NOT word, and so leaves to the service behind the door: another
    /// violation class, a value it may not quote, a class beside an enum one, and no
    /// violation at all.
    #[test]
    fn only_an_enum_violation_is_answered_here() {
        let enum_in_body = out_of_enum(
            "codegenJobToCreate.genericDataSchema.dataSourceType",
            &["DataStore"],
            "Relational",
        );
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            ("no violation at all", vec![]),
            (
                "a @length bound",
                vec![(
                    violation(
                        "componentToCreate.name",
                        ViolationKind::MaxLength(255),
                        Some("n"),
                    ),
                    SubmittedEcho::Rendered("n".to_string()),
                )],
            ),
            (
                "an absent required member",
                vec![(
                    violation(
                        "componentToCreate.name",
                        ViolationKind::MissingRequiredMember,
                        None,
                    ),
                    SubmittedEcho::Absent,
                )],
            ),
            (
                "a @pattern",
                vec![(
                    violation(
                        "appId",
                        ViolationKind::Pattern("^d[a-z0-9]+$".to_string()),
                        Some("NotAnAppId"),
                    ),
                    SubmittedEcho::Rendered("NotAnAppId".to_string()),
                )],
            ),
            ("an enum violation beside another class", {
                vec![
                    enum_in_body.clone(),
                    (
                        violation("appId", ViolationKind::MaxLength(20), Some("d")),
                        SubmittedEcho::Rendered("d".to_string()),
                    ),
                ]
            }),
            ("a @sensitive member", {
                let (violation, _) = enum_in_body.clone();
                vec![(
                    Violation {
                        sensitive: true,
                        value: None,
                        ..violation
                    },
                    SubmittedEcho::Unrendered,
                )]
            }),
            ("a value with nothing submitted to quote", {
                let (violation, _) = enum_in_body.clone();
                vec![(
                    Violation {
                        value: None,
                        ..violation
                    },
                    SubmittedEcho::Unrendered,
                )]
            }),
        ];

        for (case, refused) in rows {
            let answered = document(&refused, &request("{}"), input_schema());
            assert!(
                answered.is_none(),
                "case {case:?}: must be left to the service behind the door, got {answered:?}"
            );
        }
    }

    /// The member the field quotes is the one the client sent: for the `@httpPayload` member
    /// of this operation, the whole body.
    #[test]
    fn the_field_quotes_the_member_as_sent() {
        let sent = r#"{"renderConfig":{"react":{"module":"esnext"}},"genericDataSchema":{"dataSourceType":"Relational"}}"#;
        let document = document_for(
            &[out_of_enum(
                "codegenJobToCreate.genericDataSchema.dataSourceType",
                &["DataStore"],
                "Relational",
            )],
            sent,
        );
        assert_eq!(
            document["errors"]["fields"]["codegenJobToCreate"][VALUE_MEMBER],
            serde_json::from_str::<Value>(sent).expect("JSON"),
            "the member must be quoted as sent, got {document:?}"
        );
        for member in ["__type", MESSAGE_MEMBER, "Message", "code", "Code"] {
            assert!(
                document.get(member).is_none(),
                "the document must carry no top-level {member:?}, got {document:?}"
            );
        }
    }

    /// The response the layer answers: the status, the JSON media type, and the document as
    /// the whole body.
    #[test]
    fn the_answer_is_the_document_at_the_refusal_status() {
        let refused = [out_of_enum(
            "codegenJobToCreate.genericDataSchema.dataSourceType",
            &["DataStore"],
            "Relational",
        )];
        let answered = answer(&refused, &request("{}"), input_schema()).expect("an answer");
        assert_eq!(
            answered.status().as_u16(),
            REJECTED_STATUS,
            "the refusal status must be {REJECTED_STATUS}, got {}",
            answered.status().as_u16()
        );
        assert_eq!(
            answered.headers().get("content-type"),
            Some(JSON_MEDIA_TYPE),
            "the document must declare the JSON media type, got {:?}",
            answered.headers().get("content-type")
        );
        assert_eq!(
            answered.headers().get("x-amzn-errortype"),
            None,
            "the refusal must name no error type, got {:?}",
            answered.headers().get("x-amzn-errortype")
        );
        let body: Value =
            serde_json::from_slice(answered.body().bytes().expect("bytes")).expect("JSON");
        assert_eq!(
            body["errors"][MESSAGE_MEMBER],
            Value::String(PARAMETERS_NOT_VALID.to_string()),
            "the body must be the document, got {body:?}"
        );
    }

    /// The `@httpPayload` member is the whole body; any other body member is one of its
    /// keys. Read off the operation's own input schema, so the model decides.
    #[test]
    fn the_payload_member_is_the_whole_body() {
        let schema = input_schema();
        for (case, member, whole) in [
            ("the payload member", "codegenJobToCreate", true),
            ("a path label", "appId", false),
            ("another path label", "environmentName", false),
            ("a query parameter", "clientToken", false),
            ("a member this operation does not declare", "nope", false),
        ] {
            assert_eq!(
                is_the_whole_body(schema, member),
                whole,
                "case {case:?}: expected the whole body={whole}"
            );
        }
    }

    /// Which violated member gets a field of its OWN: one the request carries directly on
    /// the member the body is bound to, and no other — the rows differ along the DEPTH of the
    /// path, which half of the request carries it, and whether the first segment is the bound
    /// member at all.
    #[test]
    fn only_a_member_of_the_bodys_own_shape_is_named_by_its_path() {
        let schema = input_schema();
        for (case, violated, named) in [
            ("a member of the body's own shape", "codegenJobToCreate.renderConfig", true),
            (
                "a member of a nested structure",
                "codegenJobToCreate.renderConfig.react.module",
                false,
            ),
            (
                "a member reached through a map entry",
                "codegenJobToCreate.genericDataSchema.models.Note.member.fields",
                false,
            ),
            ("the bound member itself", "codegenJobToCreate", false),
            ("a path label", "appId", false),
            ("a member of something the body is not bound to", "appId.nope", false),
            ("nothing at all", "", false),
        ] {
            let actual = is_a_member_of_the_body(schema, violated);
            assert_eq!(
                actual, named,
                "case {case:?} ({violated:?}): expected a field of its own = {named}, got \
                 {actual}"
            );
        }
    }

    /// A member of the body's own shape is named by its full dotted path, carrying what it
    /// admits and what was sent; a member reached through a nested structure is named only
    /// inside the bound member's issues text, so the document keys stay the bound member's.
    #[test]
    fn a_member_of_the_bodys_own_shape_is_a_field_of_its_own() {
        // (case, the violated path, the values it admits, what was sent, its own field)
        let rows: [(&str, &str, &[&str], &str, bool); 3] = [
            (
                "a two-value enum on the body itself",
                "codegenJobToCreate.autoGenerateForms",
                &["create", "update"],
                "destroy",
                true,
            ),
            (
                "a one-value enum of a nested structure",
                "codegenJobToCreate.genericDataSchema.dataSourceType",
                &["DataStore"],
                "Relational",
                false,
            ),
            (
                "an enum reached through a map entry",
                "codegenJobToCreate.genericDataSchema.models.Note.member.fields.id.member\
                 .dataType",
                &["ID", "String"],
                "Decimal",
                false,
            ),
        ];

        for (case, violated, allowed, sent, own) in rows {
            let refused = [out_of_enum(violated, allowed, sent)];
            let document = document_for(&refused, "{}");
            let fields = document["errors"][FIELDS_MEMBER]
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected the fields: {document:?}"));
            assert_eq!(
                fields.contains_key(violated),
                own,
                "case {case:?}: expected a field keyed {violated:?} = {own}, got {fields:?}"
            );
            if own {
                let quoted: Vec<String> =
                    allowed.iter().map(|value| format!("'{value}'")).collect();
                assert_eq!(
                    fields[violated],
                    serde_json::json!({
                        MESSAGE_MEMBER: format!("{ONE_OF_PREFIX}[{}]", quoted.join(", ")),
                        VALUE_MEMBER: sent,
                    }),
                    "case {case:?}: the member's own field must state what it admits and what \
                     was sent, got {:?}",
                    fields[violated]
                );
            }
            // The bound member's field is there either way, with the issue inside it.
            assert!(
                fields.contains_key("codegenJobToCreate"),
                "case {case:?}: the bound member's field must stand, got {fields:?}"
            );
        }
    }
}
