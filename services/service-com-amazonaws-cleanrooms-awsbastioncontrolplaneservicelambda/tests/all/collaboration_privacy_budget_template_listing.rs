// SPDX-License-Identifier: CC0-1.0

//! `ListCollaborationPrivacyBudgetTemplates`: the privacy budget templates of ONE
//! collaboration, addressed through that collaboration.
//!
//! The rules under test:
//!
//! * the listing reports one summary per stored privacy budget template of the
//!   collaboration in the path, in creation order, projected onto
//!   `CollaborationPrivacyBudgetTemplateSummary` — the same record
//!   `GetCollaborationPrivacyBudgetTemplate` serves one at a time, narrowed to the members
//!   that shape declares — and nothing of another collaboration;
//! * it pages on `maxResults`/`nextToken`, so a page never carries more rows than asked,
//!   resuming on the returned token yields every template exactly once, and a complete page
//!   carries no token;
//! * it follows state: a collaboration with no template reports an empty list, a create
//!   adds exactly its own row, an update applied through the membership is reflected in the
//!   summary, and a delete removes it;
//! * a collaboration the caller is not a party to, a `maxResults` outside the declared
//!   range and a `nextToken` the service never handed out are refused with the modelled
//!   error for that failure, and a read changes nothing a later caller sees.
//!
//! The tables vary what those rules generalise over: both `PrivacyBudgetType` values and
//! both orders of creating them, collaborations holding zero, one and two templates, and
//! the page sizes that divide the set evenly and unevenly plus each published bound of
//! `maxResults`. Every request goes over the wire through the same `MultiServiceRouter`
//! the production router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, error_message, is_model_uuid, once_the_clock_has_left, Emulator,
};
// The create call, the budget-type catalog and the never-minted identifier are the ones
// `cleanrooms_privacy_budget_template` already defines, and the collaboration/membership
// setup plus the per-type create body are the ones `privacy_budget_template_listing`
// defines; this suite imports them rather than keeping a second copy.
use super::cleanrooms_privacy_budget_template::{
    create_template, ABSENT_UUID, ALL_PRIVACY_BUDGET_TYPES,
};
use super::privacy_budget_template_listing::{membership_in_new_collaboration, template_body};

/// The published bounds of `ListCollaborationPrivacyBudgetTemplatesInput$maxResults`
/// (model shape `MaxResults`, range 1..100).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The members `CollaborationPrivacyBudgetTemplateSummary` declares (model shape
/// `CollaborationPrivacyBudgetTemplateSummary`), each of which the full
/// `CollaborationPrivacyBudgetTemplate` carries under the same name.
const SUMMARY_MEMBERS: [&str; 8] = [
    "id",
    "arn",
    "collaborationId",
    "collaborationArn",
    "creatorAccountId",
    "privacyBudgetType",
    "createTime",
    "updateTime",
];

/// The members the collaboration-scoped summary shape does NOT declare: the two the
/// collaboration shape drops with the membership, and the two the full collaboration view
/// carries beyond the summary.
const MEMBERS_NOT_IN_SUMMARY: [&str; 4] =
    ["membershipId", "membershipArn", "autoRefresh", "parameters"];

/// `ListCollaborationPrivacyBudgetTemplates` over the wire, as the model binds it
/// (`GET /collaborations/{collaborationIdentifier}/privacybudgettemplates`), with `query`
/// appended to the path as given.
async fn list_collaboration_templates(
    emulator: &Emulator,
    collaboration_id: &str,
    query: &str,
) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/collaborations/{collaboration_id}/privacybudgettemplates{query}"),
            None,
        )
        .await
}

/// `GetCollaborationPrivacyBudgetTemplate` over the wire, as the model binds it.
async fn get_collaboration_template(
    emulator: &Emulator,
    collaboration_id: &str,
    template_id: &str,
) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/collaborations/{collaboration_id}/privacybudgettemplates/{template_id}"),
            None,
        )
        .await
}

