// SPDX-License-Identifier: CC0-1.0

//! The PHYSICAL RESOURCE ID of a resource whose type CloudFormation serves ITSELF, end to end
//! over the awsQuery wire.
//!
//! RULE under test: **a resource of a type CloudFormation serves itself — one whose deployment
//! asks no owning service for anything, so nothing is created under a name — reports the opaque
//! identifier CloudFormation ISSUES it, in the 8-4-4-4-12 lowercase-hexadecimal form every
//! identifier this service mints carries, and never the `<stack name>-<logical id>-<unique id>`
//! name CloudFormation generates for a resource an owning service creates under a name the
//! template did not state.** That identifier carries nothing of the stack's or the resource's
//! names, every reader of the record reports the one value, it is stable across reads and across
//! a redeploy of the same declaration, and two records never share one.
//!
//! `state::resource_types::BUILT_IN_RESOURCE_TYPES` is that set — the inert version report an
//! `AWS::CDK::Metadata` declaration is, today — and the rows are driven over every entry of it
//! rather than over one spelling, so an entry added there is held to the same rule.
//!
//! The rows differ along what the rule generalises over: the logical id the record is declared
//! under (the one the AWS CDK emits, a short one and a long one), how many such records one
//! stack declares (one and two), what the declaration carries (a version report, no properties
//! at all, a long report), whether a resource of a PUBLISHED type is deployed beside it — which
//! must go on carrying the name its owning service created it under — and the length of the
//! stack's own name. One row's declaration is then deployed again under a second stack name,
//! which is what says the identifier is a function of neither name.
//!
//! `cdk_metadata_resource_type.rs` owns the rule that such a declaration is ACCEPTED and
//! deployed inertly (and that its id is stable across an in-place update); this suite owns what
//! that id IS.

use serde_json::{json, Map, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::BUILT_IN_RESOURCE_TYPES;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{
    call, create_stack, is_a_request_id, member, router_with_engine, xml_blocks, xml_text,
};
use crate::list_stack_resources::list_stack_resources;
use crate::stack_lifecycle::describe_stack;
use crate::stack_resources::{element, resources_of, wire_resources};

/// The logical id the AWS CDK gives the record it adds to every stack it synthesizes.
const CDK_LOGICAL_ID: &str = "CDKMetadata";

/// A property value of the form the CDK encodes its version report in, and a longer one.
const ANALYTICS: &str = "v2:deflate64:H4sIAAAAAAAA";
const LONG_ANALYTICS: &str = "v2:deflate64:aws-cdk-lib.Stack=2.0.0,\
                              aws-cdk-lib.aws_s3.Bucket=2.0.0,\
                              aws-cdk-lib.aws_sns.Topic=2.0.0";

/// The property that report is carried in (AWS CDK Developer Guide, "Version reporting").
const ANALYTICS_PROPERTY: &str = "Analytics";

/// The logical id and the declared name of the resource of a PUBLISHED type a row may deploy
/// beside the inert records: a topic, whose `Ref` is the ARN Amazon SNS keys it by and whose
/// physical id is therefore NOT of the issued form.
const TOPIC_LOGICAL_ID: &str = "Topic";

/// One row: the records of a built-in type one stack declares, and what it declares beside them.
struct Row {
    case: &'static str,
    /// What this row's stack name ends in — also what makes the name as long as the row needs.
    suffix: &'static str,
    /// The logical ids the template declares the built-in type under, each with the report it
    /// carries (`None` for a declaration with no `Properties` at all).
    declared: &'static [(&'static str, Option<&'static str>)],
    /// Whether the template also deploys a topic of its own beside those records.
    beside_a_published_type: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the declaration the CDK synthesizes",
        suffix: "cdk",
        declared: &[(CDK_LOGICAL_ID, Some(ANALYTICS))],
        beside_a_published_type: false,
    },
    Row {
        case: "a short logical id and no properties at all, beside a resource of a published type",
        suffix: "bare",
        declared: &[("M", None)],
        beside_a_published_type: true,
    },
    Row {
        case: "two records of one stack, one of them carrying a long report",
        suffix: "two",
        declared: &[
            (CDK_LOGICAL_ID, Some(ANALYTICS)),
            ("StackVersionReportRecordedBySynthesis", Some(LONG_ANALYTICS)),
        ],
        beside_a_published_type: false,
    },
    Row {
        case: "a stack name long enough for a generated name to have been shortened",
        suffix: "a-stack-name-long-enough-that-a-generated-name-would-lose-characters",
        declared: &[(CDK_LOGICAL_ID, Some(ANALYTICS))],
        beside_a_published_type: true,
    },
];

/// The stack name one row runs under: the type's segments, lower-cased — which is inside a stack
/// name's own alphabet — and the row's suffix.
fn stack_name_for(resource_type: &str, suffix: &str) -> String {
    let spelled = resource_type.replace("::", "-").to_ascii_lowercase();
    format!("{spelled}-{suffix}")
}

/// The topic name a row's own resource is declared with.
fn topic_name_for(stack_name: &str) -> String {
    format!("{stack_name}-topic")
}

