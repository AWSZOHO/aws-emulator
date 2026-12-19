// SPDX-License-Identifier: CC0-1.0

//! The `resourceArn` the tagging plane addresses a resource by: which requirement that
//! member actually states, and how a value outside it is refused.
//!
//! # The rule
//!
//! A tagging call is refused for the FORM of its `resourceArn` — a value the member's
//! declared expression does not admit — and for nothing else about the value's size: the
//! ARN of a membership-scoped child resource this API itself mints is longer than the
//! `@length` maximum the shared tagging ARN shape declares, so that maximum cannot be a
//! requirement the service holds a caller to. The model says so itself: every child
//! resource's own ARN shape — `smithy_query(query="shape",shape="AnalysisTemplateArn")`
//! reports `@length` 0..200, and `BudgetedResourceArn`, which addresses the same
//! membership-scoped children, the same 200 — while the tagging member's shape stops at
//! 100, which is shorter than the ARNs this API hands out for those children. A
//! well-formed ARN therefore reaches the handler whatever its length, and what the handler
//! holds it to is what the ARN ADDRESSES: a resource kind ([`super::resource_type_of_arn`])
//! and a resource stored under it ([`super::CleanRoomsState::holds_resource_at_arn`]).
//!
//! # Why the form is applied here
//!
//! The member carries `skip_validation` in `crate::ops::types` — the boundary walk judges a
//! member by ALL of its constraint traits or by none, so taking the length maximum off it
//! takes its expression off too. The requirement that expression states is applied here
//! instead, over the one reading of a modelled `@pattern` this workspace has
//! (`service_common::unapplied_patterns::modelled_pattern_admits`), and the refusal is
//! worded by the same body the boundary walk's refusals are
//! ([`crate::service::modelled_refusals::constraint_validation_exception`]) — so a value the
//! expression does not admit is answered exactly as it was before the maximum came off.

use ::smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::ValidationException;

/// The input parameter every tagging operation addresses its resource by, as a refusal
/// about it names it.
pub const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// The expression the tagging `resourceArn` declares, from the shape it targets
/// (`smithy_query(query="shape",shape="CleanroomsArn")` reports it on `CleanroomsArn`,
/// which `ListTagsForResourceInput`, `TagResourceInput` and `UntagResourceInput` all bind
/// that member to).
///
/// The model's own text, so the clause a refusal quotes is the one the boundary walk would
/// have quoted for the same value.
pub const RESOURCE_ARN_PATTERN: &str = r"^arn:aws:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:[\d\w/-]+$";

/// How a tagging operation refuses `resource_arn` for its FORM, or `None` when the member's
/// declared expression admits it.
///
/// The refusal is the modelled `ValidationException` this service states every
/// input-constraint failure in, built from the same violation the boundary walk would have
/// reported — the member, the value it carried and the expression it failed — so the
/// sentence, the `reason` and the `fieldList` entry are the service's one wording of that
/// class rather than a second one written here.
pub fn resource_arn_form_refusal(resource_arn: &str) -> Option<ValidationException> {
    if ::service_common::unapplied_patterns::modelled_pattern_admits(
        RESOURCE_ARN_PATTERN,
        resource_arn,
    ) {
        return None;
    }
    let violation = Violation {
        path: RESOURCE_ARN_MEMBER.to_string(),
        kind: ViolationKind::Pattern(RESOURCE_ARN_PATTERN.to_string()),
        value: Some(resource_arn.to_string()),
        sensitive: false,
    };
    crate::service::modelled_refusals::constraint_validation_exception(std::slice::from_ref(
        &violation,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member's declared expression decides the form, and nothing decides the
    /// length. The rows span what the expression states — the region and account fields,
    /// the vendor and service segments, the characters the resource segment admits — and the
    /// LENGTH of the value, including the ARNs of membership-scoped children, which run past
    /// the `@length` maximum the tagging member's shape declares.
    #[test]
    fn the_form_alone_decides_whether_a_resource_arn_is_refused() {
        let account = ::engine::emulator_account_id();
        let rows: [(&str, String, bool); 9] = [
            (
                "a collaboration ARN",
                format!("arn:aws:cleanrooms:us-west-2:{account}:collaboration/{}", uuid()),
                true,
            ),
            (
                "an analysis template ARN, past the member's declared maximum",
                format!(
                    "arn:aws:cleanrooms:us-west-2:{account}:membership/{}/analysistemplate/{}",
                    uuid(),
                    uuid()
                ),
                true,
            ),
            (
                "a configured table association ARN, past the member's declared maximum",
                format!(
                    "arn:aws:cleanrooms:us-west-2:{account}:membership/{}/configuredtableassociation/{}",
                    uuid(),
                    uuid()
                ),
                true,
            ),
            (
                "a resource segment nested four levels deep",
                format!(
                    "arn:aws:cleanrooms:ap-southeast-4:{account}:membership/{}/idnamespaceassociation/{}/one/{}",
                    uuid(),
                    uuid(),
                    uuid()
                ),
                true,
            ),
            (
                "an account id that is not twelve digits",
                "arn:aws:cleanrooms:us-west-2:12345:collaboration/c1".to_string(),
                false,
            ),
            (
                "a region that is not a region code",
                format!("arn:aws:cleanrooms:west:{account}:collaboration/c1"),
                false,
            ),
            (
                "another vendor's service",
                format!("arn:aws:s3:us-west-2:{account}:collaboration/c1"),
                false,
            ),
            (
                "a resource segment carrying a character the expression excludes",
                format!("arn:aws:cleanrooms:us-west-2:{account}:collaboration/c 1"),
                false,
            ),
            ("not an ARN at all", "membership/a/analysistemplate/b".to_string(), false),
        ];

        for (case, value, admitted) in rows {
            let refusal = resource_arn_form_refusal(&value);
            assert_eq!(
                refusal.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted} for {value:?}, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                let message = refusal.message.unwrap_or_default();
                assert!(
                    message.contains(&value) && message.contains("regular expression pattern"),
                    "case {case:?}: the refusal must quote the value and the expression it \
                     failed, got {message:?}"
                );
                assert_eq!(
                    refusal
                        .field_list
                        .as_ref()
                        .and_then(|fields| fields.first())
                        .map(|field| field.name.as_str()),
                    Some(RESOURCE_ARN_MEMBER),
                    "case {case:?}: the refusal must name the member that failed, got {:?}",
                    refusal.field_list
                );
            }
        }
    }

    /// An id in the model's `UUID` form, so a row's ARN is as long as a minted one.
    fn uuid() -> String {
        super::super::new_uuid()
    }
}
