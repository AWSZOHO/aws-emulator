// SPDX-License-Identifier: CC0-1.0

//! The order this service states the clauses of ONE refusal in when more than one member
//! bound to the request's URI PATH broke a constraint.
//!
//! The framework's collecting walk reports violations in the order it REACHED them — the
//! input shape's member order — which for every operation of this service lists the
//! application before the resource addressed INSIDE it. AppConfig's refusals read the other
//! way round: a request whose path carries two over-long identifiers is refused with the
//! clause of the DEEPER path member first and the application's last, the same way whichever
//! operation and whichever pair of path members broke their constraints.
//!
//! So the order is read off the operation's own `@http` URI pattern — the model's statement
//! of which path member is bound inside which — rather than from a list of member names: a
//! member bound deeper in the pattern is stated earlier. Nothing else about the refusal
//! moves. Each clause, its member path, its requirement and the value it echoes stay the
//! framework's, and a clause of a member the path does NOT carry (a body member, a query
//! parameter, a header) stays exactly where the walk reported it — the path members are
//! permuted among the positions those clauses already occupy, so this cannot state a
//! body member's clause before or after one the walk did not already put it beside.
//!
//! WHY here and not beside the walk: which path member is "inside" which is the model's,
//! but stating the innermost FIRST is this service's own dialect, like the way it quotes a
//! `@pattern` ([`super::quoted_pattern`]). A service whose recordings show the walk's own
//! order renders the envelope straight from it.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::Violation;

/// `violations` in the order this service states them: the clauses of the members the
/// request's URI PATH carries, DEEPEST first, in the positions the walk already gave those
/// clauses; every other clause where the walk put it.
///
/// `input_schema` is the called operation's own `Operation::INPUT_SCHEMA`, which carries
/// its `@http` URI pattern, so the nesting is read off the MODEL. An operation whose path
/// binds fewer than two members has no pair to order and is handed back untouched, which is
/// most of them.
///
/// The sort is STABLE and over the path position alone, so two requirements of ONE member
/// keep the order the walk collected them in and only the members move. The walk hands over
/// at most its own ceiling of violations (`service_common::validation::MAX_VIOLATIONS`), so
/// the work is bounded by the framework rather than by one request.
pub(super) fn in_stated_order<'v>(
    input_schema: &Schema,
    violations: &'v [Violation],
) -> Vec<&'v Violation> {
    let mut ordered: Vec<&Violation> = violations.iter().collect();
    let labels = path_labels(input_schema);
    if labels.len() < 2 {
        return ordered;
    }
    // The positions the path members' clauses occupy, and those clauses keyed by how deep
    // the pattern binds the member each names.
    let mut slots: Vec<usize> = Vec::new();
    let mut deepest_first: Vec<(std::cmp::Reverse<usize>, &Violation)> = Vec::new();
    for (position, violation) in violations.iter().enumerate() {
        if let Some(depth) = bound_at(&labels, violation) {
            slots.push(position);
            deepest_first.push((std::cmp::Reverse(depth), violation));
        }
    }
    deepest_first.sort_by_key(|(depth, _)| *depth);
    for (slot, (_, violation)) in slots.iter().zip(deepest_first) {
        ordered[*slot] = violation;
    }
    ordered
}

/// The `@httpLabel` members `input_schema`'s `@http` URI pattern binds, in the order the
/// pattern binds them, each spelled the way a clause names it.
///
/// A placeholder names the member it fills, so the pattern IS the nesting: the segments are
/// read in order and each `{Member}` — greedy or not — becomes the lowerCamel member path
/// the validating walk reports that member under
/// (`aws_smithy_schema_server::constraints::path::member`, the one spelling of a member
/// path). A query literal the pattern pins is not part of the path and is dropped.
fn path_labels(input_schema: &Schema) -> Vec<String> {
    let Some(binding) = input_schema.http() else {
        return Vec::new();
    };
    let uri = binding.uri();
    uri.split('?')
        .next()
        .unwrap_or(uri)
        .split('/')
        .filter_map(|segment| {
            let placeholder = segment.strip_prefix('{')?.strip_suffix('}')?;
            let member = placeholder.strip_suffix('+').unwrap_or(placeholder);
            Some(path::member(member))
        })
        .collect()
}

/// How deep in the URI pattern the member `violation` names is bound, or `None` for a
/// violation of a member the path does not carry.
///
/// A nested path (`validators.1.member.content`) is placed by its FIRST segment, the
/// top-level member the whole subtree hangs off — which is how every layer that asks where a
/// violation's member is bound reads one (`service_common::front_door::binds_to_body`).
fn bound_at(labels: &[String], violation: &Violation) -> Option<usize> {
    let member = violation.path.split('.').next().unwrap_or_default();
    labels.iter().position(|label| label == member)
}

#[cfg(test)]
mod tests {
    use super::{bound_at, in_stated_order, path_labels};
    use aws_smithy_schema_server::{Violation, ViolationKind};

