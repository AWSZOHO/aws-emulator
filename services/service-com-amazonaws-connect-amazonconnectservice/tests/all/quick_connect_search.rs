// SPDX-License-Identifier: CC0-1.0

//! `SearchQuickConnects` over the quick connects one instance holds, driven over HTTP through
//! the same `MultiServiceRouter` the emulator serves with.
//!
//! The rule under test: a control-plane search reports the stored resources of the instance it
//! is scoped to that its criteria and its search filter admit — a leaf condition comparing one
//! documented field the way its comparison names, sub-conditions joined by AND or OR, and tag
//! conditions read as an OR of ANDs — in ascending identifier order, with
//! `ApproximateTotalCount` counting every match rather than the page.
//!
//! Each rule is asserted over a TABLE of inputs rather than one recorded call:
//!
//! * the three comparisons the model's enum declares, over the three fields its own note
//!   documents (`name`, `description`, `resourceID`), plus AND and OR nodes over them, a field
//!   the resource does not publish and criteria that match nothing;
//! * the tag filter in each of the three forms it takes — one condition, an AND list and an OR
//!   of AND lists — and a tag nothing carries;
//! * the page the search cuts, walked a page at a time to the end, with the count every page
//!   reports and a cursor this service never issued;
//! * a quick connect a delete dropped is gone from the search and from the read behind it,
//!   while the others stay;
//! * an instance label the service could never have minted, and one it does not hold.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::INVALID_NEXT_TOKEN_MESSAGE;

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// `CreateQuickConnect`: `PUT /quick-connects/{InstanceId}`.
async fn create(connect: &Connect, instance_id: &str, body: Value) -> Answer {
    connect
        .send_answer("PUT", &format!("/quick-connects/{instance_id}"), Some(body))
        .await
}

/// `SearchQuickConnects`: `POST /search-quick-connects`, with the whole request in the body.
async fn search(connect: &Connect, body: Value) -> Answer {
    connect
        .send_answer("POST", "/search-quick-connects", Some(body))
        .await
}

/// `DescribeQuickConnect`: `GET /quick-connects/{InstanceId}/{QuickConnectId}`.
async fn describe(connect: &Connect, instance_id: &str, quick_connect_id: &str) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/quick-connects/{instance_id}/{quick_connect_id}"),
            None,
        )
        .await
}

/// `DeleteQuickConnect`: `DELETE /quick-connects/{InstanceId}/{QuickConnectId}`.
async fn delete(connect: &Connect, instance_id: &str, quick_connect_id: &str) -> Answer {
    connect
        .send_answer(
            "DELETE",
            &format!("/quick-connects/{instance_id}/{quick_connect_id}"),
            None,
        )
        .await
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// A `CreateQuickConnect` body for an External (PHONE_NUMBER) destination. `tags` is sent only
/// where it carries an entry: the modelled `TagMap` admits no empty map
/// (`smithy_query(query="shape",shape="TagMap")` -> length min 1).
fn phone_destination(name: &str, number: &str, description: Option<&str>, tags: Value) -> Value {
    let mut body = json!({
        "Name": name,
        "QuickConnectConfig": {
            "QuickConnectType": "PHONE_NUMBER",
            "PhoneConfig": { "PhoneNumber": number },
        },
    });
    if tags.as_object().is_some_and(|tags| !tags.is_empty()) {
        body["Tags"] = tags;
    }
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    body
}

/// The fixture every table below searches: one instance holding four quick connects, each
/// differing in the fields a condition names and in the tags a filter names, with their
/// identifiers by name.
async fn instance_with_quick_connects(alias: &str) -> (Connect, String, BTreeMap<String, String>) {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let fixtures: [(&str, &str, Option<&str>, Value); 4] = [
        (
            "Transfer to Sales",
            "+12065550101",
            Some("the sales queue"),
            json!({ "team": "sales", "tier": "gold" }),
        ),
        (
            "Transfer to Support",
            "+12065550102",
            Some("the support queue"),
            json!({ "team": "support" }),
        ),
        ("Escalate to Sales", "+12065550103", None, json!({})),
        (
            "Night line",
            "+12065550104",
            Some("after hours"),
            json!({ "tier": "gold" }),
        ),
    ];
    let mut ids = BTreeMap::new();
    for (name, number, description, tags) in fixtures {
        let created = create(
            &connect,
            &instance_id,
            phone_destination(name, number, description, tags),
        )
        .await;
        assert_eq!(
            created.status,
            200,
            "CreateQuickConnect {name:?}: got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["QuickConnectId"]
            .as_str()
            .unwrap_or_else(|| panic!("a QuickConnectId for {name:?}, got {}", created.body))
            .to_string();
        ids.insert(name.to_string(), id);
    }
    (connect, instance_id, ids)
}

/// The names a search answered with, in the order it reported them.
fn names_of(answer: &Answer) -> Vec<String> {
    answer.body["QuickConnects"]
        .as_array()
        .unwrap_or_else(|| panic!("a QuickConnects list, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("a Name on every entry, got {entry}"))
                .to_string()
        })
        .collect()
}

/// A search that has to be served, with the matched names sorted so a row states a SET.
async fn matched_names(connect: &Connect, case: &str, body: Value) -> (Vec<String>, i64) {
    let answer = search(connect, body).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200, got {} {}",
        answer.status,
        message_of(&answer)
    );
    let mut names = names_of(&answer);
    names.sort();
    let count = answer.body["ApproximateTotalCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: an ApproximateTotalCount, got {}", answer.body));
    (names, count)
}

