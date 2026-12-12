// SPDX-License-Identifier: CC0-1.0

//! The TWO verdicts a paginated read of this service answers a `NextToken` it cannot page
//! with, and which rule decides which.
//!
//! The rule under test, over every paginated read of the service rather than over one
//! recorded request:
//!
//! * a `NextToken` whose value the member's modelled character class does not admit is a
//!   fault in the REQUEST's text, refused by the validation layer before the handler runs —
//!   HTTP 400, this service's `ValidationError`, and the one validation-error template naming
//!   the member and printing the class the model declares (`XmlString`'s `@pattern`, which
//!   every `NextToken` of this service targets). One answer for every read, ahead of every
//!   other rule a read holds a request to;
//! * a `NextToken` the class DOES admit but this service never issued for the read presenting
//!   it names no page, which is the READ's own verdict on the token it was handed: the
//!   `InvalidNextToken` the operation models — HTTP 400, awsQuery code `InvalidNextToken` —
//!   in the sentence that read states, for every read whose recorded refusal shows it, and the
//!   service-common `ValidationError` naming the member and the value submitted for the two
//!   whose recorded refusals show that instead (`DescribeTags`,
//!   `DescribeLoadBalancerTargetGroups`). The token the caller sent is the only variable part
//!   of either.
//!
//! The two verdicts must not be swapped: a client branches on the code, where
//! `InvalidNextToken` says "restart the walk" and `ValidationError` says "fix the request".
//!
//! Each table spans what the rule generalises over: which read is paging (every one of them,
//! with the members each needs beside the token), which character put a value outside the
//! class and where in the value it sat, and the FORM of a legal token this service never
//! issued — free text, the shape of an issued token, text carrying the characters the class
//! names beside the printable range, and text the XML answer has to escape. A token the
//! service DID issue is driven back in, so no row passes by a read refusing every token.
//!
//! Each table spans what the rule generalises over: which read is paging (every one of them,
//! with the members each needs beside the token), which character put a value outside the
//! class and where in the value it sat, and the FORM of a legal token this service never
//! issued — free text, the shape of an issued token, text carrying the characters the class
//! names beside the printable range, and text the XML answer has to escape. A token the
//! service DID issue is driven back in, so no row passes by a read refusing every token.

use crate::support::{
    borrowed, element_or_absent, new_engine, p, query, router_with, tag_value, tag_values,
    xml_unescape,
};

/// The error code this service answers a fault in a request's arguments with. Spelled out
/// here rather than imported, so a wrong constant in the implementation cannot make a row
/// pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The error code the reads whose recorded refusal of a token they did not issue shows the
/// modelled fault answer it under
/// (`smithy_query(query="operation",operation="DescribeTrafficSources")`: errors include
/// `InvalidNextToken`, awsQueryError code `InvalidNextToken`, httpError 400).
const INVALID_NEXT_TOKEN: &str = "InvalidNextToken";

/// The expression `XmlString` declares — the shape every `NextToken` member of this service
/// targets (`smithy_query(query="shape",shape="XmlString")`) — as the MODEL writes it: the
/// printable range of XML, with the planes above the Basic Multilingual Plane written as the
/// UTF-16 surrogate-pair range that encodes them.
const XML_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// The member path a clause names this service's `NextToken` at: a member names itself in
/// lowerCamel there, where an awsQuery request spells it as the model declares it.
const NEXT_TOKEN_MEMBER: &str = "nextToken";

/// The whole message a refusal of a value outside its member's `@pattern` states: the member
/// path, the expression's body — the anchor pair a whole-value expression wraps it in removed
/// — and no value at all, which the XML answer could not carry.
fn pattern_error(member: &str, expression: &str) -> String {
    let printed = expression
        .strip_prefix('^')
        .and_then(|body| body.strip_suffix('$'))
        .unwrap_or(expression);
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Member \
         must satisfy regular expression pattern: {printed}"
    )
}

