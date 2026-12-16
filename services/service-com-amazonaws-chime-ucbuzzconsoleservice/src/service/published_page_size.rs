// SPDX-License-Identifier: CC0-1.0

//! The two page-size bounds a request of this endpoint is checked against, and which of them
//! refused a value.
//!
//! Part of this endpoint's URI space is bound, operation name for operation name, by the Chime
//! SDK Voice model, the endpoint that space's published API now belongs to: the telephony
//! segments `/phone-numbers`, `/phone-number-orders`, `/phone-number-countries`, `/settings` and
//! `/search` (`service_common::chime_family::CHIME_TELEPHONY_SHARED_SEGMENTS`). For an operation
//! in THAT space, what a caller is published is the Voice model's declaration, which states the
//! same page-size parameter wider than this (older) model does:
//!
//! * `ResultMax` is `@range(min: 1, max: 99)` here (`smithy_query(query="shape",
//!   shape="ResultMax")`), and
//! * `@range(min: 1, max: 100)` there (`smithy_query(query="shape", shape="ResultMax",
//!   model_path="services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/\
//!   smithy-model/com-amazonaws-chimesdkvoice-chimesdktelephonyservice.json")`).
//!
//! So for those operations this model's MAXIMUM is the narrower of the two while its minimum is
//! the same, and a page size between them is refused by this service alone. For every OTHER
//! operation of this model — one whose URI the published model does not bind — this model IS
//! the published contract, so both bounds are its own and the layer in front refuses anything
//! outside them, quoting this model's own number.
//!
//! Which layer that makes the refusal, and what the clause then states, is
//! [`super::published_contract`]'s; this module owns the two numbers, which operations the
//! wider one is published for, and the reading of one violation against them.

use aws_smithy_schema_server::{Violation, ViolationKind};

/// The member every page size of this model is bound to, as the validating walk spells it
/// (`@httpQuery("max-results")` on each list operation's `MaxResults`).
pub(super) const PAGE_SIZE_MEMBER: &str = "maxResults";

/// The page-size maximum this model declares where the published contract declares a wider one:
/// (this model's `ResultMax` maximum, the maximum published in its place). See the module header
/// for both sources.
pub(super) const NARROWED_PAGE_SIZE_MAXIMUM: (i64, i64) = (99, 100);

/// The operations of this model whose page size the published contract states a WIDER maximum
/// for: the ones that bind a `ResultMax` page size AND whose URI the Chime SDK Voice model binds
/// too.
///
/// Source: this model's operations that bind `ResultMax`
/// (`smithy_query(query="operation", operation="ListPhoneNumbers,ListPhoneNumberOrders,\
/// ListBots,ListRooms,ListRoomMemberships")` — those five), intersected with the telephony URI
/// space the two models share (`service_common::chime_family::CHIME_TELEPHONY_SHARED_SEGMENTS`):
/// `GET /phone-numbers` and `GET /phone-number-orders` are bound by both models under the same
/// operation names, while the bots and rooms operations live under `/accounts/{AccountId}/…`,
/// which the published model does not bind at all — so their page size is published by THIS
/// model's `ResultMax` and has one bound, not two.
const OPERATIONS_WHOSE_PAGE_SIZE_IS_REPUBLISHED: &[&str] =
    &["ListPhoneNumberOrders", "ListPhoneNumbers"];

/// Whether the published contract states the WIDER maximum for `operation` — the operation the
/// request being refused was routed to, which the refusal seam is handed through the scope the
/// per-operation wrapper opens
/// (`service_common::restated_refusal::served_operation`).
///
/// `false` for an operation outside that set, and `false` when the operation is unknown (a
/// refusal raised outside a served request): without it there is nothing to say that a wider
/// bound was ever published, and quoting one would state a limit no contract publishes.
pub(super) fn republishes_the_page_size(operation: Option<&str>) -> bool {
    operation.is_some_and(|operation| {
        OPERATIONS_WHOSE_PAGE_SIZE_IS_REPUBLISHED.contains(&operation)
    })
}