    /// One violation at `path`, as the walk builds one for an over-long value.
    fn too_long(path: &str, max: i64) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(max),
            value: Some("x".repeat(max as usize + 1)),
            sensitive: false,
        }
    }

    /// The member paths `in_stated_order` states `violations` in, for the operation whose
    /// input schema is `input_schema`.
    fn stated(
        input_schema: &aws_smithy_schema::Schema,
        violations: &[Violation],
    ) -> Vec<String> {
        in_stated_order(input_schema, violations)
            .into_iter()
            .map(|violation| violation.path.clone())
            .collect()
    }

    /// The labels are read off the model's own URI pattern, in the order it binds them and
    /// spelled as a clause names them.
    #[test]
    fn the_path_members_are_the_ones_the_uri_pattern_binds() {
        let cases: Vec<(&str, &'static aws_smithy_schema::Schema, Vec<&str>)> = vec![
            (
                "GetDeployment: /applications/{ApplicationId}/environments/{EnvironmentId}/deployments/{DeploymentNumber}",
                crate::ops::types::GET_DEPLOYMENT_INPUT_SCHEMA,
                vec!["applicationId", "environmentId", "deploymentNumber"],
            ),
            (
                "UpdateConfigurationProfile: /applications/{ApplicationId}/configurationprofiles/{ConfigurationProfileId}",
                crate::ops::types::UPDATE_CONFIGURATION_PROFILE_INPUT_SCHEMA,
                vec!["applicationId", "configurationProfileId"],
            ),
            (
                "ListApplications: a route with no path member at all",
                crate::ops::types::LIST_APPLICATIONS_INPUT_SCHEMA,
                Vec::new(),
            ),
        ];

        for (case, input_schema, expected) in &cases {
            let actual = path_labels(input_schema);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the labels {expected:?}, got {actual:?}"
            );
        }
    }

    /// A clause names the member bound at its own depth; one of a member the path does not
    /// carry names none.
    #[test]
    fn a_clause_is_placed_by_the_member_it_names() {
        let labels: Vec<String> = ["applicationId", "environmentId"]
            .iter()
            .map(|label| (*label).to_string())
            .collect();
        let cases: Vec<(&str, Violation, Option<usize>)> = vec![
            (
                "the application the path opens with",
                too_long("applicationId", 64),
                Some(0),
            ),
            (
                "the environment bound inside it",
                too_long("environmentId", 64),
                Some(1),
            ),
            (
                "a body member of the same request",
                too_long("configurationVersion", 1024),
                None,
            ),
            (
                "a member nested under a body member",
                too_long("validators.1.member.content", 32768),
                None,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = bound_at(&labels, violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the depth {expected:?}, got {actual:?}"
            );
        }
    }

    /// The deeper path member is stated first, whichever order the walk collected the two
    /// in; a clause of a member the path does not carry stays where the walk put it; and two
    /// requirements of ONE member keep the walk's order.
    #[test]
    fn the_deeper_path_member_is_stated_first() {
        let get_deployment = crate::ops::types::GET_DEPLOYMENT_INPUT_SCHEMA;
        let start_deployment = crate::ops::types::START_DEPLOYMENT_INPUT_SCHEMA;
        let cases: Vec<(&str, &'static aws_smithy_schema::Schema, Vec<Violation>, Vec<&str>)> = vec![
            (
                "two path members, the walk's own order",
                get_deployment,
                vec![too_long("applicationId", 64), too_long("environmentId", 64)],
                vec!["environmentId", "applicationId"],
            ),
            (
                "the same two, collected the other way round",
                get_deployment,
                vec![too_long("environmentId", 64), too_long("applicationId", 64)],
                vec!["environmentId", "applicationId"],
            ),
            (
                "one path member alone",
                get_deployment,
                vec![too_long("applicationId", 64)],
                vec!["applicationId"],
            ),
            (
                "three path members of one request",
                get_deployment,
                vec![
                    too_long("applicationId", 64),
                    too_long("environmentId", 64),
                    too_long("deploymentNumber", 8),
                ],
                vec!["deploymentNumber", "environmentId", "applicationId"],
            ),
            (
                "a body member beside the two path members",
                start_deployment,
                vec![
                    too_long("applicationId", 64),
                    too_long("environmentId", 64),
                    too_long("configurationProfileId", 128),
                ],
                vec!["environmentId", "applicationId", "configurationProfileId"],
            ),
            (
                "two requirements of one path member",
                get_deployment,
                vec![
                    Violation {
                        path: "applicationId".to_string(),
                        kind: ViolationKind::MinLength(1),
                        value: Some(String::new()),
                        sensitive: false,
                    },
                    too_long("applicationId", 64),
                    too_long("environmentId", 64),
                ],
                vec!["environmentId", "applicationId", "applicationId"],
            ),
        ];

        for (case, input_schema, violations, expected) in &cases {
            let actual = stated(input_schema, violations);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the clauses at {expected:?}, got {actual:?}"
            );
        }
    }
}
