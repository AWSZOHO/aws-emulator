// SPDX-License-Identifier: CC0-1.0

//! The PERMISSION DIFFERENTIAL of the deployment in
//! [`crate::cfn_declared_pipe_delivers_to_a_long_polling_consumer`]: what the pipe whose
//! execution role admits the calls that MOVE a record does, beside what the pipe whose role
//! withholds the record-taking call does, over the resources of ONE stack.
//!
//! RULE: **a pipe's execution role decides every call its stages make, and nothing else does —
//! so a pipe whose role admits the source's `sqs:ReceiveMessage`/`sqs:DeleteMessage` and the
//! target's `lambda:InvokeFunction` delivers its source record and consumes it, while a pipe
//! whose role grants only a source call that does NOT take the records
//! (`sqs:GetQueueAttributes`) is still ACCEPTED, comes to rest in a startup state
//! `DescribePipe` reports (`RUNNING`, `START_FAILED` or `CREATE_FAILED`), invokes its target
//! zero times, and leaves its record AVAILABLE for retrieval on its own source with nothing in
//! flight — and HOW the under-permissioned pipe came to exist decides none of it: a pipe
//! DECLARED as an `AWS::Pipes::Pipe` beside the correctly scoped one in the SAME stack behaves
//! exactly as one `CreatePipe` added over that stack's resources afterwards, and neither
//! keeps the stack from reaching `CREATE_COMPLETE` or the correctly scoped pipe from
//! delivering.**
//!
//! Nothing decides this synchronously: neither `CreatePipe`'s model nor the service's documented
//! behaviour makes the call validate that the `RoleArn` can poll the `Source`, so a role that
//! withholds the record-taking call alone is a pipe that exists and moves nothing — which is why
//! the withheld leg is graded against the DELIVERING one and never on its own. "Nothing arrived"
//! means "correctly withheld" only once something else arrived through the same wiring; a pipe
//! that never ran at all answers the negative leg identically.
//!
//! What is new here against [`crate::pipes_sqs_source_lambda_target_delivery`], which spans the
//! roles that withhold the source's receive beside one that withholds every source call: the
//! role driven here grants EXACTLY the one source call that is not the record-taking one, which
//! is the shape that separates "the pipe could not reach its source at all" (it cannot be
//! brought up) from "the pipe may look at its source and not take from it" (it comes up and
//! moves nothing) — and the table below spans how that pipe came to exist, which is what a
//! client writing this differential chooses between: a second `AWS::Pipes::Pipe` in the one
//! template, or a `CreatePipe` over the resources the deployment published.
//!
//! Every wait is on a CONDITION with a generous deadline, and nothing asserts on elapsed time.

use std::time::Instant;

use serde_json::json;

use crate::cfn_declared_pipe_delivers_to_a_long_polling_consumer::{
    build_router, collected, counted, deployed, drained, driven, pipes, published, send,
    settled_pipe, template, template_declaring_both_pipes, AVAILABLE, IN_FLIGHT, LOOK_AGAIN,
    QUIET, TERMINAL_STARTUP_STATES,
};

/// The `WaitTimeSeconds` the positive control's consumer reads with: its poll is in flight
/// before the record is sent, which is how a client watching a queue reads one.
const LONG_POLL_SECONDS: i32 = 5;

/// How the under-permissioned pipe of a row came to exist, which is what the rows differ along.
#[derive(Clone, Copy, Debug)]
enum Origin {
    /// A second `AWS::Pipes::Pipe` declared in the one template, beside the correctly scoped
    /// one, so the stack has to stabilise BOTH before it publishes its outputs.
    Declared,
    /// A `CreatePipe` made over the resources the deployment published, after it completed.
    Created,
}

/// RULE: over one deployment, the well-permissioned pipe delivers and consumes its record, and
/// the pipe beside it whose role grants only `sqs:GetQueueAttributes` on its own source is
/// accepted, rests in a startup state, forwards nothing and leaves its record available —
/// whether that pipe was DECLARED in the same template or created through `CreatePipe`
/// afterwards.
///
/// The rows differ along exactly that origin, which is the dimension the rule generalises over;
/// everything else about the two legs — the roles, the queues, the forwarders and the markers —
/// is the one deployment's.
#[test]
fn an_under_permissioned_pipe_withholds_what_the_declared_pipe_delivers() {
    driven("cfn-declared-pipe-permission-differential", || {
        Box::pin(async move {
            for (row, origin) in [
                ("declared beside the correctly scoped pipe", Origin::Declared),
                ("created over the deployment's resources", Origin::Created),
            ] {
                differential(row, origin).await;
            }
        })
    });
}

