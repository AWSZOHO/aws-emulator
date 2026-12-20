// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused before any handler ran.
//!
//! A modelled constraint is checked at the request boundary, so a value outside one never
//! reaches a handler: the framework's own walk collects the violations and asks this
//! service for the words (`Service::override_refusal`). The
//! envelope, the clause and every requirement sentence are the shared AWS rendering
//! (`service_common::validation_message`), so nothing about them is spelled twice; this
//! module decides only the three things that are this service's own:
//!
//! * the member is named as the REQUEST names it — the model's own member name
//!   ([`modelled_member_path`]), not the lowerCamel spelling the framework's walk builds
//!   its paths in. `ValidationExceptionField$Name` documents exactly that ("The member of
//!   the request that failed, as the request names it: FieldValues for a template field
//!   value, Layout, EmailTarget, Identifier, and so on",
//!   `smithy_query(query="shape",shape="ValidationExceptionField")`), and a message names
//!   the member the same way a field entry does;
//! * a clause states NO VALUE: the member and what it had to satisfy are the whole
//!   message, so a caller's own input is never echoed back into an error body. Only an
//!   ABSENT member keeps the `null` the framework writes for it, which is a fact of the
//!   request's shape rather than a value the caller sent;
//! * a `@pattern` requirement quotes the expression WITHOUT the `^`…`$` pair the model
//!   writes around it (`service_common::validation::unanchored`): what the service
//!   advertises is the expression, and the anchoring is how the model makes the match
//!   total.
//!
//! # The body such a refusal is carried in
//!
//! `ValidationException` carries three members, not one: `Message`, `Reason` (a
//! `ValidationExceptionReason`) and `FieldList` (a list of `ValidationExceptionField`,
//! documented as "Every field that failed, not just the first"), and the shape's docs say a
//! caller "branches on Reason, and where the rejection is attributable to particular fields
//! it reads FieldList rather than parsing Message"
//! (`smithy_query(query="shape",shape="ValidationException,ValidationExceptionField")`). So
//! a boundary refusal carries the same three members a refusal a handler raises carries
//! ([`crate::state::field_validation_failed`]).
//!
//! The framework's own pre-dispatch envelope can carry an error code and ONE message and
//! nothing else ([`smithy_server_runtime::Refused`]), so the seam that answers in the
//! modelled shape is an operation wrapper handed back from `Service::override_operation`:
//! [`ModelledValidation`] collects the violations with the framework's OWN deserializer and
//! constraint walk (`service_common::validation::refusing_violations`), so it cannot refuse
//! a different set of requests than the walk behind it, and serializes the model's
//! `ValidationException` through this service's own protocol. A request it does not refuse
//! is handed to the generated walk, which owns deserialize -> validate -> handle ->
//! serialize and every modelled error. `override_refusal` states the same message for
//! whatever still reaches it — a request whose routing key names no modelled operation —
//! so the wording is single-homed either way.

use std::marker::PhantomData;

use ::service_common::validation::{refusing_violations, unanchored};
use ::service_common::validation_message::{
    aws_validation_refusal_withholding_violations_with, requirement,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, Refusal, Refused, Service, Violation, ViolationKind,
};

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The HTTP status the modelled `ValidationException` declares — `@httpError 400`, which
/// every one of this service's operations declares it with
/// (`smithy_query(query="operation",operation="GetCampaignAssetExportTask")`: `errorKind`
/// `client`). Restated here because this module serializes that error itself rather than
/// returning it through an operation's error channel.
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The member path as the REQUEST names it, from the path a violation carries.
///
/// The framework's walk spells every member in lowerCamel (`campaignAssetExportTaskIdentifier`)
/// while this model declares every one of them in UpperCamel
/// (`CampaignAssetExportTaskIdentifier`), so each segment's first letter is raised and the
/// rest of it left exactly as the walk wrote it. A nested member and a list element keep
/// the traversal the walk reported — the enclosing members, the element's position and the
/// step into the collection, each spelled the same way
/// (`Entries.1.Member.SourceAssetTemplateIdentifier`).
///
/// Raising the first letter is this model's own spelling of a member and not a guess: the
/// model declares no member whose name begins with a lowercase letter and no `@jsonName`
/// that would re-spell one, so the lowerCamel path is the declared name with exactly that
/// one letter lowered. It declares no MAP shape either, so no segment of a path is a key
/// the caller chose, which is the one segment that must never be re-cased.
pub fn modelled_member_path(path: &str) -> String {
    path.split('.').map(raised).collect::<Vec<_>>().join(".")
}

/// One path segment with its first letter raised to the case this model spells a member
/// in. A segment that does not start with a lowercase letter — an element's position, a
/// member already spelled that way — is left exactly as the walk wrote it.
fn raised(segment: &str) -> String {
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) if first.is_ascii_lowercase() => {
            first.to_ascii_uppercase().to_string() + characters.as_str()
        }
        _ => segment.to_string(),
    }
}