/// How one read states its refusal of a legal token it never issued, written out here rather
/// than taken from the implementation, so a wrong sentence in the implementation cannot make a
/// row pass.
#[derive(Debug, Clone, Copy)]
enum Unissued {
    /// The modelled fault, with the token stated in the past tense:
    /// `DescribeAutoScalingGroups` and `DescribeScalingActivities`.
    PastTense,
    /// The modelled fault, with the token stated in the present tense:
    /// `DescribeNotificationConfigurations`, `DescribeScheduledActions`,
    /// `DescribeAutoScalingInstances`, `DescribeWarmPool`, `DescribeLoadBalancers` and
    /// `DescribeTrafficSources`.
    PresentTense,
    /// The modelled fault, with that present-tense sentence closed by a period:
    /// `DescribeInstanceRefreshes`.
    TerminatedSentence,
    /// The modelled fault, with the member named by its ROLE: `DescribePolicies`.
    PaginationToken,
    /// The service-common refusal of a bad member VALUE, naming the member and the value
    /// submitted for it: `DescribeTags` and `DescribeLoadBalancerTargetGroups`.
    ValueViolation,
}

impl Unissued {
    /// The wire error code this refusal travels with.
    fn code(self) -> &'static str {
        match self {
            Self::PastTense
            | Self::PresentTense
            | Self::TerminatedSentence
            | Self::PaginationToken => INVALID_NEXT_TOKEN,
            Self::ValueViolation => VALIDATION_ERROR,
        }
    }

    /// The whole message this read states for `token`.
    fn message(self, token: &str) -> String {
        match self {
            Self::PastTense => format!("The token '{token}' was invalid"),
            Self::PresentTense => format!("The token '{token}' is invalid"),
            Self::TerminatedSentence => format!("The token '{token}' is invalid."),
            Self::PaginationToken => format!("The pagination token '{token}' is invalid"),
            Self::ValueViolation => format!("NextToken: {token}"),
        }
    }
}

/// The group every group-scoped read below pages over.
const GROUP: &str = "asg-next-token-contract";

/// One paginated read: the awsQuery action, the members the MODEL requires of it beside the
/// token, the page size it has to be given one for, and how it states a refusal of a legal
/// token it never issued.
struct Read {
    action: &'static str,
    required: Vec<(String, String)>,
    page_size: Option<&'static str>,
    unissued: Unissued,
}

impl Read {
    /// The members a request carries beside the token: the required ones, and the page size
    /// where the read pages against the one the request states.
    fn members(&self) -> Vec<(String, String)> {
        let mut members = self.required.clone();
        if let Some(size) = self.page_size {
            members.push(p("MaxRecords", size));
        }
        members
    }
}

/// Every paginated read of this service, with the members each needs beside the token.
///
/// `DescribeLoadBalancers` and `DescribeTrafficSources` page against the page size the request
/// states, so each is given one; the rest page against their own default. The group name is
/// carried by exactly the five reads whose model requires it
/// (`smithy_query(query="operation",operation="DescribeWarmPool,DescribeInstanceRefreshes,DescribeLoadBalancers,DescribeTrafficSources,DescribeLoadBalancerTargetGroups")`),
/// so no row is answered for a member it left out.
fn reads() -> Vec<Read> {
    let group = || vec![p("AutoScalingGroupName", GROUP)];
    vec![
        Read {
            action: "DescribeAutoScalingGroups",
            required: Vec::new(),
            page_size: None,
            unissued: Unissued::PastTense,
        },
        Read {
            action: "DescribeScalingActivities",
            required: Vec::new(),
            page_size: None,
            unissued: Unissued::PastTense,
        },
        Read {
            action: "DescribeAutoScalingInstances",
            required: Vec::new(),
            page_size: None,
            unissued: Unissued::PresentTense,
        },
        Read {
            action: "DescribeNotificationConfigurations",
            required: Vec::new(),
            page_size: None,
            unissued: Unissued::PresentTense,
        },
        Read {
            action: "DescribeScheduledActions",
            required: Vec::new(),
            page_size: None,
            unissued: Unissued::PresentTense,
        },
        Read {
            action: "DescribeTags",
            required: Vec::new(),
            page_size: None,
            unissued: Unissued::ValueViolation,
        },
        Read {
            action: "DescribePolicies",
            required: Vec::new(),
            page_size: None,
            unissued: Unissued::PaginationToken,
        },
        Read {
            action: "DescribeWarmPool",
            required: group(),
            page_size: None,
            unissued: Unissued::PresentTense,
        },
        Read {
            action: "DescribeInstanceRefreshes",
            required: group(),
            page_size: None,
            unissued: Unissued::TerminatedSentence,
        },
        Read {
            action: "DescribeLoadBalancerTargetGroups",
            required: group(),
            page_size: None,
            unissued: Unissued::ValueViolation,
        },
        Read {
            action: "DescribeLoadBalancers",
            required: group(),
            page_size: Some("100"),
            unissued: Unissued::PresentTense,
        },
        Read {
            action: "DescribeTrafficSources",
            required: group(),
            page_size: Some("50"),
            unissued: Unissued::PresentTense,
        },
    ]
}