/// `UpdatePrivacyBudgetTemplate` over the wire, as the model binds it.
async fn update_template(
    emulator: &Emulator,
    membership_id: &str,
    template_id: &str,
    body: Value,
) -> (u16, Value) {
    emulator
        .call(
            "PATCH",
            &format!("/memberships/{membership_id}/privacybudgettemplates/{template_id}"),
            Some(body),
        )
        .await
}

/// The ids the collaboration-scoped listing reports, walking every page.
async fn listed_ids(
    emulator: &Emulator,
    collaboration_id: &str,
    max_results: Option<i64>,
) -> Vec<String> {
    let case = format!("collaboration={collaboration_id} maxResults={max_results:?}");
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match (&token, max_results) {
            (Some(t), Some(max)) => format!("?maxResults={max}&nextToken={t}"),
            (Some(t), None) => format!("?nextToken={t}"),
            (None, Some(max)) => format!("?maxResults={max}"),
            (None, None) => String::new(),
        };
        let (status, body) = list_collaboration_templates(emulator, collaboration_id, &query).await;
        assert_eq!(
            status, 200,
            "case {case}: expected ListCollaborationPrivacyBudgetTemplates 200, got {status} \
             with {body}"
        );
        let page = body["collaborationPrivacyBudgetTemplateSummaries"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case}: no collaborationPrivacyBudgetTemplateSummaries in {body}")
            });
        if let Some(max) = max_results {
            assert!(
                page.len() as i64 <= max,
                "case {case}: page carried {} rows, more than asked",
                page.len()
            );
        }
        for summary in page {
            seen.push(
                summary["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: a summary carried no id: {summary}"))
                    .to_string(),
            );
        }
        token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        pages += 1;
        assert!(
            pages <= 20,
            "case {case}: pagination did not terminate, saw {seen:?}"
        );
        if token.is_none() {
            break;
        }
    }
    seen
}

/// Create one template of each budget type under `membership_id`, in the order given, and
/// return their ids in creation order.
async fn create_each_type(
    emulator: &Emulator,
    membership_id: &str,
    membership_arn: &str,
    order: [&str; 2],
) -> Vec<String> {
    let mut created = Vec::new();
    for budget_type in order {
        let (status, body) = create_template(
            emulator,
            membership_id,
            template_body(budget_type, membership_arn),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup {budget_type:?}: CreatePrivacyBudgetTemplate failed with {status}: {body}"
        );
        created.push(
            body["privacyBudgetTemplate"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("setup {budget_type:?}: no template id in {body}"))
                .to_string(),
        );
    }
    created
}

