// SPDX-License-Identifier: CC0-1.0

//! Tests for [`super::length_value`] over a LIST's element count: which refusal this service
//! words for a filter list holding more values than the model allows, and which it leaves
//! alone.
//!
//! The count refusal is decided from a violation rather than from a request, so these rows hand
//! the seam the violation the framework raises and read the code and the sentence back. The
//! end-to-end behaviour — that a request past the bound really is answered this way, and that
//! the count is answered ahead of a bad value inside the list — is
//! [`crate`]'s `refusal_wording_of_rejected_parameters` suite.

#![cfg(test)]

use super::length_value::length_value_refusal;
use smithy_server_runtime::{Refusal, Violation, ViolationKind};

/// A refusal carrying one violation of `kind` at `path`, the way the validating walk raises it.
fn refusal(path: &str, kind: ViolationKind) -> Refusal {
    Refusal::Invalid(vec![Violation {
        path: path.to_string(),
        kind,
        value: Some("4 items".to_string()),
        sensitive: false,
    }])
}

/// A list past its `@length` maximum is answered as the bad parameter value it is, with the
/// service's count sentence — at either status filter, and whatever position the request's
/// elements arrived at.
#[test]
fn a_filter_list_past_its_maximum_is_answered_with_the_count_sentence() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "the service update status filter",
            "serviceUpdateStatus",
            "Too many values provided for service update status.",
        ),
        (
            "the update action status filter",
            "updateActionStatus",
            "Too many values provided for update action status.",
        ),
    ];
    for (case, member, sentence) in cases {
        let answered = length_value_refusal(&refusal(member, ViolationKind::MaxLength(3)))
            .unwrap_or_else(|| panic!("case {case}: the count must be worded by this service"));
        assert_eq!(
            (answered.code.as_str(), answered.message.as_str()),
            ("InvalidParameterValue", *sentence),
            "case {case}: expected the bad-parameter class and the count sentence, got {answered:?}"
        );
    }
}

/// What the seam leaves alone: a length violation at a member it words no sentence for, and a
/// violation of another kind at a member it does — each keeps the answer that would otherwise
/// be rendered.
#[test]
fn another_member_or_another_kind_keeps_the_framework_s_answer() {
    let cases: &[(&str, Refusal)] = &[
        (
            "a maximum this service words no sentence for",
            refusal("marker", ViolationKind::MaxLength(255)),
        ),
        (
            "a value outside an enum at a member it does word",
            refusal(
                "serviceUpdateStatus.1.member",
                ViolationKind::EnumValue(vec!["available".to_string()]),
            ),
        ),
        (
            "a caller that could not be authenticated",
            Refusal::Unauthenticated,
        ),
    ];
    for (case, refused) in cases {
        let answered = length_value_refusal(refused);
        assert!(
            answered.is_none(),
            "case {case}: must be left to the renderer that owns it, got {answered:?}"
        );
    }
}