/// The template one row submits.
fn template_of(resource_type: &str, row: &Row, stack_name: &str) -> String {
    let mut resources = Map::new();
    for (logical_id, analytics) in row.declared {
        let mut declaration = Map::new();
        declaration.insert("Type".to_string(), json!(resource_type));
        if let Some(analytics) = analytics {
            declaration.insert(
                "Properties".to_string(),
                json!({ ANALYTICS_PROPERTY: analytics }),
            );
        }
        resources.insert((*logical_id).to_string(), Value::Object(declaration));
    }
    if row.beside_a_published_type {
        resources.insert(
            TOPIC_LOGICAL_ID.to_string(),
            json!({
                "Type": "AWS::SNS::Topic",
                "Properties": { "TopicName": topic_name_for(stack_name) }
            }),
        );
    }
    json!({ "Resources": resources }).to_string()
}

/// Whether `value` is the identifier CloudFormation ISSUES such a record: the 8-4-4-4-12
/// lowercase-hexadecimal form, read through the harness's ONE reading of that form rather than a
/// second spelling of it.
fn is_an_issued_identity(value: &str) -> bool {
    is_a_request_id(value)
}

/// Create the row's stack and settle it, answering the stack id the create reported.
async fn deploy(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    stack_name: &str,
    template: &str,
) -> String {
    let (status_code, body) = create_stack(router, stack_name, template, &[]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected CreateStack to accept the template, got {status_code} {body}"
    );
    let stack_id = xml_text(&body, "StackId").unwrap_or_default();
    // The clock is pulled forward rather than waited on: a stack's terminal status becomes due a
    // span after the call that started it, and the resources it deploys take one of their own.
    for _ in 0..4 {
        settle_the_store(router, engine).await;
    }
    let (status_code, body) = describe_stack(router, stack_name).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected the stack to complete, got {status_code} {body}"
    );
    stack_id
}

/// The `PhysicalResourceId` `DescribeStackResources` reports `logical_id` under.
async fn described_physical_id(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status_code, body) = resources_of(router, stack).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected DescribeStackResources to answer, got {status_code} {body}"
    );
    let reported = wire_resources(&body);
    let found = reported
        .iter()
        .find(|resource| resource.logical_id.as_deref() == Some(logical_id));
    let Some(found) = found else {
        panic!("case {case:?}: expected a resource reported under {logical_id:?}, got {reported:?}")
    };
    assert_eq!(
        found.status.as_deref(),
        Some(resource_status::CREATE_COMPLETE),
        "case {case:?}: expected {logical_id:?} at {:?}, got {:?}",
        resource_status::CREATE_COMPLETE,
        found.status
    );
    found.physical_id.clone().unwrap_or_default()
}

