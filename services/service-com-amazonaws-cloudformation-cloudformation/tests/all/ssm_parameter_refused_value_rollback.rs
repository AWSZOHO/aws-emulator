// SPDX-License-Identifier: CC0-1.0

//! An UPDATE whose resolved `AWS::SSM::Parameter` property AWS Systems Manager REFUSES, end
//! to end over the awsQuery wire.
//!
//! RULE: a resource property value the owning service refuses fails that resource's update,
//! so CloudFormation records an `UPDATE_FAILED` event for it carrying what the resource
//! PROVIDER reported — the plugin's fixed general-service sentence naming the API operation
//! the provider was carrying out, under the `HandlerErrorCode` class that provider files such
//! a refusal in — and then rolls the stack back to the configuration it had, leaving the
//! previous value in force in the owning service and on the stack. The stack never reports
//! `UPDATE_COMPLETE` over a write that service refused.
//!
//! The rows span what the rule generalises over: WHICH end of the length band Parameter Store
//! holds a parameter value to the resolved value falls off (under its floor, past the content
//! size of the tier it resolves to), and HOW the declaration reads the value the update
//! changes (`Ref` of a template parameter, and an `Fn::Sub` variable) — so the rule is about a
//! refused resolved value rather than about one template spelling or one refusal of that
//! service.
//!
//! AWS Systems Manager is the owning service here because `AWS::SSM::Parameter`'s whole
//! configuration is the value a template states for it, so what the rollback put back is
//! observable through that service's own read. `crate::state::provisioner` — the per-type
//! provider half — is the layer under test, reached through the deployment that drives it.

use service_com_amazonaws_cloudformation_cloudformation::state::{
    failed_action, resource_failure_summary, resource_status, status, USER_INITIATED,
};

use crate::harness::{
    envelope_parts, failed_resource_reason, is_a_request_id, settled_stack_status, stack_own_events,
    REGION,
};
use crate::stack_lifecycle::{
    call, create_stack, describe_stack, member, resource_event_statuses, router, xml_texts,
};
use crate::update_rollback_recovery::parameter_value;

/// The logical id of the one resource every row deploys.
const LOGICAL_ID: &str = "Notified";

/// The template parameter whose value each update changes.
const VALUE_PARAMETER: &str = "ParameterValue";

/// The template parameter the parameter's own NAME comes from, so each row writes under a name
/// of its own in the one Parameter Store the router mounts.
const NAME_PARAMETER: &str = "ParameterName";

/// The Systems Manager API operation the `AWS::SSM::Parameter` provider carries a change out
/// with: the one call that "create[s] or update[s] a parameter in Parameter Store".
const PUT_PARAMETER: &str = "PutParameter";

/// The `HandlerErrorCode` the provider of this type files a refusal of that call under — one of
/// the model's own values
/// (`smithy_query(query="shape", shape="HandlerErrorCode")`).
const GENERAL_SERVICE_EXCEPTION: &str = "GeneralServiceException";

/// The content size a parameter of the standard tier holds, in characters — the tier a
/// declaration naming none resolves to (AWS Systems Manager's `PutParameter$Tier`: "Standard
/// parameters have a content size limit of 4 KB"). The row past the ceiling is built from it so
/// this suite restates no bound of its own.
const STANDARD_VALUE_LIMIT: usize = 4 * 1024;

/// How the row's declaration READS the value of the template parameter the update changes.
#[derive(Debug, Clone, Copy)]
enum Reads {
    /// `{"Ref": "<parameter>"}`.
    Ref,
    /// `{"Fn::Sub": "${<parameter>}"}`.
    Substituted,
}

impl Reads {
    /// The template whose single resource declares its `Value` this way.
    fn template(self) -> String {
        let value = match self {
            Self::Ref => format!("{{\"Ref\":\"{VALUE_PARAMETER}\"}}"),
            Self::Substituted => format!("{{\"Fn::Sub\":\"${{{VALUE_PARAMETER}}}\"}}"),
        };
        format!(
            "{{\"Parameters\":{{\"{NAME_PARAMETER}\":{{\"Type\":\"String\"}},\
             \"{VALUE_PARAMETER}\":{{\"Type\":\"String\"}}}},\
             \"Resources\":{{\"{LOGICAL_ID}\":{{\"Type\":\"AWS::SSM::Parameter\",\
             \"Properties\":{{\"Name\":{{\"Ref\":\"{NAME_PARAMETER}\"}},\
             \"Type\":\"String\",\"Value\":{value}}}}}}}}}"
        )
    }
}

/// One row: the stack, how its declaration reads the changed value, and the value the update
/// resolves to that Systems Manager will not store.
struct Row {
    case: &'static str,
    stack: &'static str,
    parameter_name: &'static str,
    reads: Reads,
    accepted: &'static str,
    refused: String,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Ref-resolved value cleared to the empty string, under the value's floor",
            stack: "ssm-refused-empty",
            parameter_name: "/stacks/refused-empty",
            reads: Reads::Ref,
            accepted: "the-accepted-value",
            refused: String::new(),
        },
        Row {
            case: "an Fn::Sub-resolved value cleared to the empty string",
            stack: "ssm-refused-empty-sub",
            parameter_name: "/stacks/refused-empty-sub",
            reads: Reads::Substituted,
            accepted: "also-accepted",
            refused: String::new(),
        },
        Row {
            case: "a value one character past the standard tier's content size",
            stack: "ssm-refused-oversize",
            parameter_name: "/stacks/refused-oversize",
            reads: Reads::Ref,
            accepted: "small-enough",
            refused: "v".repeat(STANDARD_VALUE_LIMIT + 1),
        },
    ]
}