/// RULE: the collaboration-scoped listing pages, in creation order, exactly the privacy
/// budget templates of the collaboration in the path — every one of them once, none of
/// another collaboration — and paging it does not consume it.
#[tokio::test]
async fn collaboration_listing_pages_that_collaborations_templates_exactly_once() {
    let emulator = Emulator::new();

    // One collaboration holds a template of EVERY budget type (the uniqueness key is
    // (collaboration, privacyBudgetType), so that is the largest set one collaboration can
    // hold), a second holds one, and a third holds none.
    let (full_collaboration, full_membership, full_arn) =
        membership_in_new_collaboration(&emulator, "cpbt-list-full").await;
    let created = create_each_type(
        &emulator,
        &full_membership,
        &full_arn,
        [ALL_PRIVACY_BUDGET_TYPES[0], ALL_PRIVACY_BUDGET_TYPES[1]],
    )
    .await;

    let (one_collaboration, one_membership, one_arn) =
        membership_in_new_collaboration(&emulator, "cpbt-list-one").await;
    let (status, created_one) = create_template(
        &emulator,
        &one_membership,
        template_body(ALL_PRIVACY_BUDGET_TYPES[1], &one_arn),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup cpbt-list-one: create failed with {status}: {created_one}"
    );
    let one_id = created_one["privacyBudgetTemplate"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup cpbt-list-one: no template id in {created_one}"))
        .to_string();

    let (empty_collaboration, _, _) =
        membership_in_new_collaboration(&emulator, "cpbt-list-empty").await;

    // Rows differ in page size: both published bounds of `maxResults`, a size that divides
    // the set evenly, one that does not, and unpaged.
    for max_results in [
        Some(MAX_RESULTS_MIN),
        Some(2),
        Some(3),
        Some(MAX_RESULTS_MAX),
        None,
    ] {
        let seen = listed_ids(&emulator, &full_collaboration, max_results).await;
        assert_eq!(
            seen, created,
            "case maxResults={max_results:?}: paging must yield every template of the \
             collaboration once, in creation order"
        );

        // Scoping: another collaboration reports only its own template, and one holding
        // none reports an empty list.
        let seen = listed_ids(&emulator, &one_collaboration, max_results).await;
        assert_eq!(
            seen,
            vec![one_id.clone()],
            "case maxResults={max_results:?}: a second collaboration must report only its own \
             template"
        );
        let seen = listed_ids(&emulator, &empty_collaboration, max_results).await;
        assert!(
            seen.is_empty(),
            "case maxResults={max_results:?}: a collaboration with no template must report an \
             empty list, got {seen:?}"
        );

        // A read answers the same twice, and paging through it does not consume it.
        let again = listed_ids(&emulator, &full_collaboration, max_results).await;
        assert_eq!(
            again, created,
            "case maxResults={max_results:?}: paging through the listing must not change what a \
             later caller sees"
        );
    }

    // A complete page carries no token, and the required member is present even when the
    // collaboration holds nothing.
    let (status, body) = list_collaboration_templates(&emulator, &empty_collaboration, "").await;
    assert_eq!(status, 200, "case empty: expected 200, got {status}: {body}");
    assert_eq!(
        body["collaborationPrivacyBudgetTemplateSummaries"]
            .as_array()
            .map(Vec::len),
        Some(0),
        "case empty: expected an empty collaborationPrivacyBudgetTemplateSummaries array, got \
         {body}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "case empty: a complete page must carry no nextToken, got {:?}",
        body.get("nextToken")
    );
}

/// RULE: each listed row is the stored template the collaboration-scoped single read
/// serves, narrowed to the members the summary shape declares.
#[tokio::test]
async fn each_listed_summary_is_the_collaboration_read_narrowed_to_the_summary_shape() {
    let emulator = Emulator::new();
    let (collaboration_id, membership_id, membership_arn) =
        membership_in_new_collaboration(&emulator, "cpbt-list-summaries").await;

    // Rows: every budget type, so neither type's projection is privileged.
    let created = create_each_type(
        &emulator,
        &membership_id,
        &membership_arn,
        [ALL_PRIVACY_BUDGET_TYPES[1], ALL_PRIVACY_BUDGET_TYPES[0]],
    )
    .await;

    let (status, listed) = list_collaboration_templates(&emulator, &collaboration_id, "").await;
    assert_eq!(status, 200, "listing failed with {status}: {listed}");
    let summaries = listed["collaborationPrivacyBudgetTemplateSummaries"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("no collaborationPrivacyBudgetTemplateSummaries in {listed}")
        })
        .clone();
    assert_eq!(
        summaries.len(),
        created.len(),
        "expected one summary per created template, got {listed}"
    );

    for summary in &summaries {
        let id = summary["id"]
            .as_str()
            .unwrap_or_else(|| panic!("a summary carried no id: {summary}"));
        assert!(
            is_model_uuid(id),
            "case {id:?}: the summary id must have the modelled form, got {id:?}"
        );
        let (status, read) = get_collaboration_template(&emulator, &collaboration_id, id).await;
        assert_eq!(
            status, 200,
            "case {id:?}: the listed template must be readable, got {status} with {read}"
        );
        let stored = &read["collaborationPrivacyBudgetTemplate"];
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                summary.get(member),
                stored.get(member),
                "case {id:?}: summary {member} must be the stored template's, got {:?} vs {:?}",
                summary.get(member),
                stored.get(member)
            );
        }
        for member in MEMBERS_NOT_IN_SUMMARY {
            assert!(
                summary.get(member).is_none(),
                "case {id:?}: the summary shape declares no {member}, got {:?}",
                summary.get(member)
            );
        }
        assert_eq!(
            summary["collaborationId"].as_str(),
            Some(collaboration_id.as_str()),
            "case {id:?}: expected collaborationId {collaboration_id}, got {:?}",
            summary["collaborationId"]
        );
        assert_eq!(
            summary["creatorAccountId"].as_str(),
            Some(account_id()),
            "case {id:?}: expected the account holding the membership as creatorAccountId, got \
             {:?}",
            summary["creatorAccountId"]
        );
    }
}

