// SPDX-License-Identifier: CC0-1.0

//! Which layer refuses a request this service will not serve, and what that refusal's clause
//! states: the contract the API PUBLISHES for the request, or this service's own narrower one.
//!
//! # The rule
//!
//! A request is checked against the published contract BEFORE it reaches this service, and
//! again against this service's own declarations once it has:
//!
//! * a value the PUBLISHED contract does not admit never reaches the service. It is refused by
//!   the validation layer in front, under that layer's own shape ([`VALIDATION_SHAPE`]) and
//!   with the published bound or the published value set in the clause — no modelled error class
//!   and no `Code` of this model's enum names such a refusal, because the service did not make
//!   it;
//! * a value that contract admits but a NARROWER declaration of this service's own does not is
//!   refused by the service itself, under the `BadRequestException` its model declares (with the
//!   `Code` and the `RequestId` of [`super::error_envelope`]), stating its own bound. Today that
//!   is exactly a page size between the two maximums, on an operation whose URI the published
//!   model binds too ([`super::published_page_size`], which owns both numbers and that set of
//!   operations).
//!
//! # Where the published contract differs from this model
//!
//! This endpoint's telephony URIs are bound by the Chime SDK Voice model too, for the reason
//! [`super::published_page_size`] gives, and the two models differ in a few members: the page
//! size (that module's), and the enumerated members whose published value set is NARROWER than
//! this model's ([`PUBLISHED_VALUE_SETS`]).
//!
//! A member whose published set is WIDER keeps this model's own set in its clause: the clause
//! states what the value had to satisfy, and naming a value that was just rejected as admissible
//! would contradict the refusal.
//!
//! # What this module does NOT do
//!
//! It states which layer answered and what the clause says; it does not change which values are
//! ADMITTED. For a member whose published set is narrower, the two values only this model
//! declares (`filter-name=AccountId` and `UserId`) are therefore still served rather than
//! refused by the layer in front. That half needs the published contract to be enforced where
//! the framework reads this model's own schema, which no recorded step of this service shows and
//! which is deliberately left to the issue that does.
//!
//! # How a value set is listed
//!
//! The layer in front holds the admissible values in a hash table keyed on each value's own text
//! and enumerates that table rather than the type's declaration, so a refusal lists a set in the
//! order [`in_hashed_enum_order`] derives — the shared home for that order, which this service
//! only wires in for every enumerated type of its model rather than for a table of them.
//!
//! The envelope, the clause, the member path and the requirement sentence are all the
//! framework's ([`envelope`]), so nothing about how a refusal is WORDED lives here.

use aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use service_common::restated_refusal::served_operation;
use service_common::validation_message::in_hashed_enum_order;
use smithy_server_runtime::Refused;

use super::published_page_size::{
    narrows_the_published_maximum, only_this_services_own_maximum_refuses, submitted_page_size,
    NARROWED_PAGE_SIZE_MAXIMUM,
};

/// The value set the published contract declares for an enumerated member of this model's
/// telephony space, where that set is NARROWER than this model's own — keyed by the member path
/// the validating walk states the clause at, because what is published belongs to the member and
/// so holds for every operation that binds it.
///
/// Both rows are the difference between the two models' declarations of the same member:
/// `PhoneNumberAssociationName` is `AccountId, UserId, VoiceConnectorId, VoiceConnectorGroupId,
/// SipRuleId` here and the last three alone in the published model, and
/// `PhoneNumberProductType` is `BusinessCalling, VoiceConnector, SipMediaApplicationDialIn` here
/// and the last two alone there (`smithy_query(query="shape",
/// shape="PhoneNumberAssociationName,PhoneNumberProductType")` on each model). The values are
/// written in the order the published model declares them; the ORDER a clause lists them in is
/// the front layer's own ([`in_hashed_enum_order`]).
const PUBLISHED_VALUE_SETS: &[(&str, &[&str])] = &[
    (
        "filterName",
        &["VoiceConnectorId", "VoiceConnectorGroupId", "SipRuleId"],
    ),
    (
        "productType",
        &["VoiceConnector", "SipMediaApplicationDialIn"],
    ),
];

/// The shape the validation layer in FRONT of this service names when it refuses a value the
/// published contract does not admit.
///
/// It is that layer's shape and not one of this model's: the request never reached the service,
/// so naming a modelled error class would tell a client that dispatches on the error type that
/// the service refused the request rather than that the request never arrived. The Chime SDK
/// Voice endpoint — the published API for the telephony space this model shares with it —
/// answers its own pre-handler refusals under the same shape.
const VALIDATION_SHAPE: &str = "ValidationException";

/// The shape this service answers a refusal of ITS OWN rules under: the HTTP 400 every operation
/// of this model declares (`smithy_query(query="shape", shape="BadRequestException")`, "The
/// input parameters don't match the service's restrictions").
const BAD_REQUEST_SHAPE: &str = "BadRequestException";

