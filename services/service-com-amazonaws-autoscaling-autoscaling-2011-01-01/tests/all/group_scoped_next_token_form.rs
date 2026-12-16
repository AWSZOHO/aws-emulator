// SPDX-License-Identifier: CC0-1.0

//! How a `NextToken` the reads of a GROUP's OWN collections hand back is spelled, over the
//! awsQuery wire.
//!
//! RULE under test: every opaque value Amazon EC2 Auto Scaling mints for a client to hand
//! back is written in the 8-4-4-4-12 hexadecimal identifier form, and a continuation token is
//! one of those values — "this string indicates that the response contains more items than
//! can be returned in a single response. To receive additional items, specify this string for
//! the NextToken value when requesting the next set of items"
//! (`smithy_query(query="doc",shape="DescribeTrafficSourcesResponse",member="NextToken")`) is
//! the whole of what a caller is told about it. So every paginated read of this service hands
//! back a token of that ONE form — 32 lowercase hexadecimal digits in the groups 8-4-4-4-12,
//! and none of the characters a padded base64 rendering carries (`+`, `/` and the `=`
//! padding), which a client putting a cursor in a URL, a query string or a file name would
//! have to escape — while the token stays opaque, resumes exactly the walk it was issued for,
//! and names no page when this service did not issue it. The form is this service's own: the
//! model fixes only the character class the member admits, so what fixes the form is the
//! recorded answers of its paginated reads.
//!
//! The sibling suite `issued_next_token_spelling` holds the ACCOUNT-wide and activity reads to
//! that rule; this one holds the reads of what one group HOLDS, which page over a selection
//! the group name is part of: its traffic sources (the whole set and one type of them), the
//! Amazon SNS notification configurations it carries, and the scheduled actions it holds. The
//! table spans what the rule generalises over: which read is paging, how narrow its selection
//! is, which position in the walk the token names — every token of a whole walk in pages of
//! one is held to the rule, not only the first — and the page size the request asks for.

use smithy_server_runtime::MultiServiceRouter;

use crate::delete_notification_configuration::{put_configuration, topic_arn, TEST_NOTIFICATION};
use crate::lifecycle_hooks::create_group;
use crate::support::{
    borrowed, element_or_absent, new_engine, p, query, router_with, tag_value, tag_values,
    xml_unescape, REGION,
};

/// The group every read of this suite pages the collections of.
const GROUP: &str = "asg-group-scoped-token-form";

/// How many hexadecimal digits each group of the identifier form holds, in order. Written out
/// here rather than taken from the implementation, so a wrong form in the implementation
/// cannot make a row pass.
const IDENTIFIER_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// What separates one group of the form from the next.
const GROUP_SEPARATOR: char = '-';

/// The characters a padded STANDARD base64 rendering carries that the identifier form does
/// not, and that a client has to escape wherever it puts a cursor into a URL, a query string
/// or a file name.
const BASE64_CHARACTERS: [char; 3] = ['+', '/', '='];

/// The two `TrafficSourceIdentifier$Type` values this suite attaches under, from the model's
/// own catalog for the member
/// (`smithy_query(query="shape",shape="TrafficSourceIdentifier")`): `elb` for the name of a
/// Classic Load Balancer and `vpc-lattice` for a VPC Lattice target group ARN.
const TYPE_ELB: &str = "elb";
const TYPE_VPC_LATTICE: &str = "vpc-lattice";

/// The Classic Load Balancer the `elb` source of this suite names: "for Classic Load
/// Balancers, this will be the name of the Classic Load Balancer in this account and Region"
/// (`TrafficSourceIdentifier$Identifier`).
const CLASSIC_LOAD_BALANCER: &str = "token-form-classic-load-balancer";

/// How many VPC Lattice target groups the group is attached to: more than one, so the walk of
/// the narrower selection takes a token from a page that is not the last either.
const LATTICE_SOURCES: usize = 2;

/// How many topics the group notifies, and how many scheduled actions it holds: three each, so
/// a walk in pages of one takes a token from a page that is neither the first nor the last.
const CHILDREN: usize = 3;

/// The error code a read answers a token it never issued under
/// (`smithy_query(query="operation",operation="DescribeTrafficSources")`: errors include
/// `InvalidNextToken`, awsQueryError code `InvalidNextToken`, httpError 400). Spelled out here
/// rather than imported, so a wrong constant in the implementation cannot make a row pass.
const INVALID_NEXT_TOKEN: &str = "InvalidNextToken";