/// Legal `NextToken` values this service never issued: every one of them inside the member's
/// character class, differing in length, in character set and in form — free text, the
/// emulator's own former cursor spelling, a bare number, the shape of a token this service
/// issues (base64 characters at an issued token's width), text carrying the three whitespace
/// characters the class names beside the printable range, and text the XML answer must escape.
fn unissued_tokens() -> Vec<String> {
    vec![
        "not-a-token".to_string(),
        "next-1".to_string(),
        "0".to_string(),
        "sim2real-forged-token-f180e0288e19".to_string(),
        format!("{}==", "QUJD".repeat(30)),
        "page 2\r\nof 3\tat once".to_string(),
        "<token & 'quoted'>".to_string(),
    ]
}

/// Create the group every group-scoped read pages over, with no capacity of its own.
async fn create_group(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    let (status, body) = query(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", name),
            ("LaunchTemplate.LaunchTemplateName", "lt-1"),
            ("MinSize", "0"),
            ("MaxSize", "3"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating {name:?} must succeed, got {status} with {body:?}"
    );
}

/// RULE: a legal `NextToken` this service never issued is refused for the TOKEN — the
/// `InvalidNextToken` the read models, or the member-value refusal the two reads whose
/// recordings show it answer — in that read's own sentence quoting the token submitted, and
/// never as a fault in the request's text.
#[tokio::test]
async fn a_legal_token_the_service_never_issued_is_refused_for_the_token() {
    let router = router_with(new_engine());
    create_group(&router, GROUP).await;

    for read in reads() {
        for token in unissued_tokens() {
            let case = format!("{} with the token {token:?}", read.action);
            let mut params = read.members();
            params.push(p("NextToken", token.clone()));
            let (status, body) = query(&router, read.action, &borrowed(&params)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body:?}"
            );
            let answered = (
                tag_value(&body, "Code"),
                xml_unescape(&tag_value(&body, "Message")),
            );
            let expected = (
                read.unissued.code().to_string(),
                read.unissued.message(&token),
            );
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            // Whichever code the read answers, the refusal is about the token the caller is
            // holding and not about the characters it carries: the validation layer's own
            // template never appears for a value the class admits.
            assert!(
                answered.1.contains(token.as_str()) && !answered.1.contains("validation error"),
                "case {case:?}: expected the token quoted and no validation-error template, got \
                 {answered:?}"
            );
        }
    }
}