/// The sentence a refusal falls back to when the framework states no clause at all.
const BAD_REQUEST_SENTENCE: &str = "The input parameters don't match the service's restrictions.";

/// How this service states a constraint refusal of `violations`: each clause against the
/// contract whose layer refused it, under that layer's shape.
///
/// WHICH operation the refused request was routed to decides where the published contract
/// differs from this model at all ([`super::published_page_size`]), and the framework hands
/// this seam no request: the operation is read from the scope the per-operation wrapper opens
/// around the walk (`service_common::restated_refusal::served_operation`), once per refusal.
pub(super) fn stated_refusal(violations: &[Violation]) -> Refused {
    let operation = served_operation();
    stated_for(violations, operation.as_deref())
}

/// [`stated_refusal`] with the served operation stated by the caller rather than read from the
/// scope, which is the whole of what that function adds: every decision below is this one
/// body's, so a refusal stated while serving a request and one stated in a test of this module
/// cannot differ.
fn stated_for(violations: &[Violation], operation: Option<&str>) -> Refused {
    let stated: Vec<Violation> = violations
        .iter()
        .map(|violation| against_the_published_contract(violation, operation))
        .collect();
    // One refusal is one layer's: the layer in front validates the whole input against the
    // published contract, so a refusal holding even one violation that contract rejects is
    // stated by that layer, with every clause it found. A refusal holding no violation at all
    // is that layer's too: nothing in it is a rule only this service states.
    let code = if !violations.is_empty()
        && violations
            .iter()
            .all(|violation| only_this_services_own_maximum_refuses(violation, operation))
    {
        BAD_REQUEST_SHAPE
    } else {
        VALIDATION_SHAPE
    };
    Refused {
        code: code.to_string(),
        message: envelope(&stated).unwrap_or_else(|| BAD_REQUEST_SENTENCE.to_string()),
    }
}

/// `violation` with its clause stated against the published contract: the published bound where
/// this model's own is the narrower one and the value is outside the published one too, and the
/// published value set where that set is the narrower one — then listed the way the layer in
/// front lists a set.
///
/// Only the BOUND and the SET are restated: the clause is still built by the framework from the
/// kind this hands back, so the member path, the echoed value, the `failed to satisfy constraint`
/// marker and the requirement's wording keep coming from the one place that writes them.
fn against_the_published_contract(violation: &Violation, operation: Option<&str>) -> Violation {
    in_hashed_enum_order(&Violation {
        path: violation.path.clone(),
        kind: published_requirement(violation, operation),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    })
}

/// The requirement the published contract states for `violation`, which is `violation`'s own
/// unless this model declares that member more narrowly for the operation being served.
fn published_requirement(violation: &Violation, operation: Option<&str>) -> ViolationKind {
    let (_, published_maximum) = NARROWED_PAGE_SIZE_MAXIMUM;
    if narrows_the_published_maximum(violation, operation)
        && !matches!(submitted_page_size(violation), Some(size) if size <= published_maximum)
    {
        return ViolationKind::MaxValue(published_maximum.to_string());
    }
    if let ViolationKind::EnumValue(_) = &violation.kind {
        if let Some(published) = published_value_set(&violation.path) {
            return ViolationKind::EnumValue(
                published.iter().map(|value| (*value).to_string()).collect(),
            );
        }
    }
    violation.kind.clone()
}

/// The value set the published contract declares for `member`, or `None` for a member whose set
/// it does not narrow.
fn published_value_set(member: &str) -> Option<&'static [&'static str]> {
    PUBLISHED_VALUE_SETS
        .iter()
        .find(|(path, _)| *path == member)
        .map(|(_, values)| *values)
}

#[cfg(test)]
mod tests {
    //! Which layer a refusal belongs to and what its clause states, over the classes a request
    //! can break: a page size below the minimum both contracts state, above the published
    //! maximum, between the published maximum and this model's own, an enumerated member whose
    //! published set is narrower, and a constraint of another member.

    use super::*;

