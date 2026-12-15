// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule about the `NextToken` a paginated read of this
//! service hands out: the token PUBLISHES NO PAGE POSITION. It carries no field a client can
//! read a position out of and no field the service reads a position back from, so a value a
//! caller composes out of a position — a decimal ordinal, alone or joined to the body of a
//! token it holds — continues no enumeration.
//!
//! `NextToken` is documented only as "The token to use to retrieve the next set of results"
//! and constrained only by `@pattern(^[A-Za-z0-9+\/=_-]+$)`
//! (`smithy_query(query="shape", shape="NextToken")`): the model states NO internal syntax
//! for the value, because a client does not read a token — it hands the value back as it was
//! given. A character the pattern allows is therefore a character OF the rendering, not a
//! field separator: a token may well begin with a digit, or with a digit and a `-`, without
//! any of it naming a page. What the rules pinned here say is that nothing can be read out
//! of it or written into it:
//!
//! 1. A value carrying a page position is refused: a bare page ordinal, an ordinal joined to
//!    the issued token, an ordinal joined to the resume key or to a cursor document naming
//!    it, the issued token with its leading `-`-delimited field replaced by another ordinal,
//!    and the issued token with that leading field dropped — each answered
//!    `400 ValidationException`, classified `CANNOT_PARSE` and naming `NextToken`, serving no
//!    page. A page is served for the EXACT token the service issued and for nothing else, so
//!    no position a caller states — whether composed, or edited into a token it was handed —
//!    is a position the service pages from.
//! 2. The token is not a position with a body: two tokens issued at two positions of ONE
//!    enumeration differ past their leading `-`-delimited field as well, so neither the
//!    position nor the rest of the token can be lifted out of it and recombined.
//! 3. The issued token still resumes, and the refusals above changed nothing a later caller
//!    sees: following the issued tokens enumerates exactly what one full page reports, each
//!    item once and in order.
//!
//! The rows differ along what the rule generalises over: WHICH paginated read issued the
//! token and therefore what kind of position its cursor names — a `QuestionId` of a lens
//! review, and a `MilestoneNumber`, which is a NUMBER, the cursor a published ordinal would
//! be most plausible for — the wire form each binds its paging members to (the query string
//! and the request body), and HOW the value under test states a position (eight forms, two
//! of them built by taking an issued token apart).
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the resource builders are the shared
//! `super::workload_harness`.

use base64::engine::general_purpose::URL_SAFE as BASE64;
use base64::Engine as _;
use serde_json::{json, Value};

use super::workload_harness::{created_id, encode_path_segment, minimal_create, Answer, Client};

/// The page size every read under test is driven at: one item a page, so a selection holding
/// more than one item leaves items behind the page and a token with them.
const ONE_PER_PAGE: usize = 1;

/// How many items the milestone collection under test holds: more than one page's worth at
/// [`ONE_PER_PAGE`], so the walk takes several pages and more than one token is issued.
const ITEM_COUNT: usize = 3;

/// A page large enough to hold the whole of either selection under test at once — the
/// modelled `MaxResults` maximum, which is also what a request omitting it asks for — so the
/// walk can be checked against what the whole selection reports.
const WHOLE_PAGE: usize = 50;

/// The AWS-official lens the answers read under test is taken against — the lens a workload
/// reviews by default — and the pillar that read is narrowed to, so one page of
/// [`WHOLE_PAGE`] holds the whole selection (the lens asks more questions than that).
const FRAMEWORK_LENS: &str = "wellarchitected";
const FRAMEWORK_PILLAR: &str = "costOptimization";

/// One paginated read under test, with whatever its pages are listed from.
enum Read {
    /// `ListAnswers`: the cursor names a `QuestionId` of the lens under review, and the
    /// paging members travel in the query string.
    Answers(String),
    /// `ListMilestones`: the cursor names a `MilestoneNumber` — a number — and the paging
    /// members travel in the request body.
    Milestones(String),
}

impl Read {
    /// The list member the read reports its page in.
    fn page_member(&self) -> &'static str {
        match self {
            Read::Answers(_) => "AnswerSummaries",
            Read::Milestones(_) => "MilestoneSummaries",
        }
    }

    /// The member that identifies one reported item, which is also what the read orders and
    /// resumes its pages by — the position a token stands for.
    fn id_member(&self) -> &'static str {
        match self {
            Read::Answers(_) => "QuestionId",
            Read::Milestones(_) => "MilestoneNumber",
        }
    }

    /// The read itself, at `page_size` items a page and resuming from `token` when one is
    /// given. A token bound to the query string is percent-encoded, the way a client encodes
    /// any query value, so what is under test is the value the handler reads rather than
    /// which of its characters needed escaping on the way back.
    async fn list(&self, client: &Client, page_size: usize, token: Option<&str>) -> Answer {
        match self {
            Read::Answers(workload_id) => {
                let query = match token {
                    Some(token) => format!(
                        "MaxResults={page_size}&NextToken={}",
                        encode_path_segment(token)
                    ),
                    None => format!("MaxResults={page_size}"),
                };
                client
                    .send(
                        "GET",
                        &format!(
                            "/workloads/{}/lensReviews/{FRAMEWORK_LENS}/answers\
                             ?PillarId={FRAMEWORK_PILLAR}&{query}",
                            encode_path_segment(workload_id)
                        ),
                        None,
                    )
                    .await
            }
            Read::Milestones(workload_id) => {
                let mut body = json!({ "MaxResults": page_size });
                if let Some(token) = token {
                    body["NextToken"] = json!(token);
                }
                client
                    .send(
                        "POST",
                        &format!(
                            "/workloads/{}/milestonesSummaries",
                            encode_path_segment(workload_id)
                        ),
                        Some(body),
                    )
                    .await
            }
        }
    }
}