/// The names a row expects, as the sorted set `matched_names` hands back.
fn want(names: &[&str]) -> Vec<String> {
    let mut want: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    want.sort();
    want
}

/// A leaf criteria node on `field`, comparing `value` the way `comparison` names.
fn on(field: &str, value: &str, comparison: &str) -> Value {
    json!({
        "StringCondition": {
            "FieldName": field,
            "Value": value,
            "ComparisonType": comparison,
        }
    })
}

/// RULE: the criteria admit the stored quick connects whose named field relates to the value
/// the way the comparison names, with AND and OR nodes joining those conditions, and the
/// answer counts every match.
///
/// The rows cross the three comparisons with the three fields the model documents, the two
/// ways conditions are joined, a field no quick connect publishes, and criteria nothing
/// matches — the recorded case (one name, one comparison) being one row of them.
#[tokio::test]
async fn the_criteria_admit_the_quick_connects_their_conditions_name() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcsearch").await;
    let sales_id = ids["Transfer to Sales"].clone();
    let cases: [(&str, Value, Vec<String>); 11] = [
        (
            "no criteria at all",
            Value::Null,
            want(&[
                "Transfer to Sales",
                "Transfer to Support",
                "Escalate to Sales",
                "Night line",
            ]),
        ),
        (
            "an exact name",
            on("name", "Transfer to Sales", "EXACT"),
            want(&["Transfer to Sales"]),
        ),
        (
            "an exact name that is only a prefix",
            on("name", "Transfer", "EXACT"),
            want(&[]),
        ),
        (
            "a name prefix",
            on("name", "Transfer", "STARTS_WITH"),
            want(&["Transfer to Sales", "Transfer to Support"]),
        ),
        (
            "a name fragment",
            on("name", "to Sales", "CONTAINS"),
            want(&["Transfer to Sales", "Escalate to Sales"]),
        ),
        (
            "a description fragment",
            on("description", "queue", "CONTAINS"),
            want(&["Transfer to Sales", "Transfer to Support"]),
        ),
        (
            "the resource identifier",
            on("resourceID", &sales_id, "EXACT"),
            want(&["Transfer to Sales"]),
        ),
        (
            "an AND of a name and a description",
            json!({
                "AndConditions": [
                    on("name", "Sales", "CONTAINS"),
                    on("description", "queue", "CONTAINS"),
                ]
            }),
            want(&["Transfer to Sales"]),
        ),
        (
            "an OR of two names",
            json!({
                "OrConditions": [
                    on("name", "Night line", "EXACT"),
                    on("name", "Escalate", "STARTS_WITH"),
                ]
            }),
            want(&["Night line", "Escalate to Sales"]),
        ),
        (
            "a field no quick connect publishes",
            on("arn", "transfer-destination", "CONTAINS"),
            want(&[]),
        ),
        (
            "a name nothing carries",
            on("name", "Marketing", "CONTAINS"),
            want(&[]),
        ),
    ];
    for (case, criteria, expected) in cases {
        let mut body = json!({ "InstanceId": instance_id });
        if !criteria.is_null() {
            body["SearchCriteria"] = criteria;
        }
        let (actual, count) = matched_names(&connect, case, body).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        let expected_count = i64::try_from(expected.len()).expect("a small count");
        assert_eq!(
            count, expected_count,
            "case {case:?}: expected ApproximateTotalCount {expected_count}, got {count}"
        );
    }
}

