// SPDX-License-Identifier: CC0-1.0

//! What an agent space's threat models are, end to end over the wire, when some of the
//! creates aimed at it were REFUSED: a create the service does not accept writes no record,
//! so `ListThreatModels` and `BatchGetThreatModels` report the accepted creates and nothing
//! else.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing here can pass against a handler
//! that answers a canned body: a summary must come back out of the shared store, under the
//! records the accepted creates persisted.
//!
//! The rules this suite owns:
//!
//! * `CreateThreatModel` accepts a `title` only inside the service's title rule — it opens
//!   with a letter or a digit, carries only letters, digits, hyphens, underscores and
//!   forward slashes, and is at most the published ceiling of characters — and refuses one
//!   outside it with HTTP 400 `ValidationException` stating that rule;
//! * a refused create writes NOTHING: the agent space's listing holds exactly the threat
//!   models whose creates were accepted and the ids those creates minted, in one order, and
//!   drains to an empty list once the client deletes the ones it created.
//!
//! Each rule is asserted over a TABLE of titles whose rows differ along WHY the title is
//! inside or outside the rule: the characters it carries, the character it opens with, and
//! its length at and past the ceiling.

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    MAX_THREAT_MODEL_TITLE_LENGTH, THREAT_MODEL_TITLE_INVALID,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, emulator, member, ok, strings};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// One row of the title table: the case, the title the create sends, and whether the
/// service's title rule admits it.
struct TitleCase {
    case: String,
    title: String,
    accepted: bool,
}

/// The titles this suite drives, spanning the rule the refusal sentence states: a title
/// opens with a letter or a digit, carries only letters, digits, hyphens, underscores and
/// forward slashes, and is at most [`MAX_THREAT_MODEL_TITLE_LENGTH`] characters long.
///
/// The accepted rows differ along which of the accepted characters they carry and the
/// character they open with; the refused rows along which character puts them outside the
/// set, where that character sits, and how far past the ceiling they run — including the
/// ceiling itself and one character past it.
fn title_cases() -> Vec<TitleCase> {
    let rows: Vec<(&str, String, bool)> = vec![
        ("a hyphenated name", "order-intake-service".to_string(), true),
        (
            "a path-like name, forward slashes and all",
            "invoice/export-job".to_string(),
            true,
        ),
        ("a name opening with a digit", "2026-rerun".to_string(), true),
        (
            "underscores beside upper and lower case letters",
            "Order_Intake_2".to_string(),
            true,
        ),
        ("a single letter", "t".to_string(), true),
        ("a single digit", "7".to_string(), true),
        (
            "a name exactly at the ceiling",
            "c".repeat(MAX_THREAT_MODEL_TITLE_LENGTH),
            true,
        ),
        ("a name carrying a space", "order intake".to_string(), false),
        (
            "a name carrying a dot",
            "order.intake.service".to_string(),
            false,
        ),
        (
            "a name carrying a colon",
            "order:intake".to_string(),
            false,
        ),
        (
            "a name carrying a parenthesis and an em dash",
            "order-intake (2) \u{2014} rerun".to_string(),
            false,
        ),
        (
            "a name opening with a hyphen",
            "-order-intake".to_string(),
            false,
        ),
        (
            "a name opening with an underscore",
            "_order_intake".to_string(),
            false,
        ),
        (
            "a name opening with a forward slash",
            "/invoice/export-job".to_string(),
            false,
        ),
        (
            "a name one character past the ceiling",
            "c".repeat(MAX_THREAT_MODEL_TITLE_LENGTH + 1),
            false,
        ),
        (
            "a name far past the ceiling",
            "c".repeat(MAX_THREAT_MODEL_TITLE_LENGTH * 3),
            false,
        ),
    ];
    rows.into_iter()
        .map(|(case, title, accepted)| TitleCase {
            case: case.to_string(),
            title,
            accepted,
        })
        .collect()
}

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        case,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// A `CreateThreatModel` request for `title` in `agent_space_id`, naming material the
/// analysis reads so the row fails on its title alone.
fn create_request(agent_space_id: &str, title: &str) -> Value {
    json!({
        "agentSpaceId": agent_space_id,
        "title": title,
        "serviceRole": LISTED_ROLE,
        "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}]},
    })
}