/// One page: the ids it reported, in order, and the `NextToken` it answered with. The ids are
/// read as JSON values, so a number-valued cursor's items are compared as the read reports
/// them rather than through a string the test invented.
async fn page_of(
    client: &Client,
    read: &Read,
    page_size: usize,
    token: Option<&str>,
    case: &str,
) -> (Vec<String>, Option<String>) {
    let answer = read.list(client, page_size, token).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200, got {answer:?}"
    );
    let page = answer
        .body
        .get(read.page_member())
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the read must report {}, got {answer:?}",
                read.page_member()
            )
        });
    let ids = page
        .iter()
        .map(|item| {
            item.get(read.id_member())
                .unwrap_or(&Value::Null)
                .to_string()
        })
        .collect();
    let next_token = answer
        .body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (ids, next_token)
}

/// What is left of `token` once its leading `-`-delimited field is dropped — how a client
/// that read a token as `<position>-<body>` would take it apart. The whole token when it
/// holds no `-` at all, which is itself nothing to take apart.
fn past_the_leading_field(token: &str) -> &str {
    token.split_once('-').map_or(token, |(_, body)| body)
}

/// A decimal page ordinal that is not `field`, for the row that edits the leading field of
/// an issued token into another position.
fn another_ordinal_than(field: &str) -> &'static str {
    if field == "1" {
        "2"
    } else {
        "1"
    }
}

/// Every value stating a page POSITION that a caller could compose or edit together, none of
/// which is a value this service handed out. Answers (what a failing assertion calls the row,
/// the `NextToken` to send).
///
/// `issued` is the token the first page carried, `resume_key` the id of the item the next
/// page starts at — what the issued token stands for — and `pages` how many pages the
/// selection takes, so one row states a position past the first. Every row is inside
/// `NextToken`'s own `@pattern`, so the handler, not the boundary's constraint check, is
/// what refuses it.
fn position_claims(issued: &str, resume_key: &str, pages: usize) -> Vec<(String, String)> {
    let mut rows = vec![
        ("a bare first-page ordinal".to_string(), "0".to_string()),
        ("a bare later-page ordinal".to_string(), pages.to_string()),
        (
            "a page ordinal joined to the issued token".to_string(),
            format!("0-{issued}"),
        ),
        (
            "a later page ordinal joined to the issued token".to_string(),
            format!("{pages}-{issued}"),
        ),
        (
            "a page ordinal joined to the resume key base64-encoded".to_string(),
            format!("0-{}", BASE64.encode(resume_key)),
        ),
        (
            "a page ordinal joined to a cursor document base64-encoded".to_string(),
            format!("1-{}", BASE64.encode(format!("{{\"q\":\"{resume_key}\"}}"))),
        ),
    ];
    // The two rows that take the issued token apart as `<position>-<body>`, when it carries
    // a `-` to take apart at all: the leading field edited into another position, and the
    // body on its own. A token whose `-` is its last character leaves no body, and an empty
    // value is outside the member's pattern, so that row is left out rather than sent.
    if let Some((leading, body)) = issued.split_once('-') {
        if !body.is_empty() {
            rows.push((
                "the issued token with its leading field replaced by a page ordinal"
                    .to_string(),
                format!("{}-{body}", another_ordinal_than(leading)),
            ));
            rows.push((
                "the issued token without its leading field".to_string(),
                body.to_string(),
            ));
        }
    }
    rows
}

/// The reads under test, each over a selection holding more than one page's worth at
/// [`ONE_PER_PAGE`].
async fn reads() -> Vec<(&'static str, Client, Read)> {
    let answer_client = Client::new();
    let answer_host = created_id(
        &answer_client
            .create(minimal_create("token-position-answers", "tok-position-answers"))
            .await,
        "answer-host",
    );

    let milestone_client = Client::new();
    let milestone_host = created_id(
        &milestone_client
            .create(minimal_create(
                "token-position-milestones",
                "tok-position-host",
            ))
            .await,
        "milestone-host",
    );
    for number in 1..=ITEM_COUNT {
        let answer = milestone_client
            .send(
                "POST",
                &format!("/workloads/{milestone_host}/milestones"),
                Some(json!({
                    "MilestoneName": format!("token-position-{number}"),
                    "ClientRequestToken": format!("tok-position-milestone-{number}"),
                })),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case \"milestone-{number}\": expected CreateMilestone 200, got {answer:?}"
        );
    }

    vec![
        ("ListAnswers", answer_client, Read::Answers(answer_host)),
        (
            "ListMilestones",
            milestone_client,
            Read::Milestones(milestone_host),
        ),
    ]
}

