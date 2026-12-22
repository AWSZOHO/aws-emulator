// SPDX-License-Identifier: CC0-1.0

//! The one modelled requirement of this service the wire does NOT apply: the `@length`
//! MAXIMUM of a sampling rule's `ServiceName` matcher.
//!
//! RULE: a bound a model declares is applied to the request, and the framework's constraint
//! walk applies every one of them before a handler runs — with ONE exception on this
//! endpoint. `SamplingRule$ServiceName` and `SamplingRuleUpdate$ServiceName`
//! (`smithy_query(query="shape",shape="SamplingRule,SamplingRuleUpdate")` gives `ServiceName`
//! `@length` 0..64) are documentation bounds there: the recorded wire of `CreateSamplingRule`
//! SERVES a service-name matcher longer than 64 characters, storing and echoing it verbatim,
//! where the same recordings refuse a `ResourceARN`, a `ServiceType`, a `Host`, an
//! `HTTPMethod` and a `URLPath` past their own maxima in the validation envelope
//! (`tests/all/sampling_rule_matcher_lengths.rs` pins both halves).
//!
//! So the exception is the MEMBER's and nothing wider: it is keyed on the member a violation
//! names and on the requirement class it broke — the maximum alone, since the member's minimum
//! is zero and no value can be under it — so the same member is served past that one bound
//! wherever it travels, in the create document and in the update document alike, and every
//! other requirement of the same request is refused exactly as before.
//!
//! The two steps that serve such a request are `service_common`'s
//! ([`service_common::past_the_walk`]): [`is_unapplied_length`] is the only thing this service
//! states, and [`crate::service::Gated`] asks it.

use aws_smithy_schema_server::constraints::{Violation, ViolationKind};

/// The member, as a violation path spells it, a sampling rule's SERVICE NAME matcher is
/// carried at: the walk lowercases a member's first character, and the member sits under the
/// rule document the operation takes (`samplingRule.serviceName`,
/// `samplingRuleUpdate.serviceName`), so the LAST path step is what names it.
const SERVICE_NAME_MEMBER: &str = "serviceName";

/// Whether `violation` is the one requirement this service does not apply: the `@length`
/// MAXIMUM of a sampling rule's service-name matcher.
///
/// Everything else the walk finds — including that member's other requirements and every other
/// member's `@length` maximum — is applied, so a request carrying one of those beside a long
/// service name is still refused.
#[must_use]
pub fn is_unapplied_length(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(_))
        && violation
            .path
            .rsplit('.')
            .next()
            .is_some_and(|member| member == SERVICE_NAME_MEMBER)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the service-name matcher's `@length` MAXIMUM goes unapplied: the rows span the
    /// member the violation names (the matcher at either document's path and at a bare member
    /// path, and the other matchers of the same documents) crossed with the requirement class
    /// it broke (a length maximum, a length minimum, a pattern, a numeric range).
    #[test]
    fn only_the_service_name_matchers_length_maximum_is_unapplied() {
        let rows: [(&str, &str, ViolationKind, bool); 10] = [
            (
                "the create document's service name past its maximum",
                "samplingRule.serviceName",
                ViolationKind::MaxLength(64),
                true,
            ),
            (
                "the update document's service name past its maximum",
                "samplingRuleUpdate.serviceName",
                ViolationKind::MaxLength(64),
                true,
            ),
            (
                "the same member named on its own",
                "serviceName",
                ViolationKind::MaxLength(64),
                true,
            ),
            (
                "the service name under its minimum",
                "samplingRule.serviceName",
                ViolationKind::MinLength(1),
                false,
            ),
            (
                "the service name outside an expression",
                "samplingRule.serviceName",
                ViolationKind::Pattern("^.*$".to_owned()),
                false,
            ),
            (
                "the resource ARN past its maximum",
                "samplingRule.resourceARN",
                ViolationKind::MaxLength(500),
                false,
            ),
            (
                "the service type past its maximum",
                "samplingRule.serviceType",
                ViolationKind::MaxLength(64),
                false,
            ),
            (
                "the host past its maximum",
                "samplingRule.host",
                ViolationKind::MaxLength(64),
                false,
            ),
            (
                "the HTTP method past its maximum",
                "samplingRule.hTTPMethod",
                ViolationKind::MaxLength(10),
                false,
            ),
            (
                "the priority past its range",
                "samplingRule.priority",
                ViolationKind::MaxValue("9999".to_owned()),
                false,
            ),
        ];

        for (case, path, kind, expected) in rows {
            let violation = Violation {
                path: path.to_owned(),
                kind,
                value: None,
                sensitive: false,
            };
            let actual = is_unapplied_length(&violation);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected is_unapplied_length to answer {expected}, got {actual}"
            );
        }
    }
}
