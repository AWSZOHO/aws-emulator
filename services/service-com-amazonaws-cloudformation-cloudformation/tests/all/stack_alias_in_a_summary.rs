// SPDX-License-Identifier: CC0-1.0

//! The ALIAS a read of a stack reports in the SUMMARY spelling of that stack's record.
//!
//! RULE: a read that projects a stack's own record reports the alias in force on that stack —
//! "the alias that you assign to the stack, if any", the name you "can use in place of the
//! stack name in any CloudFormation API call that accepts the `StackName` parameter" — under
//! its own shape's `AliasName`, and reports nothing there for a stack no alias is set on. So
//! the summary `ListStacks` answers and the stack `DescribeStacks` answers cannot disagree
//! about which name reaches the stack.
//!
//! The rows differ along what the rule generalises over: WHICH stack of the Region the
//! summary is of, and the alias state that stack is in — never set, set, set and removed
//! again, and (in the second test, the one state a page of live stacks cannot hold) set on a
//! stack whose deletion then completed.

use service_com_amazonaws_cloudformation_cloudformation::state::stack_does_not_exist;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, refusal, router, settled_stack, xml_blocks, xml_text, REGION,
};

/// The template every stack here is deployed from: this suite is about the record a read
/// projects, not about what a stack provisions, so the smallest valid template does.
const TEMPLATE: &str = r#"{"Description":"a stack a summary is read of"}"#;

/// Deploy one stack and wait for its create to reach a terminal status.
async fn deploy(router: &MultiServiceRouter, stack: &str) {
    let (status, body) = create_stack(router, stack, TEMPLATE, &[]).await;
    assert_eq!(
        status, 200,
        "case {stack:?}: expected CreateStack to answer 200, got {status} with {body}"
    );
    let settled = settled_stack(stack, router, REGION, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {stack:?}: expected the create to complete, got {settled}"
    );
}

