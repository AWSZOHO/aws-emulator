// SPDX-License-Identifier: CC0-1.0

//! How a `NextToken` this service hands back is SPELLED, over the awsQuery wire.
//!
//! RULE under test: every opaque value Amazon EC2 Auto Scaling mints for a client to hand
//! back is written in the 8-4-4-4-12 hexadecimal identifier form — the id of a scaling
//! activity, the id of an instance refresh, the resource segment of an ARN — and a
//! continuation token is one of those values: "a string that indicates that the response
//! contains more items than can be returned in a single response. To receive additional
//! items, specify this string for the NextToken value when requesting the next set of items"
//! (`smithy_query(query="doc",shape="ActivitiesType",member="NextToken")`), which is all a
//! caller is told about it. So every paginated read of this service hands back a token of
//! that one form — 32 lowercase hexadecimal digits in the groups 8-4-4-4-12, and nothing
//! else — while the token stays opaque and keeps resuming exactly the walk it was issued
//! for. The form is this service's own: the model fixes only the character class the member
//! admits, so what fixes the form is the recorded answers of its paginated reads.
//!
//! The table spans what the rule generalises over: WHICH read is paging — the activities of
//! one group, the groups of the account, the instances of those groups, the tags they carry
//! and the scaling policies they hold, which between them cover both ways a read mints a
//! token (a page cut out of a slice and a position counted off a lazy walk) and both a
//! group-scoped and an account-wide selection — and WHICH position in a walk the token names,
//! since every token of a whole walk in pages of one is held to the rule, not only the first.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, element_or_absent, new_engine, p, query, router_with, tag_value, tag_values,
    xml_unescape,
};

/// The launch template the groups of this suite launch from: one of the suite-wide templates
/// `router_with` seeds into the account's own Amazon EC2 store.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// The zone those groups place their instances in.
const ZONE: &str = "us-west-2a";

/// The two groups of the account: the first carries the capacity, so its activity log and the
/// account's instance list each hold more than one entry, and the second exists so the
/// account-wide listings have a second item to page to.
const FIRST: &str = "asg-token-spelling-one";
const SECOND: &str = "asg-token-spelling-two";

/// How many instances the first group launches, and so how many activities its log holds:
/// more than one, so a page of one leaves something beyond it.
const CAPACITY: usize = 2;

/// How many policies the first group holds, for the same reason.
const POLICY_COUNT: usize = 2;

/// How long the wait for the launches to finish runs before it is called a failure.
///
/// A BACKSTOP, not a wait: the loop looks AGAIN until the log has settled, so this only turns
/// a state that never arrives into a failure instead of a hang.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// How many hexadecimal digits each group of the identifier form holds, in order. Written out
/// here rather than taken from the implementation, so a wrong form in the implementation
/// cannot make a row pass.
const IDENTIFIER_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// What separates one group of the form from the next.
const GROUP_SEPARATOR: char = '-';

/// One paginated read of this service, as a row of the table: the awsQuery action, the members
/// stating the selection it pages over, and the element each item of its list is reported
/// under.
struct Read {
    case: &'static str,
    action: &'static str,
    selection: Vec<(String, String)>,
    item: &'static str,
    /// How many items the walk must reach, so a row cannot pass on a list of one.
    items: usize,
}

/// The reads this suite tables.
fn reads() -> Vec<Read> {
    vec![
        Read {
            case: "the scaling activities of one group",
            action: "DescribeScalingActivities",
            selection: vec![p("AutoScalingGroupName", FIRST)],
            item: "ActivityId",
            items: CAPACITY,
        },
        Read {
            case: "the Auto Scaling groups of the account",
            action: "DescribeAutoScalingGroups",
            selection: Vec::new(),
            item: "AutoScalingGroupName",
            items: 2,
        },
        Read {
            case: "the Auto Scaling instances of the account",
            action: "DescribeAutoScalingInstances",
            selection: Vec::new(),
            item: "InstanceId",
            items: CAPACITY,
        },
        Read {
            case: "the tags the groups of the account carry",
            action: "DescribeTags",
            selection: Vec::new(),
            item: "ResourceId",
            items: 2,
        },
        Read {
            case: "the scaling policies of one group",
            action: "DescribePolicies",
            selection: vec![p("AutoScalingGroupName", FIRST)],
            item: "PolicyName",
            items: POLICY_COUNT,
        },
    ]
}

/// A value written in the identifier form an issued token is written in, which this service
/// nevertheless never issued: the form is not what makes a token resumable.
const UNISSUED_TOKEN: &str = "00000000-0000-4000-8000-000000000001";

/// Create `group` with `capacity` instances and one tag of its own.
async fn create_group(router: &MultiServiceRouter, group: &str, capacity: usize) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "5"),
        p("DesiredCapacity", capacity.to_string()),
        p("AvailabilityZones.member.1", ZONE),
        p("Tags.member.1.Key", "env"),
        p("Tags.member.1.Value", group),
        p("Tags.member.1.PropagateAtLaunch", "false"),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "creating {group:?}: expected 200, got {status} with {body}"
    );
}

/// Put one simple-scaling policy on `group`.
async fn put_policy(router: &MultiServiceRouter, group: &str, name: &str) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("PolicyName", name),
        p("PolicyType", "SimpleScaling"),
        p("AdjustmentType", "ChangeInCapacity"),
        p("ScalingAdjustment", "1"),
    ];
    let (status, body) = query(router, "PutScalingPolicy", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "putting the policy {name:?} on {group:?}: expected 200, got {status} with {body}"
    );
}