    /// One violation of `kind` at `path`, carrying `submitted`.
    fn violation(path: &str, kind: ViolationKind, submitted: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: submitted.map(str::to_string),
            sensitive: false,
        }
    }

    #[test]
    fn a_refusal_names_the_layer_whose_contract_it_broke() {
        let (own_maximum, published) = NARROWED_PAGE_SIZE_MAXIMUM;
        let page_size = super::super::published_page_size::PAGE_SIZE_MEMBER;
        // (case, violation, the operation served, the shape the refusal is answered under, what
        // the clause states)
        let rows: Vec<(&str, Violation, Option<&str>, &str, String)> = vec![
            (
                "a page size below the minimum both contracts state",
                violation(page_size, ViolationKind::MinValue("1".to_string()), Some("0")),
                Some("ListPhoneNumbers"),
                VALIDATION_SHAPE,
                "greater than or equal to 1".to_string(),
            ),
            (
                "a page size one above the published maximum",
                violation(
                    page_size,
                    ViolationKind::MaxValue(own_maximum.to_string()),
                    Some(&(published + 1).to_string()),
                ),
                Some("ListPhoneNumbers"),
                VALIDATION_SHAPE,
                format!("less than or equal to {published}"),
            ),
            (
                "a page size far above the published maximum",
                violation(
                    page_size,
                    ViolationKind::MaxValue(own_maximum.to_string()),
                    Some("4096"),
                ),
                Some("ListPhoneNumberOrders"),
                VALIDATION_SHAPE,
                format!("less than or equal to {published}"),
            ),
            (
                "the published maximum itself, which this model's own maximum refuses",
                violation(
                    page_size,
                    ViolationKind::MaxValue(own_maximum.to_string()),
                    Some(&published.to_string()),
                ),
                Some("ListPhoneNumberOrders"),
                BAD_REQUEST_SHAPE,
                format!("less than or equal to {own_maximum}"),
            ),
            (
                "the same page size on an operation the published model does not bind",
                violation(
                    page_size,
                    ViolationKind::MaxValue(own_maximum.to_string()),
                    Some(&published.to_string()),
                ),
                Some("ListRooms"),
                VALIDATION_SHAPE,
                format!("less than or equal to {own_maximum}"),
            ),
            (
                "far above this model's own maximum on such an operation",
                violation(
                    page_size,
                    ViolationKind::MaxValue(own_maximum.to_string()),
                    Some("4096"),
                ),
                Some("ListBots"),
                VALIDATION_SHAPE,
                format!("less than or equal to {own_maximum}"),
            ),
            (
                "a page size whose maximum this model does not narrow",
                violation(
                    page_size,
                    ViolationKind::MaxValue("200".to_string()),
                    Some("201"),
                ),
                Some("ListUsers"),
                VALIDATION_SHAPE,
                "less than or equal to 200".to_string(),
            ),
            (
                "an enumerated member whose published set is narrower",
                violation(
                    "filterName",
                    ViolationKind::EnumValue(vec![
                        "AccountId".to_string(),
                        "UserId".to_string(),
                        "VoiceConnectorId".to_string(),
                        "VoiceConnectorGroupId".to_string(),
                        "SipRuleId".to_string(),
                    ]),
                    Some("VoiceConnectorName"),
                ),
                Some("ListPhoneNumbers"),
                VALIDATION_SHAPE,
                "enum value set: [SipRuleId, VoiceConnectorId, VoiceConnectorGroupId]".to_string(),
            ),
            (
                "another member's own requirement",
                violation("name", ViolationKind::MissingRequiredMember, None),
                Some("CreateAccount"),
                VALIDATION_SHAPE,
                "Member must not be null".to_string(),
            ),
        ];

        for (case, broken, operation, shape, stated) in rows {
            let refused = stated_for(std::slice::from_ref(&broken), operation);
            assert_eq!(
                refused.code, shape,
                "case {case:?} (operation {operation:?}): expected the refusal under {shape:?}, \
                 got {:?}",
                refused.code
            );
            assert!(
                refused.message.contains(&stated),
                "case {case:?} (operation {operation:?}): expected a clause stating {stated:?}, \
                 got {:?}",
                refused.message
            );
        }
    }

    /// A refusal holding one violation the published contract rejects is that layer's whole, with
    /// every clause it found — and so is a refusal holding no violation at all.
    #[test]
    fn one_published_violation_states_the_whole_refusal() {
        let (own_maximum, published) = NARROWED_PAGE_SIZE_MAXIMUM;
        let mixed = vec![
            violation("name", ViolationKind::MissingRequiredMember, None),
            violation(
                super::super::published_page_size::PAGE_SIZE_MEMBER,
                ViolationKind::MaxValue(own_maximum.to_string()),
                Some(&published.to_string()),
            ),
        ];
        let refused = stated_for(&mixed, Some("ListPhoneNumbers"));
        assert_eq!(
            refused.code, VALIDATION_SHAPE,
            "case \"an absent member beside a page size only this model refuses\": expected \
             {VALIDATION_SHAPE:?}, got {:?}",
            refused.code
        );
        assert!(
            refused.message.starts_with("2 validation errors detected: "),
            "case \"an absent member beside a page size only this model refuses\": expected both \
             clauses, got {:?}",
            refused.message
        );

        let empty = stated_for(&[], Some("ListPhoneNumbers"));
        assert_eq!(
            empty.code, VALIDATION_SHAPE,
            "case \"a refusal holding no violation\": expected {VALIDATION_SHAPE:?}, got {:?}",
            empty.code
        );
    }
}