/// `SetAlias` for one stack, asserted to have been accepted.
async fn set_alias(case: &str, router: &MultiServiceRouter, stack: &str, alias: &str) {
    let (status, body) = call(
        router,
        "SetAlias",
        &[member("StackName", stack), member("AliasName", alias)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected SetAlias({stack:?}, {alias:?}) to answer 200, got {status} \
         with {body}"
    );
}

/// `RemoveAlias` for one alias, asserted to have been accepted.
async fn remove_alias(case: &str, router: &MultiServiceRouter, alias: &str) {
    let (status, body) = call(router, "RemoveAlias", &[member("AliasName", alias)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RemoveAlias({alias:?}) to answer 200, got {status} with {body}"
    );
}

/// Every `StackSummary` a `ListStacks` answer carries, one block of XML each.
///
/// A summary's own `<member>` element nests further ones — the `LastOperations` entries — so
/// the page is split on the element every summary carries exactly once and no shape nested in
/// one carries at all (an `OperationEntry` is an operation's type and id), rather than on the
/// `<member>` boundary.
fn summaries(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    for page in xml_blocks(body, "StackSummaries") {
        let starts: Vec<usize> = page.match_indices("<StackId>").map(|(at, _)| at).collect();
        for (nth, start) in starts.iter().enumerate() {
            let end = starts.get(nth + 1).copied().unwrap_or(page.len());
            found.push(page[*start..end].to_string());
        }
    }
    found
}

/// The summary of `stack` in a `ListStacks` answer, or `None` where the page carries none.
fn summary_of(body: &str, stack: &str) -> Option<String> {
    summaries(body)
        .into_iter()
        .find(|summary| xml_text(summary, "StackName").as_deref() == Some(stack))
}

/// One stack of the Region: the alias state it is put in, and the `AliasName` every read of
/// it must report once it is in that state.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The alias `SetAlias` puts on the stack, where the row sets one.
    set: Option<&'static str>,
    /// Whether the row then takes that alias off again with `RemoveAlias`.
    removed: bool,
    /// The `AliasName` both reads of the stack must report afterwards.
    reported: Option<&'static str>,
}

/// The class the rule covers: a stack in each alias state one can be in, beside another stack
/// of the same Region carrying an alias of its own — so a summary reporting the alias of some
/// OTHER stack of the page is caught as well as one reporting none at all.
const ROWS: &[Row] = &[
    Row {
        case: "a stack no alias was ever set on",
        stack: "summary-unaliased",
        set: None,
        removed: false,
        reported: None,
    },
    Row {
        case: "a stack carrying an alias",
        stack: "summary-aliased",
        set: Some("summary-alias"),
        removed: false,
        reported: Some("summary-alias"),
    },
    Row {
        case: "another stack of the same Region, carrying an alias of its own",
        stack: "summary-aliased-other",
        set: Some("other-summary-alias"),
        removed: false,
        reported: Some("other-summary-alias"),
    },
    Row {
        case: "a stack whose alias was removed again",
        stack: "summary-alias-removed",
        set: Some("removed-summary-alias"),
        removed: true,
        reported: None,
    },
];

#[tokio::test]
async fn a_summary_reports_the_alias_in_force_on_its_own_stack() {
    let router = router();
    for row in ROWS {
        deploy(&router, row.stack).await;
        if let Some(alias) = row.set {
            set_alias(row.case, &router, row.stack, alias).await;
            if row.removed {
                remove_alias(row.case, &router, alias).await;
            }
        }
    }

    let (status, listed) = call(&router, "ListStacks", &[]).await;
    assert_eq!(
        status, 200,
        "case \"the page every row is read from\": expected ListStacks to answer 200, got \
         {status} with {listed}"
    );

    for row in ROWS {
        let Row {
            case,
            stack,
            reported,
            ..
        } = row;
        let summary = summary_of(&listed, stack).unwrap_or_else(|| {
            panic!("case {case:?}: expected ListStacks to carry a summary of {stack:?}, got {listed}")
        });
        assert_eq!(
            xml_text(&summary, "AliasName").as_deref(),
            *reported,
            "case {case:?}: expected the summary of {stack:?} to report the alias in force, \
             got {summary}"
        );

        // The stack's own record reports the same alias: one stored name, two spellings of
        // the same member.
        let (status, described) =
            call(&router, "DescribeStacks", &[member("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeStacks of {stack:?} to answer 200, got {status} \
             with {described}"
        );
        assert_eq!(
            xml_text(&described, "AliasName").as_deref(),
            *reported,
            "case {case:?}: expected the stack's own record to report the same alias as its \
             summary ({reported:?}), got {described}"
        );

        // ...and the alias a summary reports is the name that really reaches that stack:
        // addressed by it, the stack answers under the stack id its summary carries.
        if let Some(alias) = reported {
            let (status, by_alias) =
                call(&router, "DescribeStacks", &[member("StackName", alias)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the reported alias {alias:?} to address the stack, got \
                 {status} with {by_alias}"
            );
            assert_eq!(
                xml_text(&by_alias, "StackId"),
                xml_text(&summary, "StackId"),
                "case {case:?}: expected the reported alias to reach the summarised stack, got \
                 {by_alias}"
            );
        }
    }
}

/// The row no page of LIVE stacks can carry: a stack whose deletion COMPLETED, which is the
/// one a listing still reports ("summary information for stacks that have been deleted is
/// kept") and the one the stack's own read answers only by stack id.
///
/// RULE, the same one: the alias a read reports is the alias IN FORCE, and an alias addresses
/// a stack exactly as its name does — so once the stack is gone, neither reaches it and the
/// summary reports no alias at all, rather than a name that resolves nothing.
#[tokio::test]
async fn a_deleted_stack_summarises_no_alias_because_none_is_in_force() {
    const STACK: &str = "summary-alias-deleted";
    const ALIAS: &str = "deleted-summary-alias";
    const CASE: &str = "a stack whose deletion completed";

    let router = router();
    deploy(&router, STACK).await;
    set_alias(CASE, &router, STACK, ALIAS).await;
    let (_, described) = call(&router, "DescribeStacks", &[member("StackName", STACK)]).await;
    let stack_id = xml_text(&described, "StackId")
        .unwrap_or_else(|| panic!("case {CASE:?}: expected a StackId, got {described}"));

    let (status, body) = call(&router, "DeleteStack", &[member("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "case {CASE:?}: expected DeleteStack to answer 200, got {status} with {body}"
    );
    // The deletion is complete once the stack's own name reaches nothing, which is what the
    // waiter answers the empty body for; nothing here waits for a span to pass.
    let left = settled_stack(CASE, &router, REGION, STACK).await;
    assert!(
        left.is_empty(),
        "case {CASE:?}: expected the deletion to complete, got {left}"
    );

    let (status, listed) = call(&router, "ListStacks", &[]).await;
    assert_eq!(
        status, 200,
        "case {CASE:?}: expected ListStacks to answer 200, got {status} with {listed}"
    );
    let summary = summary_of(&listed, STACK).unwrap_or_else(|| {
        panic!("case {CASE:?}: expected ListStacks to keep a summary of {STACK:?}, got {listed}")
    });
    assert_eq!(
        xml_text(&summary, "StackStatus").as_deref(),
        Some("DELETE_COMPLETE"),
        "case {CASE:?}: expected the kept summary of the deleted stack, got {summary}"
    );
    assert_eq!(
        xml_text(&summary, "AliasName"),
        None,
        "case {CASE:?}: expected no alias in force on a deleted stack, got {summary}"
    );

    // Its own record, which a deleted stack answers by stack id, reports the same nothing...
    let (status, by_id) = call(&router, "DescribeStacks", &[member("StackName", &stack_id)]).await;
    assert_eq!(
        status, 200,
        "case {CASE:?}: expected DescribeStacks by stack id to answer 200, got {status} with \
         {by_id}"
    );
    assert_eq!(
        xml_text(&by_id, "AliasName"),
        None,
        "case {CASE:?}: expected the deleted stack's own record to report no alias either, got \
         {by_id}"
    );

    // ...and the alias really reaches nothing, which is why reporting it would be a name that
    // resolves no stack.
    let (status, by_alias) = call(&router, "DescribeStacks", &[member("StackName", ALIAS)]).await;
    assert_eq!(
        status, 400,
        "case {CASE:?}: expected the alias of a deleted stack to address nothing, got {status} \
         with {by_alias}"
    );
    assert_eq!(
        refusal(&by_alias),
        ("ValidationError".to_string(), stack_does_not_exist(ALIAS)),
        "case {CASE:?}: expected the stack-not-found refusal for the alias, got {by_alias}"
    );
}