/// RULE: a `NextToken` carrying a character its member's class does not admit is refused as a
/// fault in the REQUEST — the validation layer's one template, under `ValidationError` — for
/// every read and wherever in the value the character sits, and ahead of every other rule a
/// read holds the request to: the group it pages over is not resolved, and the page size
/// `DescribeLoadBalancers` and `DescribeTrafficSources` need beside a token is not demanded.
#[tokio::test]
async fn a_token_outside_the_member_character_class_is_a_request_fault() {
    let router = router_with(new_engine());
    // Deliberately NOT created: the class is read before any state is, so the rows below are
    // answered the same way on a group the account does not hold.
    let expected = pattern_error(NEXT_TOKEN_MEMBER, XML_STRING_PATTERN);

    // (case, a character the class does not admit)
    let outside: [(&str, char); 4] = [
        ("the start-of-text character", '\u{3}'),
        ("a C0 control character", '\u{1}'),
        ("a unit separator", '\u{1F}'),
        ("a noncharacter past the second range", '\u{FFFE}'),
    ];
    for read in reads() {
        for (what, character) in outside {
            for (where_, token) in [
                ("leading", format!("{character}page-2")),
                ("inside", format!("page{character}2")),
                ("trailing", format!("page-2{character}")),
            ] {
                let case = format!(
                    "{} with {what} {where_} in its token",
                    read.action
                );
                // The members the MODEL requires are carried, and NOTHING else: the page size
                // the two attachment reads demand beside a token is left out, and the group
                // every group-scoped read pages over was never created.
                let mut params = read.required.clone();
                params.push(p("NextToken", token.clone()));
                let (status, body) = query(&router, read.action, &borrowed(&params)).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {body:?}"
                );
                let answered = (
                    tag_value(&body, "Code"),
                    xml_unescape(&tag_value(&body, "Message")),
                );
                assert_eq!(
                    answered,
                    (VALIDATION_ERROR.to_string(), expected.clone()),
                    "case {case:?}: expected {VALIDATION_ERROR} {expected:?}, got {answered:?}"
                );
            }
        }
    }
}

/// RULE: the refusals above are about the token, not about paging — a token this service DID
/// issue resumes the walk it was issued for, so a read hands back every item exactly once
/// over pages of one.
///
/// Driven through two reads over a list of three items, so a walk takes a token from a page
/// that is neither the first nor the last: the account's groups and the tags those groups
/// carry.
#[tokio::test]
async fn a_token_this_service_issued_resumes_the_walk_it_was_issued_for() {
    let router = router_with(new_engine());
    let groups = ["asg-walk-a", "asg-walk-b", "asg-walk-c"];
    for group in groups {
        create_group(&router, group).await;
    }
    for (index, group) in groups.iter().enumerate() {
        let (status, body) = query(
            &router,
            "CreateOrUpdateTags",
            &[
                ("Tags.member.1.ResourceId", group),
                ("Tags.member.1.ResourceType", "auto-scaling-group"),
                ("Tags.member.1.Key", "walk"),
                ("Tags.member.1.Value", &format!("item-{index}")),
                ("Tags.member.1.PropagateAtLaunch", "false"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "tagging {group:?} must succeed, got {status} with {body:?}"
        );
    }

    // (case, the action, the element each item of its page is reported under)
    let walks = [
        ("the groups of the account", "DescribeAutoScalingGroups", "AutoScalingGroupName"),
        ("the tags of those groups", "DescribeTags", "ResourceId"),
    ];
    for (case, action, item) in walks {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One page per item plus the page that ends the walk, and no more: a walk that never
        // ended would otherwise run forever.
        for page in 0..=groups.len() {
            let mut params = vec![p("MaxRecords", "1")];
            if let Some(token) = &token {
                params.push(p("NextToken", token.clone()));
            }
            let (status, body) = query(&router, action, &borrowed(&params)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: page {page} must be served, got {status} with {body:?}"
            );
            walked.extend(tag_values(&body, item));
            token = element_or_absent(&body, "NextToken").map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: the walk must end, got a further token {token:?}"
        );
        let expected: Vec<String> = groups.iter().map(|group| group.to_string()).collect();
        assert_eq!(
            walked, expected,
            "case {case:?}: expected every item once in order, got {walked:?}"
        );
    }
}
