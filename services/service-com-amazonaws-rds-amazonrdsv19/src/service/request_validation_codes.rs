// SPDX-License-Identifier: CC0-1.0

//! The error CODE a value outside a modelled constraint is refused under, which is a fact of
//! the OPERATION the request addressed rather than of the constraint it broke.
//!
//! Every such refusal carries one and the same sentence — the constraint report built from the
//! member position, the value and the requirement (`1 validation error detected: Value
//! '<value>' at '<member>' failed to satisfy constraint: <requirement>`) — but two different
//! codes travel with it on this one endpoint, and a client branches on the code:
//!
//! * the DB PROXY operations ([`GENERIC_VALIDATION_OPERATIONS`]) answer the generic
//!   request-validation code [`VALIDATION_ERROR`], which is what their own validating front
//!   door states a broken constraint as;
//! * every other operation of this front door answers the Query API's published parameter code
//!   ([`super::INVALID_PARAMETER_VALUE`]), the code a parameter value this service does not
//!   accept carries wherever else it is refused — a page size outside its `@range` is the
//!   recorded example.
//!
//! Recorded behaviour decides the split, so it is a LIST rather than a rule derived from the
//! model: nothing in the model says which of its operations are validated by which front door.
//! The list is per operation and is read through [`code`].
//!
//! Only this one class is decided here. A refusal this service words in a sentence of ITS OWN —
//! a parameter the request never carried ([`super::missing_parameter`]), a member whose value
//! domain the service publishes its own sentence for ([`super::service_worded_members`]) —
//! keeps the code that sentence travels with, whichever operation carried it.

/// The generic request-validation code a broken constraint is reported under by the front door
/// that validates the DB proxy operations.
pub const VALIDATION_ERROR: &str = "ValidationError";

/// The operations whose constraint reports carry [`VALIDATION_ERROR`]: the DB proxy API of
/// this model —  every operation of it, as
/// `smithy_query(query="list_operations",
/// model_path="services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json")`
/// lists them (the proxies themselves, their endpoints, their target groups and the targets
/// registered in them).
///
/// Recorded behaviour on `CreateDBProxy` and `DeleteDBProxy`; the rest of the proxy API is the
/// same front door, which is the unit a request validator belongs to — it validates the input
/// it is given, not the member.
const GENERIC_VALIDATION_OPERATIONS: &[&str] = &[
    "CreateDBProxy",
    "CreateDBProxyEndpoint",
    "DeleteDBProxy",
    "DeleteDBProxyEndpoint",
    "DeregisterDBProxyTargets",
    "DescribeDBProxies",
    "DescribeDBProxyEndpoints",
    "DescribeDBProxyTargetGroups",
    "DescribeDBProxyTargets",
    "ModifyDBProxy",
    "ModifyDBProxyEndpoint",
    "ModifyDBProxyTargetGroup",
    "RegisterDBProxyTargets",
];

/// The code the constraint report of a request addressed to `operation` carries.
///
/// `operation` is the operation the request was routed to, as the service's own routing table
/// names it (`service_common::restated_refusal::served_operation`). `None` — a refusal raised
/// where no operation was in scope — takes the Query API's published parameter code, which is
/// what every operation but the proxy API answers.
#[must_use]
pub fn code(operation: Option<&str>) -> &'static str {
    match operation {
        Some(operation) if GENERIC_VALIDATION_OPERATIONS.contains(&operation) => VALIDATION_ERROR,
        _ => super::INVALID_PARAMETER_VALUE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a constraint report of the DB proxy API carries the generic validation code,
    /// whichever operation of it and whichever member the value sat at.
    #[test]
    fn the_proxy_api_reports_a_broken_constraint_as_a_validation_error() {
        for operation in GENERIC_VALIDATION_OPERATIONS {
            let answered = code(Some(operation));
            assert_eq!(
                answered, VALIDATION_ERROR,
                "case {operation:?}: expected {VALIDATION_ERROR}, got {answered:?}"
            );
        }
    }

    /// RULE, the other way round: every other operation of this front door — and a refusal
    /// raised with no operation in scope — reports it under the Query API's published
    /// parameter code.
    #[test]
    fn every_other_operation_reports_it_as_an_invalid_parameter_value() {
        // Rows spanning the shapes of operation this front door serves: a create, a modify, a
        // delete, a paginated report, one whose name merely CONTAINS a proxy operation's, and
        // no operation at all.
        let rows = [
            Some("CreateDBInstance"),
            Some("ModifyDBInstance"),
            Some("DeleteDBInstance"),
            Some("CreateDBInstanceReadReplica"),
            Some("DescribeDBMajorEngineVersions"),
            Some("DescribeDBProxiesExtended"),
            Some(""),
            None,
        ];
        for operation in rows {
            let answered = code(operation);
            assert_eq!(
                answered,
                super::super::INVALID_PARAMETER_VALUE,
                "case {operation:?}: expected the Query API's parameter code, got {answered:?}"
            );
        }
    }
}