/// `violation` restated about the member as the REQUEST names it
/// ([`modelled_member_path`]).
///
/// The only thing changed is the path: the clause, its requirement and the envelope around
/// it stay the shared rendering's, so a member named this way cannot drift into a second
/// wording of the same constraint.
fn as_named(violation: &Violation) -> Violation {
    Violation {
        path: modelled_member_path(&violation.path),
        ..violation.clone()
    }
}

/// Whether the clause for `violation` states no value at all.
///
/// Every value the caller submitted is withheld: the message is the member and the
/// requirement. An ABSENT member is the one exception — there is no submitted value to
/// withhold, and the `null` the framework states in its place reports the shape of the
/// request rather than anything the caller sent.
fn withholds_value(violation: &Violation) -> bool {
    !matches!(violation.kind, ViolationKind::MissingRequiredMember)
}

/// What this service answers a boundary constraint refusal with: the modelled
/// `ValidationException` code, and the AWS envelope over one clause per violation.
///
/// `None` for anything that is not a constraint refusal — an unauthenticated caller keeps
/// the framework's own 403 — and for a refusal carrying no violation at all.
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    constraint_message(violations).map(|message| Refused {
        code: ValidationException::shape_name().to_string(),
        message,
    })
}

/// The `Message` a refusal of `violations` carries: the AWS envelope
/// (`<N> validation error(s) detected: `) over one clause per violation, each naming the
/// member as the request names it and stating what it had to satisfy.
///
/// `None` for a refusal carrying no violation at all.
fn constraint_message(violations: &[Violation]) -> Option<String> {
    let named = Refusal::Invalid(violations.iter().map(as_named).collect());
    aws_validation_refusal_withholding_violations_with(&named, unanchored, withholds_value)
        .map(|refused| refused.message)
}

/// The modelled `ValidationException` for the constraints the framework found a request
/// violated: the envelope as `Message`, the class of failure as `Reason`, and one
/// `FieldList` entry per violation.
///
/// Every violation contributes an entry, because `FieldList` carries "every field that
/// failed, not just the first": the member as the request names it, the requirement it
/// broke, and the `ValidationExceptionFieldCode` naming that constraint class
/// ([`field_code`]). `Reason` is [`crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED`]
/// — every violation the boundary walk reports is attributable to a member of the request,
/// which is what that reason states.
///
/// `None` when there is nothing to state, so the generated walk answers instead.
pub fn boundary_exception(violations: &[Violation]) -> Option<ValidationException> {
    let message = constraint_message(violations)?;
    Some(ValidationException {
        message,
        reason: Some(crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(violations.iter().map(field).collect()),
    })
}

/// One failing member of the request, as `ValidationExceptionField` reports it.
fn field(violation: &Violation) -> ValidationExceptionField {
    ValidationExceptionField {
        name: modelled_member_path(&violation.path),
        // No `FieldId`: that member names a template FIELD inside `FieldValues`
        // (`ValidationExceptionField$FieldId` targets `TemplateFieldId`), and a modelled
        // constraint is broken by a member of the request itself.
        field_id: None,
        message: stated_requirement(violation),
        code: field_code(&violation.kind).map(str::to_string),
    }
}

/// The requirement half of a violation's clause — the `Member must …` sentence — with a
/// `@pattern` quoted the way this service quotes one ([`unanchored`]).
///
/// The sentence is the shared rendering's ([`requirement`]), so the words a `FieldList`
/// entry states and the words the `Message` states for one constraint are the same words.
fn stated_requirement(violation: &Violation) -> String {
    requirement(match &violation.kind {
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(pattern)),
        kind => kind.clone(),
    })
}

/// The `ValidationExceptionFieldCode` that names the constraint class `kind` broke, and
/// `None` for a class the model names no code for.
///
/// The codes are the model's own
/// (`smithy_query(query="shape",shape="ValidationExceptionFieldCode")`, restated as
/// [`crate::ops::types::VALIDATION_EXCEPTION_FIELD_CODE_VALUES`]): a value the declared
/// expression does not admit is a pattern mismatch, a value under or over a declared
/// `@length` is too short or too long, and a value the member will not take for any other
/// reason — outside an enumerated set, outside a `@range`, a repeated element — is an
/// invalid value. A member the request never carried is reported by `Reason` and by the
/// clause naming it, and the model has no code for absence, so none is invented for it.
fn field_code(kind: &ViolationKind) -> Option<&'static str> {
    Some(match kind {
        ViolationKind::Pattern(_) => "PATTERN_MISMATCH",
        ViolationKind::MinLength(_) => "VALUE_TOO_SHORT",
        ViolationKind::MaxLength(_) => "VALUE_TOO_LONG",
        ViolationKind::EnumValue(_)
        | ViolationKind::MinValue(_)
        | ViolationKind::MaxValue(_)
        | ViolationKind::UniqueItems => "INVALID_VALUE",
        _ => return None,
    })
}