/// The `PhysicalResourceId` `ListStackResources` summarises `logical_id` under.
async fn summarised_physical_id(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status_code, body) = list_stack_resources(router, &[member("StackName", stack)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected ListStackResources to answer, got {status_code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .find(|entry| element(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .and_then(|entry| element(entry, "PhysicalResourceId"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {logical_id:?} summarised with a physical id, got {body}")
        })
}

/// The `PhysicalResourceId` `DescribeStackResource` reports for `logical_id`.
async fn detailed_physical_id(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status_code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected DescribeStackResource to answer, got {status_code} {body}"
    );
    element(&body, "PhysicalResourceId").unwrap_or_default()
}

/// Whether the stack's own event log carries `physical_id` for `logical_id`.
async fn events_carry(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
    physical_id: &str,
) -> bool {
    let (status_code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected DescribeStackEvents to answer, got {status_code} {body}"
    );
    xml_blocks(&body, "member").iter().any(|entry| {
        element(entry, "LogicalResourceId").as_deref() == Some(logical_id)
            && element(entry, "PhysicalResourceId").as_deref() == Some(physical_id)
    })
}

/// RULE: every record of a type CloudFormation serves itself carries an ISSUED identity — the
/// 8-4-4-4-12 form, carrying neither the stack's name nor the record's logical id — every reader
/// reports that one value, it is stable across reads, and no two records share one; a resource of
/// a PUBLISHED type deployed beside them still carries the name its owning service created it
/// under.
#[tokio::test]
async fn a_record_cloudformation_serves_itself_carries_an_issued_identity() {
    let (router, engine) = router_with_engine();
    // Every id this test saw, so that no two records of any row share one.
    let mut issued: Vec<(String, String)> = Vec::new();
    for resource_type in BUILT_IN_RESOURCE_TYPES {
        for row in ROWS {
            let case = row.case;
            let stack_name = stack_name_for(resource_type, row.suffix);
            let template = template_of(resource_type, row, &stack_name);
            deploy(case, &router, &engine, &stack_name, &template).await;

            for (logical_id, _) in row.declared {
                let physical = described_physical_id(case, &router, &stack_name, logical_id).await;
                assert!(
                    is_an_issued_identity(&physical),
                    "case {case:?}: expected {logical_id:?} to carry an issued 8-4-4-4-12 \
                     identifier, got {physical:?}"
                );
                // ...which is NOT the generated name: neither the form CloudFormation builds one
                // in nor any part of the two names it is built from.
                let generated = format!("{stack_name}-{logical_id}-");
                assert!(
                    !physical.starts_with(&generated),
                    "case {case:?}: expected {logical_id:?} not to carry a generated name, got \
                     {physical:?}"
                );
                let lowered = physical.to_ascii_lowercase();
                assert!(
                    !lowered.contains(&stack_name.to_ascii_lowercase())
                        && !lowered.contains(&logical_id.to_ascii_lowercase()),
                    "case {case:?}: expected the identifier of {logical_id:?} to carry neither \
                     name, got {physical:?}"
                );

                // Every reader of the record reports the one value...
                let summarised =
                    summarised_physical_id(case, &router, &stack_name, logical_id).await;
                assert_eq!(
                    summarised, physical,
                    "case {case:?}: expected ListStackResources to report {physical:?} for \
                     {logical_id:?}, got {summarised:?}"
                );
                let detailed = detailed_physical_id(case, &router, &stack_name, logical_id).await;
                assert_eq!(
                    detailed, physical,
                    "case {case:?}: expected DescribeStackResource to report {physical:?} for \
                     {logical_id:?}, got {detailed:?}"
                );
                assert!(
                    events_carry(case, &router, &stack_name, logical_id, &physical).await,
                    "case {case:?}: expected the stack's events to carry {physical:?} for \
                     {logical_id:?}"
                );

                // ...and reading it changes nothing: the same id comes back.
                let again = described_physical_id(case, &router, &stack_name, logical_id).await;
                assert_eq!(
                    again, physical,
                    "case {case:?}: expected the identifier of {logical_id:?} to be stable across \
                     reads, got {physical:?} then {again:?}"
                );

                let held = issued.iter().find(|(_, seen)| *seen == physical);
                assert!(
                    held.is_none(),
                    "case {case:?}: expected the identifier of {logical_id:?} to be its own, but \
                     {physical:?} is already held by {:?}",
                    held.map(|(by, _)| by)
                );
                issued.push((format!("{stack_name}/{logical_id}"), physical));
            }

            // The resource of a PUBLISHED type beside them is untouched by the rule: its physical
            // id is the one its owning service keys it by, built from the declared name.
            if row.beside_a_published_type {
                let topic =
                    described_physical_id(case, &router, &stack_name, TOPIC_LOGICAL_ID).await;
                let declared = topic_name_for(&stack_name);
                assert!(
                    topic.ends_with(&declared) && !is_an_issued_identity(&topic),
                    "case {case:?}: expected the topic to carry the identity Amazon SNS keys \
                     {declared:?} by, got {topic:?}"
                );
            }
        }
    }
    assert!(
        issued.len() >= ROWS.len(),
        "expected every row's records to have been read, got {issued:?}"
    );
}

/// RULE, the other half of "the identifier is CloudFormation's own": it is a function of neither
/// name the generated form is built from — the SAME declaration deployed under a second stack
/// name carries a different identifier — and a redeploy of the same declaration keeps it, so a
/// client that recorded one goes on reaching the same record.
#[tokio::test]
async fn an_issued_identity_is_the_records_own_and_survives_a_redeploy() {
    let (router, engine) = router_with_engine();
    for resource_type in BUILT_IN_RESOURCE_TYPES {
        let case = *resource_type;
        // One declaration, two stacks: nothing but the stack differs.
        let row = &ROWS[0];
        let mut identities = Vec::new();
        for suffix in ["first", "second"] {
            let stack_name = stack_name_for(resource_type, suffix);
            let template = template_of(resource_type, row, &stack_name);
            deploy(case, &router, &engine, &stack_name, &template).await;
            let physical =
                described_physical_id(case, &router, &stack_name, CDK_LOGICAL_ID).await;
            assert!(
                is_an_issued_identity(&physical),
                "case {case:?}: expected an issued identifier in {stack_name:?}, got {physical:?}"
            );
            identities.push((stack_name, physical));
        }
        let [(first_stack, first), (second_stack, second)] = &identities[..] else {
            panic!("case {case:?}: expected both stacks to have been read, got {identities:?}")
        };
        assert_ne!(
            first, second,
            "case {case:?}: expected the records of {first_stack:?} and {second_stack:?} to carry \
             identifiers of their own, got {first:?} twice"
        );

        // A redeploy of the same declaration keeps the identifier the first one issued.
        let template = template_of(resource_type, row, first_stack);
        let (status_code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", first_stack),
                member("TemplateBody", &template),
            ],
        )
        .await;
        // A template that changed in nothing is refused as having no updates to perform; either
        // answer is the service's own, and what this asserts is the identifier after it.
        assert!(
            status_code == 200 || status_code == 400,
            "case {case:?}: expected UpdateStack to answer, got {status_code} {body}"
        );
        for _ in 0..4 {
            settle_the_store(&router, &engine).await;
        }
        let after = described_physical_id(case, &router, first_stack, CDK_LOGICAL_ID).await;
        assert_eq!(
            &after, first,
            "case {case:?}: expected the redeploy to keep {first:?}, got {after:?}"
        );
    }
}