/// A value written in the identifier form an issued token is written in, which this service
/// nevertheless never issued: the form is not what makes a token resumable.
const UNISSUED_TOKEN: &str = "00000000-0000-4000-8000-000000000002";

/// The ARN of a VPC Lattice target group in this account and Region — the form a
/// `vpc-lattice` source names ("VPC Lattice ARN:
/// `arn:aws:vpc-lattice:us-west-2:123456789012:targetgroup/tg-1234567890123456`",
/// `TrafficSourceIdentifier$Identifier`).
fn lattice_target_group(id: &str) -> String {
    engine::emulator_arn("vpc-lattice", REGION, &format!("targetgroup/{id}"))
}

/// One paginated read of a group's own collection, as a row of the table: the awsQuery action,
/// the members stating the selection it pages over, the element each item of its list is
/// reported under, and how many items the walk must reach, so a row cannot pass on a list of
/// one.
struct Read {
    case: &'static str,
    action: &'static str,
    selection: Vec<(String, String)>,
    item: &'static str,
    items: usize,
}

/// The reads this suite tables, over the collections [`seeded`] puts on the group.
fn reads() -> Vec<Read> {
    let group = || vec![p("AutoScalingGroupName", GROUP)];
    vec![
        Read {
            case: "every traffic source one group is attached to",
            action: "DescribeTrafficSources",
            selection: group(),
            item: "Identifier",
            items: LATTICE_SOURCES + 1,
        },
        Read {
            case: "the traffic sources of one type the group is attached to",
            action: "DescribeTrafficSources",
            selection: {
                let mut selection = group();
                selection.push(p("TrafficSourceType", TYPE_VPC_LATTICE));
                selection
            },
            item: "Identifier",
            items: LATTICE_SOURCES,
        },
        Read {
            case: "the notification configurations one group carries",
            action: "DescribeNotificationConfigurations",
            selection: vec![p("AutoScalingGroupNames.member.1", GROUP)],
            item: "TopicARN",
            items: CHILDREN,
        },
        Read {
            case: "the scheduled actions one group holds",
            action: "DescribeScheduledActions",
            selection: group(),
            item: "ScheduledActionName",
            items: CHILDREN,
        },
    ]
}

/// Attach `sources`, each `(identifier, type)`, to the group as traffic sources.
async fn attach_traffic_sources(router: &MultiServiceRouter, sources: &[(String, &str)]) {
    let mut params = vec![p("AutoScalingGroupName", GROUP)];
    for (index, (identifier, kind)) in sources.iter().enumerate() {
        let prefix = format!("TrafficSources.member.{}", index + 1);
        params.push(p(&format!("{prefix}.Identifier"), identifier.clone()));
        params.push(p(&format!("{prefix}.Type"), *kind));
    }
    let (status, body) = query(router, "AttachTrafficSources", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "attaching {sources:?} to {GROUP:?} must succeed, got {status} with {body}"
    );
}