/// Every `(threatModelId, title)` the space's listing reports, walked page by page with
/// `page_size` so the answer cannot depend on how the caller pages.
async fn listed(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    page_size: i32,
    case: &str,
) -> Vec<(String, String)> {
    let mut collected = Vec::new();
    let mut token: Option<String> = None;
    // A page carries at least one record while one remains, so a space holding at most the
    // quota of threat models needs no more pages than that; the bound only keeps a broken
    // cursor from looping forever.
    for _ in 0..=200 {
        let mut request = json!({"agentSpaceId": agent_space_id, "maxResults": page_size});
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let answer = call(router, "ListThreatModels", &request).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected ListThreatModels to answer 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        for summary in array(&answer.body, "threatModelSummaries", case) {
            let id = member(&summary, "threatModelId").unwrap_or_else(|| {
                panic!("case {case:?}: a summary carries no threatModelId: {summary}")
            });
            let title = member(&summary, "title").unwrap_or_else(|| {
                panic!("case {case:?}: a summary carries no title: {summary}")
            });
            collected.push((id, title));
        }
        token = member(&answer.body, "nextToken");
        if token.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: paging ListThreatModels did not terminate")
}

/// RULE: `CreateThreatModel` stores a threat model only for a `title` inside the service's
/// title rule and refuses one outside it with HTTP 400 `ValidationException` stating that
/// rule, so the agent space's listing holds exactly the threat models whose creates were
/// accepted — the ids those creates minted and the titles they sent — however the caller
/// pages it, and a batch read of those ids resolves every one.
#[tokio::test]
async fn the_listing_holds_only_the_threat_models_the_title_rule_admitted() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-titles", "seed").await;

    let mut admitted: Vec<(String, String)> = Vec::new();
    let mut refused_titles: Vec<String> = Vec::new();
    for row in title_cases() {
        let TitleCase {
            case,
            title,
            accepted,
        } = row;
        let answer = call(
            &router,
            "CreateThreatModel",
            &create_request(&agent_space_id, &title),
        )
        .await;

        if accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the title {title:?} to be accepted, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            let id = member(&answer.body, "threatModelId").unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the create returned no threatModelId: {}",
                    answer.body
                )
            });
            assert_eq!(
                member(&answer.body, "title").as_deref(),
                Some(title.as_str()),
                "case {case:?}: expected the create to report the title it stored, got {}",
                answer.body
            );
            admitted.push((id, title));
            continue;
        }

        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected the title {title:?} to be refused with 400, got {} ({}) \
             with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {case:?}: expected the ValidationException shape, got {:?} with {}",
            answer.error_code, answer.body
        );
        // The sentence STATES the rule, so it is fixed text: it quotes back neither the
        // title, nor the member name, nor the ceiling, and names no member path.
        assert_eq!(
            member(&answer.body, "message").as_deref(),
            Some(THREAT_MODEL_TITLE_INVALID),
            "case {case:?}: expected the service's sentence for a title outside its rule, got {}",
            answer.body
        );
        assert!(
            answer.body.get("fieldList").is_none(),
            "case {case:?}: expected a refusal that states the rule rather than naming a \
             member, got {}",
            answer.body
        );
        assert!(
            answer.body.get("threatModelId").is_none(),
            "case {case:?}: a refusal minted an identity: {}",
            answer.body
        );
        refused_titles.push(title);
    }

    // The listing holds the accepted creates and nothing else, whatever the page size: no
    // summary carries a refused title, and the ids are exactly the ones the creates minted.
    for page_size in [1, 2, 3, 100] {
        let case = format!("maxResults {page_size}");
        let reported = listed(&router, &agent_space_id, page_size, &case).await;
        assert_eq!(
            reported.len(),
            admitted.len(),
            "case {case:?}: expected the listing to hold the {} accepted threat models, got \
             {reported:?}",
            admitted.len()
        );
        let mut reported_sorted = reported.clone();
        reported_sorted.sort();
        let mut admitted_sorted = admitted.clone();
        admitted_sorted.sort();
        assert_eq!(
            reported_sorted, admitted_sorted,
            "case {case:?}: expected the listing to report exactly the accepted creates, got \
             {reported:?}"
        );
        for refused in &refused_titles {
            assert!(
                !reported.iter().any(|(_, title)| title == refused),
                "case {case:?}: the listing reported {refused:?}, a title the service refused: \
                 {reported:?}"
            );
        }
    }

    // And the records are really there: the batch read of the accepted ids resolves every
    // one of them, under the title its create sent.
    let ids: Vec<String> = admitted.iter().map(|(id, _)| id.clone()).collect();
    let read = ok(
        &router,
        "BatchGetThreatModels",
        &json!({"agentSpaceId": agent_space_id, "threatModelIds": ids}),
        "the accepted ids",
    )
    .await;
    let resolved: Vec<(String, String)> = array(&read, "threatModels", "the accepted ids")
        .iter()
        .map(|record| {
            (
                member(record, "threatModelId").expect("a record carries its id"),
                member(record, "title").expect("a record carries its title"),
            )
        })
        .collect();
    assert_eq!(
        resolved, admitted,
        "expected the batch read to resolve every accepted threat model, got {resolved:?}"
    );
    assert!(
        strings(&read, "notFound", "the accepted ids").is_empty(),
        "expected no accepted id to be unresolvable, got {read}"
    );
}

