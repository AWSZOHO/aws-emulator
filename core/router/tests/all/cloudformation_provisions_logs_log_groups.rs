// SPDX-License-Identifier: CC0-1.0

//! The husk of a suite that MOVED into the crate that makes the calls it was about, keeping
//! ONLY the deletion wait its siblings here import.
//!
//! What it held — every form of `AWS::Logs::LogGroup` declaration created in Amazon CloudWatch
//! Logs with the retention, class and tags the template gives it, deleted with the stack, and
//! a later deployment's changed retention reaching the group the stack already has — needs TWO
//! services, CloudFormation and CloudWatch Logs, and the CloudFormation crate's own test target
//! mounts both on one engine (`logs_and_iot_resources.rs` and `logs_group_children_resources.rs`
//! beside it do exactly that). So it now lives there, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/logs_log_groups_provisioned_by_a_stack.rs`,
//! with every row, every expected value and every assertion it had.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose services the OWNING crate already links costs this target its whole reach and
//! buys it nothing.
//!
//! [`wait_for_stack_gone`] stays because five suites of THIS target import it
//! (`apigateway_iam_authorization_debug_lifecycle`, `cloudformation_codeconnections_provisioning`,
//! `cloudformation_provisions_serverlessrepo_applications`,
//! `cloudformation_sfn_lambda_published_handles` and
//! `cloudformation_stack_owned_log_group_outlives_ad_hoc_cleanup`): the wait a deleted stack is
//! read through is written once for this target, and a crate's own test target cannot borrow a
//! helper from another's.

use std::time::Duration;

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element};

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The `StackStatus` a stack whose deletion has finished reports.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// How often, and how many times, a stack is asked for its status. A deletion finishes once
/// the services that own its resources have taken them away, which no fixed sleep can name.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const POLLS: usize = 400;

/// A SigV4 `Authorization` header whose credential scope names CloudFormation, which is what
/// routes the request and what the handler reads its Region from. The signature is never
/// checked: the routers of this target run with request authentication off.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/cloudformation/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// `DescribeStacks` for one stack over its awsQuery wire.
async fn describe_stacks(router: &MultiServiceRouter, stack_name: &str) -> (u16, String) {
    let body = format!(
        "Action=DescribeStacks&Version=2010-05-15&StackName={}",
        form_encode(stack_name)
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization())
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Poll until the stack's deletion has finished: a deleted stack reports `DELETE_COMPLETE`
/// and is then no longer addressable by its NAME, so either answer ends the wait. `false` is
/// a stack still being deleted when the budget ran out, with the last answer read.
///
/// `pub(crate)` because more than one suite deletes a stack and then asks what its owning
/// services still hold: the wait is written once, so two suites cannot disagree about when a
/// deletion has finished.
pub(crate) async fn wait_for_stack_gone(
    router: &MultiServiceRouter,
    stack_name: &str,
) -> (bool, String) {
    let mut last = String::new();
    for _ in 0..POLLS {
        let (status, body) = describe_stacks(router, stack_name).await;
        last = body;
        if status != 200 || opt_element(&last, "StackStatus").as_deref() == Some(DELETE_COMPLETE) {
            return (true, last);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    (false, last)
}
