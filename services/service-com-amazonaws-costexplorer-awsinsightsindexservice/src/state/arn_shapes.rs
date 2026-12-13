// SPDX-License-Identifier: CC0-1.0

//! What a member the model types as this service's own `Arn` has to name, and how a value
//! that names something else is refused.
//!
//! Such a member — a tagging operation's `ResourceArn`, a cost category operation's
//! `CostCategoryArn` — targets the shared `Arn` shape, whose `@pattern`
//! (`smithy_query(query="shape", shape="Arn")`:
//! `^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$`) admits an ARN of
//! ANY vendor, while the member addresses a resource of THIS service. The service therefore
//! reads it against that expression narrowed to its own ARN namespace — the one field the
//! two differ in, which is why the vendor is all [`validate_service_arn`] has left to
//! check, the boundary validator having already held the value to everything else the
//! expression states.
//!
//! Reading the member and RESOLVING it are two different refusals, and the shape is read
//! FIRST: an ARN of another namespace names no resource of this service however the account
//! changes, so it is refused as a malformed ARGUMENT — the constraint report over that
//! member — rather than reported as a resource that happens to be missing, which is what
//! [`super::unknown_tagged_resource`] answers for an ARN of this service the account holds
//! nothing under.
//!
//! The REFERENCE members of the cost anomaly plane (`MonitorArn`, `SubscriptionArn`, the
//! ARN lists) are read in [`super::anomaly_references`] instead: those are typed as loose
//! strings and refused with Cost Explorer's own fixed sentence naming the member, not with
//! a constraint report.

use aws_smithy_schema_server::{envelope, Violation, ViolationKind};

/// The expression such a member has to match, as the refusal QUOTES it: the modelled one
/// narrowed to this service's ARN namespace, without the anchors a whole-value expression
/// wraps it in — the clause already says the whole value must match.
pub const SERVICE_ARN_PATTERN: &str =
    r"arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+";

/// The validation path of the tagging operations' `ResourceArn` member (lowerCamel, as
/// every path segment of a constraint report is).
pub const RESOURCE_ARN_PATH: &str = "resourceArn";

/// The validation path of the cost category operations' `CostCategoryArn` member.
pub const COST_CATEGORY_ARN_PATH: &str = "costCategoryArn";

/// Read a member that names a resource of this service, by the path a constraint report
/// states it under: `Ok` when the value is an ARN of this service's namespace, whether or
/// not the account holds a resource under it, and otherwise that report over the member and
/// the expression the value had to match.
///
/// The member path is the caller's because it is the one thing that differs between the
/// members targeting the shape; the vendor comparison is exact, an ARN namespace being a
/// fixed lowercase token, and the parse is the one every service shares
/// (`service_common::arn`).
pub fn validate_service_arn(member_path: &str, value: &str) -> Result<(), String> {
    if ::service_common::arn::parse_of(value, super::ARN_NAMESPACE).is_some() {
        return Ok(());
    }
    let report = envelope(&[Violation {
        path: member_path.to_string(),
        kind: ViolationKind::Pattern(SERVICE_ARN_PATTERN.to_string()),
        value: Some(value.to_string()),
        sensitive: false,
    }]);
    // One violation always renders a report; a renderer that somehow produced none still
    // refuses the request, with the expression the member's own rule is stated in.
    Err(report.unwrap_or_else(|| SERVICE_ARN_PATTERN.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ARN of `vendor` naming `resource`, in the form this service's own ARNs take.
    fn arn(vendor: &str, resource: &str) -> String {
        format!("arn:aws:{vendor}::000000000000:{resource}")
    }

    /// RULE: a member naming a resource of this service is admitted exactly when its vendor
    /// is this service's namespace, and a value of any other vendor is refused with the
    /// constraint report naming the value, THAT member and the narrowed expression.
    ///
    /// The rows span the resource types this service's own ARNs name (including one no
    /// registry resolves, and one in another partition and Region), the vendors another ARN
    /// can carry, a value that is no ARN at all — and both member paths the shape is
    /// reached through, so the report is tied to the member rather than to one operation.
    #[test]
    fn a_member_naming_this_services_resource_is_read_against_its_namespace() {
        for member_path in [RESOURCE_ARN_PATH, COST_CATEGORY_ARN_PATH] {
            for admitted in [
                arn(super::super::ARN_NAMESPACE, "anomalymonitor/one"),
                arn(super::super::ARN_NAMESPACE, "anomalysubscription/one"),
                arn(super::super::ARN_NAMESPACE, "costcategory/one"),
                // A resource type the tagging surface resolves nothing for is still a value
                // of this service's namespace: whether the account holds it is the
                // registry's answer, not this reading's.
                arn(super::super::ARN_NAMESPACE, "costallocationtag/one"),
                "arn:aws-cn:ce:cn-north-1:000000000000:anomalymonitor/elsewhere".to_string(),
            ] {
                assert_eq!(
                    validate_service_arn(member_path, &admitted),
                    Ok(()),
                    "case {member_path}={admitted:?}: an ARN of this service's namespace is \
                     read, not refused"
                );
            }
            for refused in [arn("sqs", "orders"), arn("sns", "alerts"), "not-an-arn".to_string()] {
                let read = validate_service_arn(member_path, &refused);
                let expected = format!(
                    "1 validation error detected: Value '{refused}' at '{member_path}' failed \
                     to satisfy constraint: Member must satisfy regular expression pattern: \
                     {SERVICE_ARN_PATTERN}"
                );
                assert_eq!(
                    read.clone().err(),
                    Some(expected),
                    "case {member_path}={refused:?}: expected the narrowed constraint report, \
                     got {read:?}"
                );
            }
        }
    }
}