/// Whether the PUBLISHED maximum admits `violation`'s page size while this model's own, narrower
/// maximum refuses it — the one case a constraint refusal of this service is the SERVICE's rather
/// than the layer's in front of it.
///
/// `false` for every violation of another member, of another constraint class, of an operation
/// whose page size the published contract does not republish, and of a page size whose maximum
/// this model does not narrow; `false` too for a clause quoting no value that reads as an
/// integer, which leaves such a refusal with the layer in front rather than claiming it for this
/// service.
pub(super) fn only_this_services_own_maximum_refuses(
    violation: &Violation,
    operation: Option<&str>,
) -> bool {
    let (_, published_maximum) = NARROWED_PAGE_SIZE_MAXIMUM;
    narrows_the_published_maximum(violation, operation)
        && matches!(submitted_page_size(violation), Some(size) if size <= published_maximum)
}

/// Whether `violation` is a page size of `operation` above the maximum this model declares
/// NARROWER than the published contract's.
pub(super) fn narrows_the_published_maximum(
    violation: &Violation,
    operation: Option<&str>,
) -> bool {
    let (own_maximum, _) = NARROWED_PAGE_SIZE_MAXIMUM;
    republishes_the_page_size(operation)
        && violation.path == PAGE_SIZE_MEMBER
        && matches!(&violation.kind, ViolationKind::MaxValue(max) if max.trim().parse::<i64>() == Ok(own_maximum))
}

/// The page size the request carried, when the clause quotes one that reads as an integer.
pub(super) fn submitted_page_size(violation: &Violation) -> Option<i64> {
    violation.value.as_deref()?.trim().parse::<i64>().ok()
}

#[cfg(test)]
mod tests {
    //! Which of the two maximums refused a page size, over the classes a page size can break,
    //! the values around both bounds, and an operation whose page size the published contract
    //! does not republish.

    use super::*;

    /// One page-size violation of `kind` carrying `submitted`.
    fn page_size(kind: ViolationKind, submitted: Option<&str>) -> Violation {
        Violation {
            path: PAGE_SIZE_MEMBER.to_string(),
            kind,
            value: submitted.map(str::to_string),
            sensitive: false,
        }
    }

    #[test]
    fn only_a_republished_page_size_between_the_two_maximums_is_this_services_own() {
        let (own_maximum, published) = NARROWED_PAGE_SIZE_MAXIMUM;
        let narrowed = |submitted: Option<&str>| {
            page_size(ViolationKind::MaxValue(own_maximum.to_string()), submitted)
        };
        // (case, violation, the operation served, refused by this service's own maximum alone)
        let rows: Vec<(&str, Violation, Option<&str>, bool)> = vec![
            (
                "the published maximum itself",
                narrowed(Some(&published.to_string())),
                Some("ListPhoneNumberOrders"),
                true,
            ),
            (
                "one above this model's own maximum",
                narrowed(Some(&(own_maximum + 1).to_string())),
                Some("ListPhoneNumbers"),
                true,
            ),
            (
                "one above the published maximum",
                narrowed(Some(&(published + 1).to_string())),
                Some("ListPhoneNumbers"),
                false,
            ),
            (
                "far above the published maximum",
                narrowed(Some("4096")),
                Some("ListPhoneNumberOrders"),
                false,
            ),
            (
                "a page size the clause quotes no readable value for",
                narrowed(None),
                Some("ListPhoneNumbers"),
                false,
            ),
            (
                "the same value on an operation the published contract does not bind",
                narrowed(Some(&published.to_string())),
                Some("ListRooms"),
                false,
            ),
            (
                "the same value with no operation in scope",
                narrowed(Some(&published.to_string())),
                None,
                false,
            ),
            (
                "below the minimum both contracts state",
                page_size(ViolationKind::MinValue("1".to_string()), Some("0")),
                Some("ListPhoneNumbers"),
                false,
            ),
            (
                "a maximum this model does not narrow",
                page_size(ViolationKind::MaxValue("200".to_string()), Some("201")),
                Some("ListUsers"),
                false,
            ),
            (
                "another member's own requirement",
                Violation {
                    path: "name".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                Some("CreateAccount"),
                false,
            ),
        ];

        for (case, violation, operation, own) in rows {
            let actual = only_this_services_own_maximum_refuses(&violation, operation);
            assert_eq!(
                actual, own,
                "case {case:?} (operation {operation:?}): expected \
                 refused-by-this-service-alone = {own}, got {actual}"
            );
        }
    }
}