/// Rules 1, 2 and 3, over every read under test.
#[tokio::test]
async fn a_paging_token_publishes_no_page_position() {
    for (operation, client, read) in reads().await {
        // What one full page reports, which is what the walk below has to enumerate, and the
        // page the issued token resumes at.
        let whole = format!("{operation}/whole-selection");
        let (expected, whole_token) = page_of(&client, &read, WHOLE_PAGE, None, &whole).await;
        assert!(
            expected.len() > ONE_PER_PAGE,
            "case {whole:?}: expected more than {ONE_PER_PAGE} item(s) to page over, got {expected:?}"
        );
        assert_eq!(
            whole_token, None,
            "case {whole:?}: a page holding every item carries no NextToken, got {whole_token:?}"
        );

        let first = format!("{operation}/first-page");
        let (mut walked, token) = page_of(&client, &read, ONE_PER_PAGE, None, &first).await;
        let issued = token.unwrap_or_else(|| {
            panic!("case {first:?}: a page with items left behind must carry a NextToken")
        });
        // The item the token stands for: the one the resumed page starts at. Quoted as the
        // read reports it, so a number-valued cursor's key is unquoted here.
        let resume_key = expected[walked.len()].trim_matches('"').to_string();

        // Rule 1: no value stating a position serves a page.
        for (claim, candidate) in position_claims(&issued, &resume_key, expected.len()) {
            let case = format!("{operation}/{claim}");
            assert_ne!(
                candidate, issued,
                "case {case:?}: the row must differ from the issued token"
            );
            assert!(
                !candidate.is_empty()
                    && candidate
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-')),
                "case {case:?}: the row must satisfy ^[A-Za-z0-9+/=_-]+$ so the handler sees \
                 it, got {candidate:?}"
            );
            let answer = read.list(&client, ONE_PER_PAGE, Some(&candidate)).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: a position a caller states is not a token this service \
                 issued, so it is a 400, got {answer:?}"
            );
            assert_eq!(
                answer.error_code, "ValidationException",
                "case {case:?}: expected ValidationException, got {answer:?}"
            );
            assert_eq!(
                answer.body.get("Reason").and_then(Value::as_str),
                Some("CANNOT_PARSE"),
                "case {case:?}: a value that is no token of this service is CANNOT_PARSE, \
                 got {answer:?}"
            );
            let named: Vec<String> = answer
                .body
                .get("Fields")
                .and_then(Value::as_array)
                .map(|fields| {
                    fields
                        .iter()
                        .map(|field| {
                            field
                                .get("Name")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                named,
                vec!["NextToken".to_string()],
                "case {case:?}: the finding must name NextToken, got {answer:?}"
            );
            assert!(
                answer.body.get(read.page_member()).is_none(),
                "case {case:?}: a refused token serves no page, got {answer:?}"
            );
        }

        // Rule 3 (and the tokens rule 2 compares): the issued token still resumes, and the
        // refusals left nothing behind.
        let walk = format!("{operation}/walk");
        let mut tokens = vec![issued.clone()];
        let mut next_token = Some(issued);
        let mut pages = 1usize;
        while let Some(token) = next_token {
            pages += 1;
            assert!(
                pages <= expected.len() + 1,
                "case {walk:?}: paging must terminate, walked {walked:?}"
            );
            let (ids, following) =
                page_of(&client, &read, ONE_PER_PAGE, Some(&token), &walk).await;
            assert_eq!(
                ids.len(),
                ONE_PER_PAGE.min(expected.len() - walked.len()),
                "case {walk:?}: page {pages} must hold one item while items remain, got {ids:?}"
            );
            walked.extend(ids);
            if let Some(following) = &following {
                tokens.push(following.clone());
            }
            next_token = following;
        }
        assert_eq!(
            walked, expected,
            "case {walk:?}: following the issued tokens must enumerate the whole selection, \
             in order"
        );

        // Rule 2: two positions of one enumeration are not one body behind two leading
        // fields — were the token `<position>-<body>`, dropping that field would leave the
        // same value for every position of the enumeration.
        assert!(
            tokens.len() > 1,
            "case {walk:?}: the walk must issue more than one token to compare, got {tokens:?}"
        );
        for (index, token) in tokens.iter().enumerate() {
            for other in &tokens[index + 1..] {
                let case = format!("{operation}/two-positions");
                assert_ne!(
                    past_the_leading_field(token),
                    past_the_leading_field(other),
                    "case {case:?}: tokens of two positions must differ past their leading \
                     field as well, got {token:?} and {other:?}"
                );
            }
        }
    }
}