/// Serves `O` through the modelled `ValidationException` when the request breaks a modelled
/// constraint, and hands every other request to the generated walk.
///
/// Generic over the OPERATION, not over this service: the input shape to read and the
/// schema to validate against are the operation's own, read off its `impl Operation`
/// (`O::INPUT_SCHEMA`, `O::NAME`) rather than spelled out here, so this front validates
/// exactly what the generated walk would and cannot drift from the model. One instance per
/// operation lives in `EmulatedService::validation_front`.
pub(crate) struct ModelledValidation<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for ModelledValidation<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            let protocol = svc.definition().wire_protocol(req).protocol();
            // Both refusal classes — a `@required` member absent, found while READING the
            // request, and a value outside a declared constraint, found while walking the
            // one that was read — come from the shared collector, so this front cannot
            // find a different set from the walk behind it. It is empty for a failure that
            // is not a refusal (a body the codec cannot read at all), which that walk
            // answers itself.
            let violations = refusing_violations::<O>(protocol, req);
            if let Some(exception) = boundary_exception(&violations) {
                return protocol
                    .serialize_error(
                        &exception,
                        &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                        ValidationException::shape_name(),
                        VALIDATION_EXCEPTION_STATUS,
                    )
                    .unwrap_or_else(|error| svc.definition().framework_error_response(error, req));
            }
            // Nothing this front states: run the generated deserialize -> validate ->
            // handle -> serialize walk, which also renders a refusal this front declined
            // through `override_refusal`. Reached through the routing table rather than
            // through `override_operation`, which would route straight back here. The walk
            // reads and validates the body again — the price of answering a refusal in the
            // modelled shape, paid once per request on a body the transport has already
            // bounded.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member a refusal names is the member as the request names it, at whatever
    /// depth the walk reported it.
    #[test]
    fn a_member_is_named_as_the_request_names_it() {
        // (case, the path the framework's walk reports, the member as the request names it)
        let rows: [(&str, &str, &str); 6] = [
            (
                "a top-level member",
                "campaignAssetExportTaskIdentifier",
                "CampaignAssetExportTaskIdentifier",
            ),
            ("a one-word member", "catalog", "Catalog"),
            ("a paged read's page size", "maxResults", "MaxResults"),
            (
                "a member of a list element",
                "entries.1.member.sourceAssetTemplateIdentifier",
                "Entries.1.Member.SourceAssetTemplateIdentifier",
            ),
            (
                "a member of a nested structure",
                "layout.selected",
                "Layout.Selected",
            ),
            (
                "a member already spelled as the model declares it",
                "Catalog",
                "Catalog",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = modelled_member_path(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a constraint-failure message states the member and the requirement and
    /// nothing of the value the caller sent, with a `@pattern` quoted unanchored.
    #[test]
    fn a_clause_states_the_requirement_and_no_submitted_value() {
        // (case, the violation, the message the refusal carries)
        let rows: [(&str, Violation, &str); 4] = [
            (
                "a pattern the model anchors",
                Violation {
                    path: "campaignAssetExportTaskIdentifier".to_string(),
                    kind: ViolationKind::Pattern("^etsk-[A-Za-z0-9]{13}$".to_string()),
                    value: Some("etsk-k01e987b7a35!".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'CampaignAssetExportTaskIdentifier' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 etsk-[A-Za-z0-9]{13}",
            ),
            (
                "a value outside an enumerated set",
                Violation {
                    path: "catalog".to_string(),
                    kind: ViolationKind::EnumValue(vec![
                        "AWS".to_string(),
                        "Sandbox".to_string(),
                    ]),
                    value: Some("sandbox".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: \
                 Member must satisfy enum value set: [AWS, Sandbox]",
            ),
            (
                "a page size above the declared ceiling",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("100".to_string()),
                    value: Some("101".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: \
                 Member must have value less than or equal to 100",
            ),
            (
                "a member the request never carried",
                Violation {
                    path: "catalog".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                "1 validation error detected: Value null at 'Catalog' failed to satisfy \
                 constraint: Member must not be null",
            ),
        ];
        for (case, violation, expected) in rows {
            let refused = constraint_refusal(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                ("ValidationException", expected),
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a refusal that is not about the request's own shape keeps the framework's
    /// wording, so an unauthenticated caller is not restated as a validation failure.
    #[test]
    fn a_refusal_that_is_not_a_constraint_failure_is_left_alone() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated caller\": expected the framework's own wording, got a \
             stated refusal"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "case \"no violation at all\": expected the framework's own wording, got a stated \
             refusal"
        );
    }
}