/// Drive the whole differential once for a pipe of `origin`, on a router and a deployment of its
/// own, so neither row can be read as the other's effect.
async fn differential(row: &str, origin: Origin) {
    let router = build_router();
    let prefix = match origin {
        Origin::Declared => "declared-pipe-differential-declared",
        Origin::Created => "declared-pipe-differential-created",
    };
    let deployment = match origin {
        Origin::Declared => template_declaring_both_pipes(prefix),
        Origin::Created => template(prefix),
    };
    let case = format!("the permission differential over one deployment, {row}");
    let case = case.as_str();
    let outputs = deployed(&router, case, &format!("{prefix}-stack"), &deployment).await;
    let good_source = published(&outputs, case, "SourceQueueGoodUrl");
    let good_result = published(&outputs, case, "ResultQueueGoodUrl");
    let bad_source_url = published(&outputs, case, "SourceQueueBadUrl");
    let bad_result = published(&outputs, case, "ResultQueueBadUrl");

    // The positive control: the declared pipe delivers, observed by a consumer whose long
    // poll was already in flight when the record was sent. The deployment reaching
    // `CREATE_COMPLETE` at all is asserted by `deployed`, which is the leg a declared
    // under-permissioned pipe could break.
    let good_marker = format!("{prefix}-good");
    let wanted = [good_marker.clone()];
    let reading = collected(&router, case, &good_result, Some(LONG_POLL_SECONDS), &wanted);
    let sending = send(&router, case, &good_source, &good_marker);
    let (seen, ()) = tokio::join!(reading, sending);
    assert!(
        seen.contains(&good_marker),
        "case {case:?}: expected the declared pipe to deliver {good_marker:?}, the result \
         queue handed over {seen:?}"
    );

    // The under-permissioned pipe. Nothing about its role makes it refused: whether the stack
    // declared it or `CreatePipe` added it, it settles in a startup state of the model's own
    // `PipeState`.
    let bad_pipe = match origin {
        Origin::Declared => published(&outputs, case, "PipeBadName"),
        Origin::Created => {
            let name = format!("{prefix}-bad-pipe");
            let (status, created) = pipes(
                &router,
                "POST",
                &name,
                Some(&json!({
                    "RoleArn": published(&outputs, case, "PipeRoleBadArn"),
                    "Source": published(&outputs, case, "SourceQueueBadArn"),
                    "SourceParameters": { "SqsQueueParameters": { "BatchSize": 1 } },
                    "Target": published(&outputs, case, "ForwarderFunctionBadArn"),
                    "TargetParameters": {
                        "LambdaFunctionParameters": { "InvocationType": "REQUEST_RESPONSE" },
                    },
                })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreatePipe({name:?}) must be accepted, got {status} {created}"
            );
            name
        }
    };
    let (bad_state, bad_reason) =
        settled_pipe(&router, case, &bad_pipe, &TERMINAL_STARTUP_STATES).await;
    assert!(
        TERMINAL_STARTUP_STATES.contains(&bad_state.as_str()),
        "case {case:?}: expected {bad_pipe:?} to rest in one of \
         {TERMINAL_STARTUP_STATES:?}, it reports {bad_state:?} ({bad_reason:?})"
    );

    // Its record is never forwarded, however long its result queue is watched.
    let bad_marker = format!("{prefix}-bad");
    send(&router, case, &bad_source_url, &bad_marker).await;
    let watching_until = Instant::now() + QUIET;
    let mut forwarded: Vec<String> = Vec::new();
    while Instant::now() < watching_until {
        forwarded.extend(drained(&router, case, &bad_result, None).await);
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    assert!(
        !forwarded.contains(&bad_marker),
        "case {case:?}: expected no invocation for the pipe that may not take its \
         source's records, its result queue handed over {forwarded:?}"
    );

    // And the record is still AVAILABLE on its source with nothing in flight, which is
    // what says the queue can still hand it to another consumer.
    let available = counted(&router, case, &bad_source_url, AVAILABLE).await;
    let in_flight = counted(&router, case, &bad_source_url, IN_FLIGHT).await;
    assert_eq!(
        (available, in_flight),
        (1, 0),
        "case {case:?}: expected the record still available on the under-permissioned \
         source with nothing in flight, got {AVAILABLE}={available} \
         {IN_FLIGHT}={in_flight}"
    );
    let waiting = drained(&router, case, &bad_source_url, None).await;
    assert!(
        waiting.contains(&bad_marker),
        "case {case:?}: expected the source to hand {bad_marker:?} to another consumer, \
         its receive answered {waiting:?}"
    );
}