/// RULE: the listing follows the stored state — every create, every update applied through
/// the membership, and every delete.
#[tokio::test]
async fn the_collaboration_listing_follows_every_create_update_and_delete() {
    let emulator = Emulator::new();

    // Rows: both orders of creating the two budget types, so the reported order is the
    // order the creates happened in rather than a fixed order of the catalog.
    let orders: [[&str; 2]; 2] = [
        [ALL_PRIVACY_BUDGET_TYPES[0], ALL_PRIVACY_BUDGET_TYPES[1]],
        [ALL_PRIVACY_BUDGET_TYPES[1], ALL_PRIVACY_BUDGET_TYPES[0]],
    ];
    for (row, order) in orders.into_iter().enumerate() {
        let (collaboration_id, membership_id, membership_arn) =
            membership_in_new_collaboration(&emulator, &format!("cpbt-follows-{row}")).await;

        let seen = listed_ids(&emulator, &collaboration_id, None).await;
        assert!(
            seen.is_empty(),
            "case {order:?}: before any create the listing must be empty, got {seen:?}"
        );

        let mut expected: Vec<String> = Vec::new();
        for budget_type in order {
            let (status, body) = create_template(
                &emulator,
                &membership_id,
                template_body(budget_type, &membership_arn),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {order:?}/{budget_type:?}: create failed with {status}: {body}"
            );
            expected.push(
                body["privacyBudgetTemplate"]["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {order:?}: no template id in {body}"))
                    .to_string(),
            );
            let seen = listed_ids(&emulator, &collaboration_id, None).await;
            assert_eq!(
                seen, expected,
                "case {order:?}/{budget_type:?}: the listing must report exactly the created \
                 templates"
            );
        }

        // An update applied through the membership is reported by the collaboration-scoped
        // summary: one record, not two copies.
        let updated_id = expected[0].clone();
        let budget_type = order[0];
        let (status, before) =
            list_collaboration_templates(&emulator, &collaboration_id, "").await;
        assert_eq!(status, 200, "case {order:?}: listing failed: {before}");
        let before_row = before["collaborationPrivacyBudgetTemplateSummaries"][0].clone();
        let create_time = before_row["createTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {order:?}: no createTime in {before_row}"));
        once_the_clock_has_left(create_time).await;

        let parameters = if budget_type == ALL_PRIVACY_BUDGET_TYPES[0] {
            json!({ "differentialPrivacy": { "epsilon": 20 } })
        } else {
            json!({
                "accessBudget": {
                    "budgetParameters": [{ "type": "CALENDAR_WEEK", "budget": 7 }]
                }
            })
        };
        let (status, body) = update_template(
            &emulator,
            &membership_id,
            &updated_id,
            json!({ "privacyBudgetType": budget_type, "parameters": parameters }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {order:?}: UpdatePrivacyBudgetTemplate failed with {status}: {body}"
        );

        let (status, after) = list_collaboration_templates(&emulator, &collaboration_id, "").await;
        assert_eq!(status, 200, "case {order:?}: listing failed: {after}");
        let after_row = after["collaborationPrivacyBudgetTemplateSummaries"][0].clone();
        let update_time = after_row["updateTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {order:?}: no updateTime in {after_row}"));
        assert!(
            update_time > create_time,
            "case {order:?}: expected the summary updateTime past the create instant \
             {create_time}, got {update_time}"
        );
        for member in [
            "id",
            "arn",
            "collaborationId",
            "collaborationArn",
            "creatorAccountId",
            "privacyBudgetType",
            "createTime",
        ] {
            assert_eq!(
                after_row[member], before_row[member],
                "case {order:?}: {member} must be left as created ({}), got {}",
                before_row[member], after_row[member]
            );
        }

        // A delete removes exactly its own row.
        while let Some(gone) = expected.first().cloned() {
            let (status, body) = emulator
                .call(
                    "DELETE",
                    &format!("/memberships/{membership_id}/privacybudgettemplates/{gone}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 204,
                "case {order:?}/{gone:?}: delete failed with {status}: {body}"
            );
            expected.remove(0);
            let seen = listed_ids(&emulator, &collaboration_id, None).await;
            assert_eq!(
                seen, expected,
                "case {order:?}/{gone:?}: a deleted template must leave the listing"
            );
        }
    }
}