/// Put one scheduled action named `name` on the group, timed at `starts_at`.
async fn put_scheduled_action(router: &MultiServiceRouter, name: &str, starts_at: &str) {
    let (status, body) = query(
        router,
        "PutScheduledUpdateGroupAction",
        &[
            ("AutoScalingGroupName", GROUP),
            ("ScheduledActionName", name),
            ("StartTime", starts_at),
            ("MinSize", "0"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "0"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "putting the scheduled action {name:?} on {GROUP:?} must succeed, got {status} with \
         {body}"
    );
}

/// One emulator holding the group with the collections every row pages over.
async fn seeded() -> MultiServiceRouter {
    let router = router_with(new_engine());
    create_group(&router, GROUP).await;

    let mut sources: Vec<(String, &str)> = vec![(CLASSIC_LOAD_BALANCER.to_string(), TYPE_ELB)];
    for index in 0..LATTICE_SOURCES {
        sources.push((
            lattice_target_group(&format!("tg-100000000000000{index}")),
            TYPE_VPC_LATTICE,
        ));
    }
    attach_traffic_sources(&router, &sources).await;

    for index in 0..CHILDREN {
        put_configuration(
            &router,
            "seeding the notification configurations",
            GROUP,
            &topic_arn(&format!("token-form-{index}")),
            &[TEST_NOTIFICATION],
        )
        .await;
        put_scheduled_action(
            &router,
            &format!("token-form-{index}"),
            &format!("203{index}-06-01T12:00:00Z"),
        )
        .await;
    }
    router
}

/// Hold `token` to the identifier form a value this service mints is written in.
fn assert_form(case: &str, token: &str) {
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
    // The characters the identifier form does not carry, named one by one, because they are
    // exactly what a client has to escape to carry a cursor in a URL or a file name.
    for character in BASE64_CHARACTERS {
        assert!(
            !token.contains(character),
            "case {case:?}: a token carries no {character:?}, got {token:?}"
        );
    }
    // The form discloses no position: the token of one page is neither the ordinal it resumes
    // at nor that ordinal rendered into the form.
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

/// Walk `read` in pages of one, holding every token it hands back to the form, and answer the
/// items walked together with the tokens issued along the way.
async fn walked(router: &MultiServiceRouter, read: &Read) -> (Vec<String>, Vec<String>) {
    let mut items: Vec<String> = Vec::new();
    let mut tokens: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // One page per item plus the page that ends the walk, and no more: a walk that never
    // ended would otherwise run forever.
    for page in 0..=read.items {
        let mut params = read.selection.clone();
        params.push(p("MaxRecords", "1"));
        if let Some(token) = &token {
            params.push(p("NextToken", token.clone()));
        }
        let (status, body) = query(router, read.action, &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {:?}: page {page} must be served, got {status} with {body}",
            read.case
        );
        items.extend(tag_values(&body, read.item).into_iter().map(|value| xml_unescape(&value)));
        token = element_or_absent(&body, "NextToken").map(xml_unescape);
        let Some(issued) = token.as_deref() else {
            break;
        };
        assert_form(&format!("{} at page {page}", read.case), issued);
        tokens.push(issued.to_string());
    }
    assert!(
        token.is_none(),
        "case {:?}: the walk must end, got a further token {token:?}",
        read.case
    );
    (items, tokens)
}

/// RULE: every `NextToken` a read of a group's own collection hands back — at every position
/// of a walk, not only the first — is written in that identifier form, carries none of the
/// padded-base64 characters, and resumes the walk it was issued for, so the walk reaches every
/// item of the selection exactly once; and the token for one position is the SAME value every
/// time that position is reached, so a client that stored a cursor still reads the value it
/// was handed.
#[tokio::test]
async fn every_group_scoped_next_token_is_spelled_as_an_identifier_of_this_service() {
    let router = seeded().await;

    for read in reads() {
        let (items, tokens) = walked(&router, &read).await;
        assert_eq!(
            items.len(),
            read.items,
            "case {:?}: expected every item of the selection exactly once, got {items:?}",
            read.case
        );
        assert_eq!(
            tokens.len(),
            read.items - 1,
            "case {:?}: expected a token after every page but the last, got {tokens:?}",
            read.case
        );
        let mut distinct = tokens.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            tokens.len(),
            "case {:?}: two positions of one walk must not travel as one token, got {tokens:?}",
            read.case
        );

        // The same walk again: the items and the tokens are the values the first walk was
        // handed, so a cursor a client kept still names the page it named.
        let (again, reissued) = walked(&router, &read).await;
        assert_eq!(
            (again, reissued),
            (items, tokens),
            "case {:?}: a repeated walk must answer the same items under the same tokens",
            read.case
        );
    }
}

/// RULE: the form is a property of the read and not of one page size — a token issued for a
/// page of any size is written the same way, a page holding the whole selection issues none at
/// all, and a value of that very form this service did not issue still names no page, refused
/// under the modelled fault quoting the token the caller sent.
#[tokio::test]
async fn the_group_scoped_form_holds_whatever_page_size_the_request_asks_for() {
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
                    assert_form(&case, &token);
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
        let answered = (
            status,
            tag_value(&body, "Code"),
            xml_unescape(&tag_value(&body, "Message")),
        );
        assert_eq!(
            answered,
            (
                400,
                INVALID_NEXT_TOKEN.to_string(),
                format!("The token '{UNISSUED_TOKEN}' is invalid"),
            ),
            "case {:?}: a value of the issued form this service never issued must be refused \
             for the token, got {answered:?} with {body}",
            read.case
        );
    }
}
