// SPDX-License-Identifier: CC0-1.0

//! The lifecycle-hook SETUP PATH over every name its two name members admit, on the awsQuery
//! wire: `CreateAutoScalingGroup`, `PutLifecycleHook`, `DescribeLifecycleHooks` and
//! `DeleteLifecycleHook` one after the other.
//!
//! The rule under test: the constraints the model declares for a name member are the WHOLE
//! admission rule for its value, so every value that member's `@length` and `@pattern` admit
//! names a resource this service stores, reports and removes — and the name a request spells
//! one resource with never narrows what the operations that reach the resources BELOW it
//! admit. `AutoScalingGroupName` targets `XmlStringMaxLen255` (`@length(1..255)` over the
//! printable range of XML, the space and the tab included) and `LifecycleHookName` targets
//! `AsciiStringMaxLen255` (`@length(1..255)`, pattern `^[A-Za-z0-9\-_\/]+$`, so the hyphen,
//! the underscore and the solidus are all in the class), read with
//! `smithy_query(query="operation",operation="PutLifecycleHook")`.
//!
//! The tables span what that rule generalises over: WHICH character of each class the name is
//! built from and where in the name it sits, both ends of each member's own length bound, and
//! the pairing of the two — every hook name is written under every group name, so no row can
//! pass because one member was admitted only beside a conventional value of the other.
//!
//! `lifecycle_hooks.rs` owns this crate's hook harness (the group create, the upsert, the
//! reader and the projection asserted through); those helpers are driven here rather than
//! copied.

use crate::lifecycle_hooks::{
    create_group, delete_hook, described_hook, described_hooks, expect, put_hook,
    MAX_HEARTBEAT_TIMEOUT, MIN_HEARTBEAT_TIMEOUT, RESULTS, TRANSITIONS,
};
use crate::support::{new_engine, p, query, router_with, tag_values};

/// The longest either name member may be: both `XmlStringMaxLen255` and `AsciiStringMaxLen255`
/// carry `@length(min: 1, max: 255)`
/// (`smithy_query(query="shape",shape="XmlStringMaxLen255,AsciiStringMaxLen255")`).
const LONGEST_NAME: usize = 255;

/// A heartbeat timeout inside the documented range (30 to 7200 seconds), taken as the middle
/// row so the derived `GlobalTimeout` under test is neither bound's.
const MIDDLE_HEARTBEAT_TIMEOUT: i32 = 120;

/// The group names the rows are written under: one per character of the class the group-name
/// member declares that a narrower, conventional rule would have excluded, plus both ends of
/// the member's own bound.
fn group_names() -> Vec<(&'static str, String)> {
    vec![
        ("letters, digits and separators", "asg-plain.1_a".to_string()),
        (
            "an embedded space, the first character of the class",
            "asg two words".to_string(),
        ),
        (
            "a trailing tab, which the class names",
            "asg-tab\t".to_string(),
        ),
        (
            "punctuation inside the class, the colon included",
            "asg:1;2,3#4/5".to_string(),
        ),
        ("a letter outside ASCII", "asg-\u{e9}".to_string()),
        ("the shortest the member's bound admits", "a".to_string()),
        (
            "the longest the member's bound admits",
            "g".repeat(LONGEST_NAME),
        ),
    ]
}

/// The hook names written under each of those groups: every separator the hook-name class
/// admits, on its own and together, and both ends of the member's own bound.
fn hook_names() -> Vec<(&'static str, String)> {
    vec![
        ("letters and digits only", "hook1".to_string()),
        (
            "the hyphen the class admits",
            "stage-two-b".to_string(),
        ),
        (
            "the underscore the class admits",
            "stage_two_b".to_string(),
        ),
        (
            "the solidus the class admits",
            "team/stage/two".to_string(),
        ),
        (
            "every separator of the class in one name",
            "hk-1_stage/two-b".to_string(),
        ),
        ("the shortest the member's bound admits", "h".to_string()),
        (
            "the longest the member's bound admits",
            "h".repeat(LONGEST_NAME),
        ),
    ]
}

/// RULE: every (group name, hook name) the two members' own classes and bounds admit runs the
/// whole setup path — the group is created, the hook is stored under it, the group's reader
/// projects that hook with its full member set, and the delete removes exactly it.
#[tokio::test]
async fn every_admitted_pair_of_names_runs_the_whole_hook_setup_path() {
    for (group_case, group) in group_names() {
        // One account per group name, so a long-named group cannot be reported for another row.
        let router = router_with(new_engine());
        create_group(&router, &group).await;

        for (index, (hook_case, hook)) in hook_names().into_iter().enumerate() {
            let case = format!("the group named with {group_case}, the hook with {hook_case}");
            // The members the hook is written with are varied per row too, so the projection
            // asserted below cannot be one fixed answer: each published transition, each
            // documented default result, and a heartbeat timeout at each published bound and
            // between them (whose `GlobalTimeout` is derived, 100 times the heartbeat capped
            // at the documented 48 hours).
            let transition = TRANSITIONS[index % TRANSITIONS.len()];
            let default_result = RESULTS[index % RESULTS.len()];
            let heartbeat_timeout = [
                MIN_HEARTBEAT_TIMEOUT,
                MIDDLE_HEARTBEAT_TIMEOUT,
                MAX_HEARTBEAT_TIMEOUT,
            ][index % 3];

            let (status, code, message) = put_hook(
                &router,
                &group,
                &hook,
                &[
                    p("LifecycleTransition", transition),
                    p("HeartbeatTimeout", heartbeat_timeout.to_string()),
                    p("DefaultResult", default_result),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the hook write accepted with 200, got {status} with \
                 {code:?} {message:?}"
            );

            let actual = described_hook(&router, &group, &hook).await;
            let expected = expect(&group, &hook, transition, heartbeat_timeout, default_result);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the group to report {expected:?}, got {actual:?}"
            );

            let (status, code, message) = delete_hook(&router, &group, &hook).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the hook delete accepted with 200, got {status} with \
                 {code:?} {message:?}"
            );
            let left = described_hooks(&router, &group, &[]).await;
            assert!(
                left.is_empty(),
                "case {case:?}: expected the deleted hook gone from the group, got {left:?}"
            );
        }
    }
}