/// RULE: input the state or the model cannot satisfy is refused with the modelled error for
/// that failure — a collaboration the caller is not a party to, a `maxResults` outside the
/// declared range, a `nextToken` the service never handed out.
#[tokio::test]
async fn the_collaboration_listing_refuses_input_the_state_or_the_model_cannot_satisfy() {
    let emulator = Emulator::new();
    let (collaboration_id, membership_id, membership_arn) =
        membership_in_new_collaboration(&emulator, "cpbt-list-refusals").await;
    let (status, body) = create_template(
        &emulator,
        &membership_id,
        template_body(ALL_PRIVACY_BUDGET_TYPES[0], &membership_arn),
    )
    .await;
    assert_eq!(status, 200, "setup: create failed with {status}: {body}");

    // A collaboration the store does not hold: the caller is not a party to it.
    let (status, refused) = list_collaboration_templates(&emulator, ABSENT_UUID, "").await;
    assert_eq!(
        status, 403,
        "case absent collaboration: expected 403, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "AccessDeniedException",
        "case absent collaboration: expected AccessDeniedException, got {refused}"
    );
    assert!(
        !error_message(&refused).is_empty(),
        "case absent collaboration: the refusal must carry a message, got {refused}"
    );

    // One past each published bound of `maxResults`.
    for max_results in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1] {
        let (status, refused) = list_collaboration_templates(
            &emulator,
            &collaboration_id,
            &format!("?maxResults={max_results}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case maxResults={max_results}: expected a 400 refusal, got {status} with {refused}"
        );
    }
    // And each bound itself is accepted.
    for max_results in [MAX_RESULTS_MIN, MAX_RESULTS_MAX] {
        let (status, body) = list_collaboration_templates(
            &emulator,
            &collaboration_id,
            &format!("?maxResults={max_results}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case maxResults={max_results}: a published bound must be accepted, got {status} \
             with {body}"
        );
    }

    // A token the service never handed out.
    for token in ["not-hex", "6e6f742d612d6b6e6f776e2d6964", ""] {
        let (status, refused) = list_collaboration_templates(
            &emulator,
            &collaboration_id,
            &format!("?nextToken={token}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case nextToken={token:?}: expected a 400 refusal, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case nextToken={token:?}: expected ValidationException, got {refused}"
        );
    }

    // The refused reads changed nothing: the collaboration still serves its one template.
    let seen = listed_ids(&emulator, &collaboration_id, None).await;
    assert_eq!(
        seen.len(),
        1,
        "the refused reads must leave the collaboration's one template in place, got {seen:?}"
    );
}
