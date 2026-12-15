// SPDX-License-Identifier: CC0-1.0

//! REFUSING `UpdateTerminationProtection` on a stack NESTED in another, end to end over the
//! awsQuery wire.
//!
//! RULE: termination protection belongs to the stack at the TOP of a nesting hierarchy — "for
//! nested stacks, termination protection is set on the root stack and can't be changed directly
//! on the nested stack" — so a request to change it on any stack BELOW the top is refused
//! `400 ValidationError` with
//! `Termination protection cannot be updated due to stack [<stack id>] being a substack`,
//! whose only variable part is the id of the substack the request addressed: the refusal names
//! exactly ONE stack and no other stack of the hierarchy, nothing is written for it, and the
//! same request against the top-level stack is carried out.
//!
//! The rows differ along what the rule generalises over: the DEPTH of the addressed stack (the
//! first level of nesting and the second), how the request NAMES it (by stack name and by stack
//! id — both forms `StackName` takes), which way the request asks the flag to go (on and off),
//! and whether the hierarchy's root carries protection at all while the refusal is asked for.
//!
//! Nothing here sleeps for a span the emulator owes: the store's due instants are pulled into
//! the past and an ordinary read settles it ([`settle_the_store`]), and the deployment's status
//! is read through the harness's poll-for-the-condition waiter.

use serde_json::json;

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{
    call, create_stack, member, physical_resource_id, refusal, router_with_engine, settled_stack,
    store, xml_text, REGION,
};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_lifecycle::describe_stack;
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The error code every awsQuery refusal of this service carries. The model declares no error
/// for this operation, so the refusal is the protocol's common one.
const VALIDATION_ERROR: &str = "ValidationError";

/// The top-level stack of the hierarchy the cases drive.
const ROOT_STACK: &str = "protect-nesting";

/// The key the first level's template is staged under.
const CHILD_KEY: &str = "protect-nesting-child.json";

/// The key the second level's template is staged under.
const GRANDCHILD_KEY: &str = "protect-nesting-grandchild.json";

/// The logical id each level declares the level below it under.
const CHILD_ID: &str = "Child";
const GRANDCHILD_ID: &str = "Kid";

/// How a request names the stack it is about: both forms `StackName` takes.
#[derive(Clone, Copy, Debug)]
enum Named {
    ByName,
    ById,
}

/// Which stack of the hierarchy a row addresses.
#[derive(Clone, Copy, Debug)]
enum Addressed {
    /// The stack the root's own `AWS::CloudFormation::Stack` resource created.
    FirstLevel,
    /// The stack that stack's own nested-stack resource created, one level further down.
    SecondLevel,
}

/// One row of the refusal table.
#[derive(Debug)]
struct Row {
    case: &'static str,
    addressed: Addressed,
    named: Named,
    /// Which way the row asks the flag to go.
    enable: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the first level of nesting, addressed by stack id, switching protection on",
        addressed: Addressed::FirstLevel,
        named: Named::ById,
        enable: true,
    },
    Row {
        case: "the first level of nesting, addressed by stack name, switching protection off",
        addressed: Addressed::FirstLevel,
        named: Named::ByName,
        enable: false,
    },
    Row {
        case: "the second level of nesting, addressed by stack id, switching protection on",
        addressed: Addressed::SecondLevel,
        named: Named::ById,
        enable: true,
    },
    Row {
        case: "the second level of nesting, addressed by stack name, switching protection off",
        addressed: Addressed::SecondLevel,
        named: Named::ByName,
        enable: false,
    },
];

/// The sentence this service refuses a protection change on a substack with, as AWS words it:
/// everything outside the brackets is fixed, and the one variable part is the id of the stack
/// the request addressed.
fn expected_refusal(stack_id: &str) -> String {
    format!("Termination protection cannot be updated due to stack [{stack_id}] being a substack")
}

/// A template declaring one nested stack, whose own template is the staged object `key`.
fn template_nesting(logical_id: &str, key: &str) -> String {
    json!({
        "Resources": {
            logical_id: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(key)}
            }
        }
    })
    .to_string()
}

/// The deepest level's template: one resource of its own, so the level really is a stack with
/// something in it.
fn leaf_template() -> String {
    json!({
        "Resources": {
            "Data": {"Type": "AWS::S3::Bucket", "Properties": {}}
        }
    })
    .to_string()
}

/// Ask `UpdateTerminationProtection` for one stack, by whichever name the row addresses it.
async fn protect(
    router: &smithy_server_runtime::MultiServiceRouter,
    stack: &str,
    enable: bool,
) -> (u16, String) {
    call(
        router,
        "UpdateTerminationProtection",
        &[
            member("StackName", stack),
            member(
                "EnableTerminationProtection",
                if enable { "true" } else { "false" },
            ),
        ],
    )
    .await
}

/// The flag one stack carries ON ITS OWN RECORD, read off the store rather than off a read of
/// the stack: what a nested stack REPORTS is the root's flag, so only the record says whether a
/// refused request wrote anything for the stack it addressed.
fn flag_on_the_record(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    case: &str,
    stack_id: &str,
) -> bool {
    let state = store(engine);
    let held = state.lock();
    held.stacks
        .iter()
        .find(|stack| stack.stack_id == stack_id)
        .unwrap_or_else(|| panic!("case {case:?}: expected the store to hold {stack_id}"))
        .enable_termination_protection
}