/// RULE: the hook name is the hook's identity within its group, so names differing only in
/// which separator of the class they carry are DIFFERENT hooks — the group holds them side by
/// side and a delete takes exactly the one it names.
#[tokio::test]
async fn names_differing_only_in_a_separator_are_different_hooks() {
    let router = router_with(new_engine());
    // The group name carries the character a narrower rule would have refused, so this
    // separator rule is proved on exactly the group such a rule locks out.
    let group = "asg hook separators";
    create_group(&router, group).await;

    let names = ["stage/two", "stage_two", "stage-two"];
    for name in names {
        let (status, code, message) = put_hook(
            &router,
            group,
            name,
            &[p("LifecycleTransition", TRANSITIONS[1])],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected the hook write accepted with 200, got {status} with \
             {code:?} {message:?}"
        );
    }

    let mut reported: Vec<String> = described_hooks(&router, group, &[])
        .await
        .into_iter()
        .map(|hook| hook.name)
        .collect();
    reported.sort();
    let mut wanted: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    wanted.sort();
    assert_eq!(
        reported, wanted,
        "expected the group to hold the three separator-spelled hooks {wanted:?}, got {reported:?}"
    );

    let (status, code, message) = delete_hook(&router, group, names[0]).await;
    assert_eq!(
        status, 200,
        "expected the delete of {:?} accepted with 200, got {status} with {code:?} {message:?}",
        names[0]
    );
    let mut left: Vec<String> = described_hooks(&router, group, &[])
        .await
        .into_iter()
        .map(|hook| hook.name)
        .collect();
    left.sort();
    assert_eq!(
        left,
        vec![names[2].to_string(), names[1].to_string()],
        "expected only the hook the delete named to go, got {left:?}"
    );
}

/// RULE: a served write and a served delete of a hook answer the operation's own success
/// envelope — the `<{Action}Response>` wrapper, its `<{Action}Result>` child and the one
/// `ResponseMetadata/RequestId` — and no error envelope, whatever the two names were spelled
/// with.
#[tokio::test]
async fn a_served_write_and_delete_answer_their_own_success_envelope() {
    // (case, the group name, the hook name) — the pairs span the characters of each class that
    // a narrower rule would have refused.
    let rows = [
        ("conventional names", "asg-envelope", "hook1"),
        (
            "a group name carrying a space, a hook name carrying a solidus",
            "asg two words",
            "hk-1/stage_two-b",
        ),
        (
            "a group name carrying a tab, a hook name of one character",
            "asg-tab\t",
            "h",
        ),
    ];
    for (case, group, hook) in rows {
        let router = router_with(new_engine());
        create_group(&router, group).await;

        let (status, body) = query(
            &router,
            "PutLifecycleHook",
            &[
                ("AutoScalingGroupName", group),
                ("LifecycleHookName", hook),
                ("LifecycleTransition", TRANSITIONS[1]),
            ],
        )
        .await;
        assert_envelope(case, "PutLifecycleHook", status, &body);

        let (status, body) = query(
            &router,
            "DeleteLifecycleHook",
            &[
                ("AutoScalingGroupName", group),
                ("LifecycleHookName", hook),
            ],
        )
        .await;
        assert_envelope(case, "DeleteLifecycleHook", status, &body);

        assert!(
            described_hooks(&router, group, &[]).await.is_empty(),
            "case {case:?}: the delete must leave the group holding no hook"
        );
    }
}

/// The success envelope one awsQuery action answers with: HTTP 200, the response wrapper and
/// its result child, exactly one request id, and nothing of the error envelope.
fn assert_envelope(case: &str, action: &str, status: u16, body: &str) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected {action} served with 200, got {status} with {body:?}"
    );
    let response = format!("<{action}Response");
    let result = format!("<{action}Result");
    assert!(
        body.contains(&response) && body.contains(&result),
        "case {case:?}: expected {response:?} carrying {result:?}, got {body:?}"
    );
    assert!(
        !body.contains("<ErrorResponse"),
        "case {case:?}: a served {action} must carry no error envelope, got {body:?}"
    );
    let ids = tag_values(body, "RequestId");
    assert_eq!(
        ids.len(),
        1,
        "case {case:?}: expected one ResponseMetadata/RequestId from {action}, got {ids:?}"
    );
}