/// RULE: the search filter's tag conditions admit the quick connects whose tags satisfy them,
/// its OR-of-AND input being satisfied by any one inner list, and they narrow the same answer
/// the criteria do.
#[tokio::test]
async fn the_search_filter_narrows_by_the_tags_a_quick_connect_carries() {
    let (connect, instance_id, _) = instance_with_quick_connects("qctags").await;
    let condition = |key: &str, value: &str| json!({ "TagKey": key, "TagValue": value });
    let cases: [(&str, Value, Value, Vec<String>); 6] = [
        (
            "one tag condition",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("team", "sales") } }),
            want(&["Transfer to Sales"]),
        ),
        (
            "a tag two of them carry",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("tier", "gold") } }),
            want(&["Transfer to Sales", "Night line"]),
        ),
        (
            "an AND of two tags",
            Value::Null,
            json!({
                "TagFilter": {
                    "AndConditions": [condition("team", "sales"), condition("tier", "gold")]
                }
            }),
            want(&["Transfer to Sales"]),
        ),
        (
            "an OR of two AND lists",
            Value::Null,
            json!({
                "TagFilter": {
                    "OrConditions": [
                        [condition("team", "support")],
                        [condition("tier", "gold")],
                    ]
                }
            }),
            want(&["Transfer to Support", "Transfer to Sales", "Night line"]),
        ),
        (
            "a tag nothing carries",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("team", "marketing") } }),
            want(&[]),
        ),
        (
            "a tag beside a name fragment",
            on("name", "Transfer", "STARTS_WITH"),
            json!({ "TagFilter": { "TagCondition": condition("tier", "gold") } }),
            want(&["Transfer to Sales"]),
        ),
    ];
    for (case, criteria, filter, expected) in cases {
        let mut body = json!({ "InstanceId": instance_id, "SearchFilter": filter });
        if !criteria.is_null() {
            body["SearchCriteria"] = criteria;
        }
        let (actual, count) = matched_names(&connect, case, body).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        let expected_count = i64::try_from(expected.len()).expect("a small count");
        assert_eq!(
            count, expected_count,
            "case {case:?}: expected ApproximateTotalCount {expected_count}, got {count}"
        );
    }
}

/// RULE: the page a search answers with carries at most the results the request asked for and
/// a token for what remains, every page counting all the matches; the last page carries no
/// token, and a token this service never issued is refused rather than read as the start of
/// the scan.
#[tokio::test]
async fn the_search_pages_over_its_matches() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcpages").await;
    let held: Vec<String> = {
        let mut sorted: Vec<String> = ids.values().cloned().collect();
        sorted.sort();
        sorted
    };

    for page_size in [1_i64, 2, 4, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({ "InstanceId": instance_id, "MaxResults": page_size });
            if let Some(cursor) = token.as_deref() {
                body["NextToken"] = json!(cursor);
            }
            let answer = search(&connect, body).await;
            assert_eq!(
                answer.status,
                200,
                "case page size {page_size}: expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            let page = answer.body["QuickConnects"]
                .as_array()
                .unwrap_or_else(|| panic!("a QuickConnects list, got {}", answer.body))
                .len();
            assert!(
                i64::try_from(page).expect("a small page") <= page_size,
                "case page size {page_size}: a page carries at most {page_size} results, got \
                 {page}"
            );
            assert_eq!(
                answer.body["ApproximateTotalCount"].as_i64(),
                Some(i64::try_from(held.len()).expect("a small count")),
                "case page size {page_size}: every page counts all the matches, got {}",
                answer.body
            );
            walked.extend(
                answer.body["QuickConnects"]
                    .as_array()
                    .expect("a QuickConnects list")
                    .iter()
                    .map(|entry| {
                        entry["QuickConnectId"]
                            .as_str()
                            .unwrap_or_else(|| panic!("a QuickConnectId, got {entry}"))
                            .to_string()
                    }),
            );
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case page size {page_size}: the walk must end, got {pages} pages"
            );
            match answer.body["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, held,
            "case page size {page_size}: expected every quick connect once in identifier order, \
             got {walked:?}"
        );
    }

    // A cursor this service never issued names no position in the scan, in the one sentence
    // every paginated operation of this service states for one (`tests/all/
    // unissued_page_token_refusal.rs` pins that sentence across them).
    let refused = search(
        &connect,
        json!({ "InstanceId": instance_id, "NextToken": "not-a-cursor" }),
    )
    .await;
    assert_eq!(
        refused.status,
        400,
        "an unissued cursor is refused, got {} {}",
        refused.status,
        message_of(&refused)
    );
    assert_eq!(
        refused.error_code, "InvalidParameterException",
        "an unissued cursor is the modelled InvalidParameterException, got {}",
        refused.error_code
    );
    let actual = message_of(&refused);
    assert_eq!(
        actual, INVALID_NEXT_TOKEN_MESSAGE,
        "an unissued cursor states this service's one sentence for a page token, got {actual:?}"
    );
}