/// What `DescribeStacks` reports for one stack's `EnableTerminationProtection`.
async fn reported_flag(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    stack: &str,
) -> String {
    let (code, body) = describe_stack(router, stack).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
    );
    xml_text(&body, "EnableTerminationProtection").unwrap_or_default()
}

#[tokio::test]
async fn termination_protection_cannot_be_changed_on_a_stack_nested_in_another() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(&router, GRANDCHILD_KEY, &leaf_template()).await;
    stage(
        &router,
        CHILD_KEY,
        &template_nesting(GRANDCHILD_ID, GRANDCHILD_KEY),
    )
    .await;

    // A hierarchy two levels deep: the root nests one stack, and that stack nests another.
    let root_template = template_nesting(CHILD_ID, CHILD_KEY);
    let (code, body) = create_stack(&router, ROOT_STACK, &root_template, &[]).await;
    assert_eq!(
        code, 200,
        "case \"the hierarchy\": CreateStack must be accepted, got {code} {body}"
    );
    // Each level's creation completes an instant after the one that started it: the due
    // instants are pulled into the past and an ordinary read materialises them, level by level.
    for _ in 0..8 {
        settle_the_store(&router, &engine).await;
    }
    let described = settled_stack("the hierarchy", &router, REGION, ROOT_STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case \"the hierarchy\": expected the root to come up, got {described}"
    );
    let root_id = xml_text(&described, "StackId").unwrap_or_default();

    let child_id = physical_resource_id(&router, "the hierarchy", ROOT_STACK, CHILD_ID).await;
    let grandchild_id =
        physical_resource_id(&router, "the hierarchy", &child_id, GRANDCHILD_ID).await;
    for (what, id) in [("the first level", &child_id), ("the second level", &grandchild_id)] {
        assert!(
            id.starts_with("arn:"),
            "case \"the hierarchy\": expected {what} to report a stack id of its own, got {id:?}"
        );
    }
    let child_name = xml_text(&describe_stack(&router, &child_id).await.1, "StackName")
        .unwrap_or_default();
    let grandchild_name = xml_text(
        &describe_stack(&router, &grandchild_id).await.1,
        "StackName",
    )
    .unwrap_or_default();

    // The refusal holds whatever the root's own flag is: the stack a request may change it on
    // is the top of the hierarchy, not the value it currently carries.
    for root_protected in [false, true] {
        let case = if root_protected {
            "the root protected"
        } else {
            "the root unprotected"
        };
        let (code, body) = protect(&router, ROOT_STACK, root_protected).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the top-level stack's own protection must be carried out, got {code} \
             {body}"
        );
        assert_eq!(
            xml_text(&body, "StackId").as_deref(),
            Some(root_id.as_str()),
            "case {case:?}: expected the accepted call to answer the root's stack id, got {body}"
        );
        let in_force = if root_protected { "true" } else { "false" };
        for (what, stack) in [
            ("the root", &root_id),
            ("the first level", &child_id),
            ("the second level", &grandchild_id),
        ] {
            let reported = reported_flag(&router, case, stack).await;
            assert_eq!(
                reported, in_force,
                "case {case:?}: expected {what} to report the root's flag {in_force}, got \
                 {reported:?}"
            );
        }

        for row in ROWS {
            let row_case = format!("{case}, {}", row.case);
            let (addressed_id, addressed_name, above) = match row.addressed {
                Addressed::FirstLevel => (&child_id, &child_name, vec![&root_id]),
                Addressed::SecondLevel => {
                    (&grandchild_id, &grandchild_name, vec![&root_id, &child_id])
                }
            };
            let names = match row.named {
                Named::ById => addressed_id.as_str(),
                Named::ByName => addressed_name.as_str(),
            };
            let (code, body) = protect(&router, names, row.enable).await;
            assert_eq!(
                code, 400,
                "case {row_case:?}: changing protection on a substack must be refused, got \
                 {code} {body}"
            );
            let (reported_code, message) = refusal(&body);
            assert_eq!(
                reported_code, VALIDATION_ERROR,
                "case {row_case:?}: expected {VALIDATION_ERROR}, got {reported_code:?} with \
                 {message:?}"
            );
            let expected = expected_refusal(addressed_id);
            assert_eq!(
                message, expected,
                "case {row_case:?}: expected the refusal to read {expected:?}, got {message:?}"
            );
            // Exactly ONE stack is named, and it is the one the request addressed: no other
            // stack of the hierarchy is disclosed in the refusal.
            assert_eq!(
                message.matches('[').count(),
                1,
                "case {row_case:?}: expected the refusal to name one stack, got {message:?}"
            );
            for other in above {
                assert!(
                    !message.contains(other.as_str()),
                    "case {row_case:?}: expected {other:?} not to be named in the refusal, got \
                     {message:?}"
                );
            }
            // ...and the refused request wrote nothing: the addressed stack's own record still
            // carries the flag it was created with, and the root's is the one the case set.
            let written = flag_on_the_record(&engine, &row_case, addressed_id);
            assert!(
                !written,
                "case {row_case:?}: expected the refused request to write nothing on the \
                 substack, got {written}"
            );
            let root_flag = flag_on_the_record(&engine, &row_case, &root_id);
            assert_eq!(
                root_flag, root_protected,
                "case {row_case:?}: expected the root's own flag to stay {root_protected}, got \
                 {root_flag}"
            );
        }
    }
}