/// The `Parameters` members a call carries for `values`, indexed from 1 as an AWS SDK sends
/// them.
fn parameter_members(values: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut members = Vec::new();
    for (index, (key, value)) in values.iter().enumerate() {
        let position = index + 1;
        members.push(member(
            &format!("Parameters.member.{position}.ParameterKey"),
            key,
        ));
        members.push(member(
            &format!("Parameters.member.{position}.ParameterValue"),
            value,
        ));
    }
    members
}

/// The `(ParameterKey, ParameterValue)` pairs a `DescribeStacks` body reports.
fn reported_parameters(xml: &str) -> Vec<(String, String)> {
    xml_texts(xml, "ParameterKey")
        .into_iter()
        .zip(xml_texts(xml, "ParameterValue"))
        .collect()
}

#[tokio::test]
async fn a_resolved_parameter_value_systems_manager_refuses_rolls_the_update_back() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let template = row.reads.template();

        let (code, body) = create_stack(
            &router,
            row.stack,
            &template,
            &parameter_members(&[
                (NAME_PARAMETER, row.parameter_name),
                (VALUE_PARAMETER, row.accepted),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let created = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            created,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete before the update, got {created:?}"
        );
        assert_eq!(
            parameter_value(&router, row.parameter_name).await.as_deref(),
            Some(row.accepted),
            "case {case:?}: expected the create to write the accepted value in Parameter Store"
        );

        // The only change the update makes is the resolved value of one template parameter.
        let mut updated = vec![
            member("StackName", row.stack),
            member("UsePreviousTemplate", "true"),
        ];
        updated.extend(parameter_members(&[
            (NAME_PARAMETER, row.parameter_name),
            (VALUE_PARAMETER, &row.refused),
        ]));
        let (code, body) = call(&router, "UpdateStack", &updated).await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200 — the template is well formed and the \
             refusal is the owning service's, got {code} {body}"
        );

        // Polled for: the update's conclusion, and the rollback a failed one owes, are each due
        // at an instant this service records.
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected a refused value to fail the update and roll it back, got \
             {settled:?}"
        );

        // The resource's own timeline: the update attempted, refused, then put back by the
        // rollback. Oldest first, which is the reverse of the wire order.
        let mut resource_events =
            resource_event_statuses(&router, case, row.stack, LOGICAL_ID).await;
        resource_events.reverse();
        let update_leg: Vec<String> = resource_events
            .into_iter()
            .skip_while(|recorded| recorded != resource_status::UPDATE_IN_PROGRESS)
            .collect();
        assert_eq!(
            update_leg,
            vec![
                resource_status::UPDATE_IN_PROGRESS,
                resource_status::UPDATE_FAILED,
                resource_status::UPDATE_IN_PROGRESS,
                resource_status::UPDATE_COMPLETE,
            ],
            "case {case:?}: expected the resource to be attempted, refused and put back"
        );

        // What the resource's failure REPORTS: the provider's own fixed sentence naming the
        // call it was carrying out, the token of the resource request it answered, and the
        // class that provider files such a refusal under. None of the owning service's own
        // wording is passed off as the provider's.
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            LOGICAL_ID,
            resource_status::UPDATE_FAILED,
        )
        .await;
        let (quoted, token, class) = envelope_parts(case, &reason);
        assert_eq!(
            quoted,
            format!("Error occurred during operation '{PUT_PARAMETER}'."),
            "case {case:?}: expected the provider's sentence naming the refused call, got \
             {reason:?}"
        );
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the token of the resource request, got {token:?}"
        );
        assert_eq!(
            class, GENERAL_SERVICE_EXCEPTION,
            "case {case:?}: expected the class this provider files such a refusal under, got \
             {reason:?}"
        );

        // The stack's own transitions: the update, the rollback it opened naming the resource
        // that failed it, its cleanup, and the completed rollback.
        let own: Vec<(String, String)> = stack_own_events(&router, case, row.stack)
            .await
            .into_iter()
            .map(|event| (event.resource_status, event.reason))
            .skip_while(|(recorded, _)| recorded != status::UPDATE_IN_PROGRESS)
            .collect();
        let expected_reason = resource_failure_summary(failed_action::UPDATE, [LOGICAL_ID]);
        assert_eq!(
            own,
            vec![
                (
                    status::UPDATE_IN_PROGRESS.to_string(),
                    USER_INITIATED.to_string()
                ),
                (
                    status::UPDATE_ROLLBACK_IN_PROGRESS.to_string(),
                    expected_reason
                ),
                (
                    status::UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS.to_string(),
                    String::new()
                ),
                (status::UPDATE_ROLLBACK_COMPLETE.to_string(), String::new()),
            ],
            "case {case:?}: expected the stack's own rollback timeline"
        );

        // And the value in force, in the owning service and on the stack, is the one the last
        // accepted deployment put there.
        assert_eq!(
            parameter_value(&router, row.parameter_name).await.as_deref(),
            Some(row.accepted),
            "case {case:?}: expected the rollback to leave the previous value in Parameter Store"
        );
        let (code, body) = describe_stack(&router, row.stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200, got {code} {body}"
        );
        let reported = reported_parameters(&body);
        assert_eq!(
            reported,
            vec![
                (NAME_PARAMETER.to_string(), row.parameter_name.to_string()),
                (VALUE_PARAMETER.to_string(), row.accepted.to_string()),
            ],
            "case {case:?}: expected the stack to keep the parameter set it last deployed, got \
             {reported:?}"
        );
    }
}