/// Look again at `group`'s activity log until it holds `capacity` activities and none of them
/// is still running, so the lists every row walks do not move under it.
async fn settled_log(router: &MultiServiceRouter, group: &str, capacity: usize) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let params = vec![p("AutoScalingGroupName", group)];
        let (status, body) = query(router, "DescribeScalingActivities", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "settling the log of {group}: expected 200, got {status} with {body}"
        );
        let codes = tag_values(&body, "StatusCode");
        if codes.len() == capacity
            && codes
                .iter()
                .all(|code| code != "InProgress" && code != "PreInService")
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the log of {group} never settled on {capacity} finished activities, got {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One emulator holding the two groups, the capacity of the first one settled, and the
/// policies that group holds.
async fn seeded() -> MultiServiceRouter {
    let router = router_with(new_engine());
    create_group(&router, FIRST, CAPACITY).await;
    create_group(&router, SECOND, 0).await;
    settled_log(&router, FIRST, CAPACITY).await;
    for index in 0..POLICY_COUNT {
        put_policy(&router, FIRST, &format!("policy-{index}")).await;
    }
    router
}

/// Hold `token` to the identifier form a value this service mints is written in.
fn assert_spelling(case: &str, token: &str) {
    let groups: Vec<&str> = token.split(GROUP_SEPARATOR).collect();
    let widths: Vec<usize> = groups.iter().map(|group| group.chars().count()).collect();
    assert_eq!(
        widths,
        IDENTIFIER_GROUPS.to_vec(),
        "case {case:?}: a token is written in groups of {IDENTIFIER_GROUPS:?} digits, got \
         {token:?}"
    );
    for group in &groups {
        let outside: Vec<char> = group
            .chars()
            .filter(|character| !matches!(character, '0'..='9' | 'a'..='f'))
            .collect();
        assert!(
            outside.is_empty(),
            "case {case:?}: a token holds lowercase hexadecimal digits alone, got {token:?} \
             carrying {outside:?}"
        );
    }
    // The form discloses no position: the token of one page is not the ordinal it resumes at,
    // nor that ordinal rendered into the form.
    for ordinal in 0..=16_u64 {
        assert_ne!(
            token,
            format!("{ordinal:08x}-0000-4000-8000-{ordinal:012x}"),
            "case {case:?}: a token must not be the position it names"
        );
        assert_ne!(
            token,
            ordinal.to_string(),
            "case {case:?}: a token must not be the position it names"
        );
    }
}

/// RULE: every `NextToken` a paginated read of this service hands back — at every position of
/// a walk, not only the first — is written in that identifier form, and resumes the walk it
/// was issued for, so the walk reaches every item of the selection exactly once.
#[tokio::test]
async fn every_issued_next_token_is_spelled_as_an_identifier_of_this_service() {
    let router = seeded().await;

    for read in reads() {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut tokens = 0_usize;
        // One page per item plus the page that ends the walk, and no more: a walk that never
        // ended would otherwise run forever.
        for page in 0..=read.items {
            let mut params = read.selection.clone();
            params.push(p("MaxRecords", "1"));
            if let Some(token) = &token {
                params.push(p("NextToken", token.clone()));
            }
            let (status, body) = query(&router, read.action, &borrowed(&params)).await;
            assert_eq!(
                status, 200,
                "case {:?}: page {page} must be served, got {status} with {body}",
                read.case
            );
            walked.extend(tag_values(&body, read.item));
            token = element_or_absent(&body, "NextToken").map(xml_unescape);
            let Some(issued) = token.as_deref() else {
                break;
            };
            tokens += 1;
            assert_spelling(&format!("{} at page {page}", read.case), issued);
        }
        assert!(
            token.is_none(),
            "case {:?}: the walk must end, got a further token {token:?}",
            read.case
        );
        assert_eq!(
            walked.len(),
            read.items,
            "case {:?}: expected every item of the selection exactly once, got {walked:?}",
            read.case
        );
        assert_eq!(
            tokens,
            read.items - 1,
            "case {:?}: expected a token after every page but the last, got {tokens}",
            read.case
        );
    }
}

/// RULE: the form is a property of the read, not of one page size — a token issued for a page
/// of any size is written the same way, a page that holds the whole selection issues none at
/// all, and a value of that very form this service did not issue still names no page.
#[tokio::test]
async fn the_form_holds_whatever_page_size_the_request_asks_for() {
    let router = seeded().await;

    for read in reads() {
        // Page sizes inside the documented range: the smallest the service honours, one that
        // holds the selection exactly, and one wider than it — the last two therefore issue no
        // token at all.
        for size in [1, read.items, read.items + 1] {
            let case = format!("{} in pages of {size}", read.case);
            let mut params = read.selection.clone();
            params.push(p("MaxRecords", size.to_string()));
            let (status, body) = query(&router, read.action, &borrowed(&params)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body}"
            );
            let reported = tag_values(&body, read.item);
            assert_eq!(
                reported.len(),
                size.min(read.items),
                "case {case:?}: expected a page of {size} items at most, got {reported:?}"
            );
            match element_or_absent(&body, "NextToken").map(xml_unescape) {
                Some(token) => {
                    assert!(
                        size < read.items,
                        "case {case:?}: a page holding the whole selection owes no token, got \
                         {token:?}"
                    );
                    assert_spelling(&case, &token);
                }
                None => assert!(
                    size >= read.items,
                    "case {case:?}: a page stopping short of the selection owes a token, got \
                     {body}"
                ),
            }
        }

        let mut params = read.selection.clone();
        params.push(p("MaxRecords", "1"));
        params.push(p("NextToken", UNISSUED_TOKEN));
        let (status, body) = query(&router, read.action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {:?}: a value of the issued form this service never issued must be refused, \
             got {status} with {body}",
            read.case
        );
        assert!(
            xml_unescape(&tag_value(&body, "Message")).contains(UNISSUED_TOKEN),
            "case {:?}: the refusal must quote the token the caller sent, got {body}",
            read.case
        );
    }
}