/// RULE: a refused create leaves the agent space exactly as it found it, so a space whose
/// every create the title rule refused lists NO threat model — an empty
/// `threatModelSummaries` and no cursor — and the first summary of a space that then
/// accepts one create is that create's own threat model.
#[tokio::test]
async fn a_space_whose_creates_were_refused_holds_no_threat_model() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-refused", "seed").await;

    let refused: Vec<TitleCase> = title_cases()
        .into_iter()
        .filter(|row| !row.accepted)
        .collect();
    assert!(
        refused.len() > 1,
        "expected the title table to carry several titles outside the rule, got {}",
        refused.len()
    );
    for row in &refused {
        let answer = call(
            &router,
            "CreateThreatModel",
            &create_request(&agent_space_id, &row.title),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {:?}: expected the create to be refused, got {} ({}) with {}",
            row.case, answer.status, answer.error_code, answer.body
        );
    }

    // Nothing was written, so the space reads as empty — the member is present and empty
    // rather than absent, and no cursor invites another page.
    let answer = call(
        &router,
        "ListThreatModels",
        &json!({"agentSpaceId": agent_space_id}),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "expected a listing of the space to answer 200, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    assert_eq!(
        array(&answer.body, "threatModelSummaries", "no accepted create"),
        Vec::<Value>::new(),
        "expected an empty listing after only refused creates, got {}",
        answer.body
    );
    assert!(
        member(&answer.body, "nextToken").is_none(),
        "expected no cursor over an empty listing, got {}",
        answer.body
    );

    // The one create the rule admits is then the whole listing, at its first position.
    let created = ok(
        &router,
        "CreateThreatModel",
        &create_request(&agent_space_id, "order-intake-service"),
        "the accepted create",
    )
    .await;
    let id = member(&created, "threatModelId").expect("the create returns an id");
    let reported = listed(&router, &agent_space_id, 100, "the accepted create").await;
    assert_eq!(
        reported,
        vec![(id, "order-intake-service".to_string())],
        "expected the listing to hold only the accepted create, got {reported:?}"
    );
}

/// RULE: the listing tracks the store in both directions, so once the client deletes the
/// threat models it created the agent space's listing drains to an empty list — a refused
/// create left nothing behind for it to keep reporting.
#[tokio::test]
async fn deleting_the_created_threat_models_drains_the_listing() {
    // The rows differ along how many creates the rule admitted before the delete.
    for held in [1_usize, 2, 4] {
        let case = format!("{held} threat models created");
        let router = emulator();
        let agent_space_id = create_agent_space(&router, "threat-model-drain", &case).await;

        // A refused create between the accepted ones, so the delete has a chance to leave a
        // residue of it behind.
        let mut created: Vec<String> = Vec::new();
        for index in 0..held {
            let refused = call(
                &router,
                "CreateThreatModel",
                &create_request(&agent_space_id, &format!("order intake {index}")),
            )
            .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected the title with a space to be refused, got {} with {}",
                refused.status, refused.body
            );
            let accepted = ok(
                &router,
                "CreateThreatModel",
                &create_request(&agent_space_id, &format!("order-intake-{index}")),
                &case,
            )
            .await;
            created.push(member(&accepted, "threatModelId").expect("the create returns an id"));
        }

        let before = listed(&router, &agent_space_id, 2, &case).await;
        assert_eq!(
            before.len(),
            held,
            "case {case:?}: expected the listing to hold the {held} accepted creates, got \
             {before:?}"
        );

        let deleted = ok(
            &router,
            "BatchDeleteThreatModels",
            &json!({"agentSpaceId": agent_space_id, "threatModelIds": created}),
            &case,
        )
        .await;
        assert_eq!(
            strings(&deleted, "deleted", &case),
            created,
            "case {case:?}: expected the delete to report every id the client created, got \
             {deleted}"
        );

        // The client deleted every id it was given, so nothing is left to list.
        let after = listed(&router, &agent_space_id, 2, &case).await;
        assert_eq!(
            after,
            Vec::<(String, String)>::new(),
            "case {case:?}: expected the listing to drain to empty, got {after:?}"
        );
    }
}