/// RULE: the search reports the stored records, so a quick connect a delete dropped leaves it
/// while the others stay — and the read behind it refuses that identifier.
#[tokio::test]
async fn a_deleted_quick_connect_leaves_the_search() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcdeleted").await;
    let dropped = ids["Transfer to Sales"].clone();

    let (before, count_before) = matched_names(
        &connect,
        "before the delete",
        json!({ "InstanceId": instance_id }),
    )
    .await;
    assert!(
        before.contains(&"Transfer to Sales".to_string()) && count_before == 4,
        "before the delete: expected all four quick connects, got {before:?} counted \
         {count_before}"
    );

    let deleted = delete(&connect, &instance_id, &dropped).await;
    assert_eq!(
        deleted.status,
        200,
        "DeleteQuickConnect: got {} {}",
        deleted.status,
        message_of(&deleted)
    );

    let (after, count_after) = matched_names(
        &connect,
        "after the delete",
        json!({ "InstanceId": instance_id }),
    )
    .await;
    assert_eq!(
        after,
        want(&["Transfer to Support", "Escalate to Sales", "Night line"]),
        "after the delete: expected the three that remain, got {after:?}"
    );
    assert_eq!(
        count_after, 3,
        "after the delete: expected ApproximateTotalCount 3, got {count_after}"
    );

    // The same record is gone from the read behind the search, in this plane's one sentence.
    let read = describe(&connect, &instance_id, &dropped).await;
    assert_eq!(
        read.status,
        404,
        "DescribeQuickConnect of the deleted record: expected HTTP 404, got {} {}",
        read.status,
        message_of(&read)
    );
    assert_eq!(
        message_of(&read),
        RESOURCE_NOT_FOUND,
        "DescribeQuickConnect of the deleted record: expected {RESOURCE_NOT_FOUND:?}, got {}",
        message_of(&read)
    );
    // A name the delete freed is searchable again once it is created anew.
    let remade = create(
        &connect,
        &instance_id,
        phone_destination("Transfer to Sales", "+12065550105", None, json!({})),
    )
    .await;
    assert_eq!(
        remade.status,
        200,
        "the freed name is creatable again: got {} {}",
        remade.status,
        message_of(&remade)
    );
    let (remade_names, _) = matched_names(
        &connect,
        "the remade record",
        json!({
            "InstanceId": instance_id,
            "SearchCriteria": on("name", "Transfer to Sales", "EXACT"),
        }),
    )
    .await;
    assert_eq!(
        remade_names,
        want(&["Transfer to Sales"]),
        "the remade record is searchable, got {remade_names:?}"
    );
}

/// RULE: the instance a search is scoped to is resolved before anything is reported — a label
/// the service could never have minted is the bad parameter it is, and one this account does
/// not hold is this plane's not-found sentence, never an empty page.
#[tokio::test]
async fn the_instance_a_search_names_is_resolved_first() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("qcscope")).await;
    let cases: [(&str, &str, u16, &str, &str); 5] = [
        (
            "an instance this account holds",
            &instance_id,
            200,
            "",
            "",
        ),
        (
            "an identifier of the minted form that names nothing",
            ABSENT_ID,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "a label of no form this service mints",
            "not-an-instance",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an instance ARN",
            "arn:aws:connect:us-east-1:000000000000:instance/11111111-2222-3333-4444-555555555555",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an identifier one group short of the minted form",
            "11111111-2222-3333-4444",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
    ];
    for (case, label, status, error_code, message) in cases {
        let answer = search(&connect, json!({ "InstanceId": label })).await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        if status == 200 {
            assert_eq!(
                names_of(&answer),
                Vec::<String>::new(),
                "case {case:?}: an instance holding no quick connect reports an empty page, got \
                 {}",
                answer.body
            );
            assert_eq!(
                answer.body["ApproximateTotalCount"].as_i64(),
                Some(0),
                "case {case:?}: expected ApproximateTotalCount 0, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the modelled {error_code}, got {}",
            answer.error_code
        );
        let actual = message_of(&answer);
        assert_eq!(
            actual, message,
            "case {case:?}: expected message {message:?}, got {actual:?}"
        );
    }
}
