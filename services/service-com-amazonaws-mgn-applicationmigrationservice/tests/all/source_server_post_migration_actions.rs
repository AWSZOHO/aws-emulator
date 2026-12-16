// SPDX-License-Identifier: CC0-1.0

//! mgn source server post-migration custom actions, end to end over HTTP:
//! `PutSourceServerAction` and `ListSourceServerActions`.
//!
//! The rules under test:
//!
//! * A write stores one action on the source server the request names and answers the
//!   action the store now holds: every member the request supplied comes back unchanged,
//!   and a member it omitted stays absent — the answer carries no value nobody wrote. A
//!   later listing reports exactly that action.
//! * Within one source server the `actionID` identifies the action, so a second write
//!   under the same id replaces that action rather than adding a second one under it.
//! * An action belongs to the source server it was written on, so one server's listing
//!   never reports another's actions; a listing reports them in the order they run
//!   (ascending `order`) and pages them without repeating or dropping one.
//! * A `sourceServerID` the account holds no record of — including one another account
//!   holds — is the modelled `ResourceNotFoundException` on both operations, and it
//!   stores nothing; an account this service is not initialized for is the modelled
//!   `UninitializedAccountException`.
//!
//! Nothing in this service registers a source server (in AWS the replication agent does,
//! and that protocol is not part of this API), so the servers are seeded straight into
//! the store, exactly as `launch_configuration_defaults.rs` does.
//!
//! The harness (`Mgn`, `error_code`, the region and account constants) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Map, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::ops::types::{
    ACTION_CATEGORY_VALUES, SSM_PARAMETER_STORE_PARAMETER_TYPE_VALUES,
};
use service_com_amazonaws_mgn_applicationmigrationservice::state::{
    source_server_arn, SourceServer,
};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};

/// The model's `ActionCategory` values, in model order: the generated catalog rendered
/// from the enumeration shape itself, so a model that declares a further value widens the
/// cases below rather than leaving it untested.
const CATEGORIES: &[&str] = ACTION_CATEGORY_VALUES;

/// The model's `SsmParameterStoreParameterType` values, likewise.
const PARAMETER_TYPES: &[&str] = SSM_PARAMETER_STORE_PARAMETER_TYPE_VALUES;

/// How this service names the source server kind in a not-found refusal — in
/// `resourceType` and in the sentence alike: the API spells this kind out in words
/// wherever it talks about the resource (`smithy_query(query="doc",
/// shape="DeleteSourceServer")`: "Deletes a single source server by ID").
const SOURCE_SERVER_KIND: &str = "Source server";

/// A `sourceServerID` of the shape the model requires: `^s-[0-9a-zA-Z]{17}$`, length
/// 19..19 — so every id seeded here is one the service could have minted.
pub(crate) fn server_id(ordinal: usize) -> String {
    format!("s-{ordinal:017}")
}

/// Seed `count` source servers of `account` into the store, answering their ids.
pub(crate) fn seed_source_servers(mgn: &Mgn, account: &str, count: usize) -> Vec<String> {
    let store = mgn.store();
    let mut state = store.lock();
    (0..count)
        .map(|ordinal| {
            let source_server_id = server_id(ordinal);
            let arn = source_server_arn(REGION, &source_server_id);
            let stored = state.insert_source_server(SourceServer {
                source_server_id: source_server_id.clone(),
                arn,
                account_id: account.to_string(),
                ..SourceServer::default()
            });
            assert!(stored, "seeding source server {ordinal} must store it");
            source_server_id
        })
        .collect()
}

/// An initialized emulator holding one seeded source server of the served account,
/// answering that server's id.
async fn prepared() -> (Mgn, String) {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let servers = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1);
    let server = servers
        .into_iter()
        .next()
        .expect("one source server was seeded");
    (mgn, server)
}

/// The members of one action document, as a request carries them and as the answer must
/// report them back.
struct Case {
    case: &'static str,
    document: Value,
}

/// The class a `PutSourceServerAction` request spans: the required members alone and
/// every optional member set; both published ends of the `order` range (1001..10000) and
/// a value between them; both boolean members true and false; each `documentVersion`
/// form the modelled pattern `^(\$DEFAULT|\$LATEST|[0-9]+)$` allows; the lower end of the
/// `timeoutSeconds` range (1..) and a value far above it; both ends of the `actionID`
/// length (1..64); an absent, an empty and a filled `description`; and the parameter maps
/// absent, empty and holding several entries whose lists hold one and several parameters.
///
/// The bounds and value lists are the model's
/// (`smithy_query(query="operation",operation="PutSourceServerAction")`: `ActionID` length
/// 1..64, `OrderType` range 1001..10000, `StrictlyPositiveInteger` range 1..,
/// `DocumentVersion` pattern `^(\$DEFAULT|\$LATEST|[0-9]+)$`, `SsmDocumentParameters` and
/// `SsmDocumentExternalParameters` length 0..20).
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "required members only, lowest order",
            document: json!({
                "actionID": "a",
                "actionName": "validate connectivity",
                "documentIdentifier": "AWSMigration-ValidateNetworkConnectivity",
                "order": 1001,
            }),
        },
        Case {
            case: "every member set, highest order, default document version",
            document: json!({
                "actionID": "install-agent-1",
                "actionName": "install the agent",
                "documentIdentifier": "AWSMigration-InstallAgent",
                "order": 10000,
                "documentVersion": "$DEFAULT",
                "active": true,
                "timeoutSeconds": 3600,
                "mustSucceedForCutover": true,
                "category": CATEGORIES[0],
                "description": "installs the agent before cutover",
                "parameters": {
                    "LogGroup": [{"parameterType": PARAMETER_TYPES[0], "parameterName": "mgn-log-group"}],
                    "Secrets": [
                        {"parameterType": PARAMETER_TYPES[0], "parameterName": "first.secret"},
                        {"parameterType": PARAMETER_TYPES[PARAMETER_TYPES.len() - 1], "parameterName": "second_secret-2"},
                    ],
                },
                "externalParameters": {
                    "InstanceId": {"dynamicPath": "launchedInstance.ec2InstanceID"},
                },
            }),
        },
        Case {
            case: "both flags false, numeric document version, shortest timeout",
            document: json!({
                "actionID": "cleanup",
                "actionName": "clean up",
                "documentIdentifier": "AWSMigration-Cleanup",
                "order": 5000,
                "documentVersion": "7",
                "active": false,
                "timeoutSeconds": 1,
                "mustSucceedForCutover": false,
                "category": CATEGORIES[CATEGORIES.len() - 1],
                "description": "",
            }),
        },
        Case {
            case: "latest document version, empty parameter maps, longest action id",
            document: json!({
                "actionID": "l".repeat(64),
                "actionName": "l",
                "documentIdentifier": "",
                "order": 2500,
                "documentVersion": "$LATEST",
                "parameters": {},
                "externalParameters": {},
            }),
        },
    ]
}

/// A request for `document` on `server`: the action's own members plus the source server
/// the write addresses.
fn request(server: &str, document: &Value) -> Value {
    let mut members: Map<String, Value> = document
        .as_object()
        .expect("an action document is a JSON object")
        .clone();
    members.insert("sourceServerID".to_string(), json!(server));
    Value::Object(members)
}

/// The listed action carrying `action_id`, or `Value::Null` when the page holds none.
fn listed(page: &Value, action_id: &str) -> Value {
    page["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .find(|item| item["actionID"] == json!(action_id))
                .cloned()
                .unwrap_or(Value::Null)
        })
        .unwrap_or(Value::Null)
}

/// `PutSourceServerAction` stores what the request supplied and answers it back, and a
/// later `ListSourceServerActions` reports exactly the same document — so no member is
/// invented for one the request omitted and none the request set is dropped.
#[tokio::test]
async fn a_written_action_is_answered_and_listed_exactly_as_it_was_written() {
    let (mgn, server) = prepared().await;

    for Case { case, document } in cases() {
        let (status, body) = mgn
            .call("PutSourceServerAction", &request(&server, &document))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutSourceServerAction expected 200, got {status} with {body:?}"
        );
        assert_eq!(
            body, document,
            "case {case:?}: the write answers the action it stored, got {body:?}"
        );

        let (status, page) = mgn
            .call(
                "ListSourceServerActions",
                &json!({"sourceServerID": server}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListSourceServerActions expected 200, got {status} with {page:?}"
        );
        let action_id = document["actionID"].as_str().expect("the case names an id");
        assert_eq!(
            listed(&page, action_id),
            document,
            "case {case:?}: the listing reports the stored action, got {page:?}"
        );
    }
}

/// Every `ActionCategory` the model declares round-trips: one action per value, each
/// reported back under its own id.
#[tokio::test]
async fn every_modelled_action_category_round_trips() {
    let (mgn, server) = prepared().await;

    for (ordinal, category) in CATEGORIES.iter().enumerate() {
        let document = json!({
            "actionID": format!("category-{ordinal}"),
            "actionName": format!("action {ordinal}"),
            "documentIdentifier": "AWSMigration-Document",
            "order": 1001 + ordinal as i64,
            "category": category,
        });
        let (status, body) = mgn
            .call("PutSourceServerAction", &request(&server, &document))
            .await;
        assert_eq!(
            status, 200,
            "case {category:?}: PutSourceServerAction expected 200, got {status} with {body:?}"
        );
        assert_eq!(
            body["category"],
            json!(category),
            "case {category:?}: the stored category is reported back, got {body:?}"
        );
    }

    let (_, page) = mgn
        .call(
            "ListSourceServerActions",
            &json!({"sourceServerID": server, "maxResults": 100}),
        )
        .await;
    for (ordinal, category) in CATEGORIES.iter().enumerate() {
        let action_id = format!("category-{ordinal}");
        let item = listed(&page, &action_id);
        assert_eq!(
            item["category"],
            json!(category),
            "case {category:?}: the listing reports the action's category, got {item:?}"
        );
    }
}

/// Within one source server the `actionID` identifies the action: a second write under
/// the same id replaces that action whole — a member the second write omits is cleared
/// rather than kept — and the server still holds exactly one action under it.
#[tokio::test]
async fn a_second_write_under_one_action_id_replaces_that_action() {
    let (mgn, server) = prepared().await;

    let first = json!({
        "actionID": "redeploy",
        "actionName": "first name",
        "documentIdentifier": "AWSMigration-First",
        "order": 1001,
        "active": true,
        "timeoutSeconds": 60,
        "description": "the first write",
    });
    let second = json!({
        "actionID": "redeploy",
        "actionName": "second name",
        "documentIdentifier": "AWSMigration-Second",
        "order": 9999,
    });

    for (case, document) in [("first write", &first), ("second write", &second)] {
        let (status, body) = mgn
            .call("PutSourceServerAction", &request(&server, document))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutSourceServerAction expected 200, got {status} with {body:?}"
        );
        assert_eq!(
            &body, document,
            "case {case:?}: the write answers the action it stored, got {body:?}"
        );
    }

    let (_, page) = mgn
        .call(
            "ListSourceServerActions",
            &json!({"sourceServerID": server}),
        )
        .await;
    let items = page["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "one action id holds one action however often it is written, got {page:?}"
    );
    assert_eq!(
        items[0], second,
        "the listing reports the action the second write left, got {page:?}"
    );
}

/// A listing reports the actions in the order they run, pages them without repeating or
/// dropping one, and selects only the ids the `actionIDs` filter names.
#[tokio::test]
async fn actions_are_listed_in_run_order_paged_and_filtered() {
    let (mgn, server) = prepared().await;

    // Written in an order unrelated to the `order` each action runs at, so the reported
    // sequence cannot be the write sequence by accident.
    let written: &[(&str, i64)] = &[
        ("third", 3000),
        ("first", 1001),
        ("fourth", 10000),
        ("second", 1002),
    ];
    for (action_id, order) in written {
        let document = json!({
            "actionID": action_id,
            "actionName": format!("action {action_id}"),
            "documentIdentifier": "AWSMigration-Document",
            "order": order,
        });
        let (status, body) = mgn
            .call("PutSourceServerAction", &request(&server, &document))
            .await;
        assert_eq!(
            status, 200,
            "case {action_id:?}: PutSourceServerAction expected 200, got {status} with {body:?}"
        );
    }
    let in_run_order = ["first", "second", "third", "fourth"];

    let (_, page) = mgn
        .call(
            "ListSourceServerActions",
            &json!({"sourceServerID": server}),
        )
        .await;
    let reported: Vec<String> = ids_of(&page);
    assert_eq!(
        reported, in_run_order,
        "the listing reports the actions in ascending order, got {page:?}"
    );
    assert!(
        page["nextToken"].is_null(),
        "a page holding every action carries no token, got {page:?}"
    );

    // One action per page: following the tokens must yield every action exactly once, in
    // the same order.
    for page_size in [1, 2, 3] {
        let mut seen: Vec<String> = Vec::new();
        let mut token = Value::Null;
        loop {
            let mut body = json!({"sourceServerID": server, "maxResults": page_size});
            if let Some(token) = token.as_str() {
                body["nextToken"] = json!(token);
            }
            let (status, page) = mgn.call("ListSourceServerActions", &body).await;
            assert_eq!(
                status, 200,
                "case maxResults {page_size}: expected 200, got {status} with {page:?}"
            );
            let ids = ids_of(&page);
            assert!(
                ids.len() <= page_size,
                "case maxResults {page_size}: a page holds at most that many, got {page:?}"
            );
            seen.extend(ids);
            token = page["nextToken"].clone();
            if token.is_null() {
                break;
            }
            assert!(
                seen.len() <= in_run_order.len(),
                "case maxResults {page_size}: paging must terminate, got {seen:?}"
            );
        }
        assert_eq!(
            seen, in_run_order,
            "case maxResults {page_size}: following the tokens reports every action once, \
             got {seen:?}"
        );
    }

    // The filter selects by id; an empty list selects everything.
    for (case, filter, expected) in [
        ("one id", json!({"actionIDs": ["second"]}), vec!["second"]),
        (
            "two ids, given in the reverse of run order",
            json!({"actionIDs": ["fourth", "first"]}),
            vec!["first", "fourth"],
        ),
        (
            "an id no action carries",
            json!({"actionIDs": ["absent"]}),
            vec![],
        ),
        (
            "an empty id list",
            json!({"actionIDs": []}),
            in_run_order.to_vec(),
        ),
    ] {
        let (status, page) = mgn
            .call(
                "ListSourceServerActions",
                &json!({"sourceServerID": server, "filters": filter}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListSourceServerActions expected 200, got {status} with {page:?}"
        );
        assert_eq!(
            ids_of(&page),
            expected,
            "case {case:?}: the filter selects those actions, got {page:?}"
        );
    }
}

/// The `actionID`s of a page, in the order it reports them.
pub(crate) fn ids_of(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item["actionID"]
                        .as_str()
                        .unwrap_or("<absent>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An action belongs to the source server it was written on: another server of the same
/// account reports its own actions and none of the first server's.
#[tokio::test]
async fn an_action_belongs_to_the_source_server_it_was_written_on() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let servers = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 2);

    for (ordinal, server) in servers.iter().enumerate() {
        let document = json!({
            "actionID": format!("action-of-{ordinal}"),
            "actionName": format!("action of {ordinal}"),
            "documentIdentifier": "AWSMigration-Document",
            "order": 1001,
        });
        let (status, body) = mgn
            .call("PutSourceServerAction", &request(server, &document))
            .await;
        assert_eq!(
            status, 200,
            "case {server:?}: PutSourceServerAction expected 200, got {status} with {body:?}"
        );
    }

    for (ordinal, server) in servers.iter().enumerate() {
        let (_, page) = mgn
            .call(
                "ListSourceServerActions",
                &json!({"sourceServerID": server}),
            )
            .await;
        assert_eq!(
            ids_of(&page),
            vec![format!("action-of-{ordinal}")],
            "case {server:?}: a server reports only its own actions, got {page:?}"
        );
    }
}

/// A `sourceServerID` the account holds no record of is refused as the modelled
/// `ResourceNotFoundException` on both operations — including an id ANOTHER account's
/// server holds — and the refused write stores nothing.
#[tokio::test]
async fn an_unheld_source_server_is_refused_and_stores_nothing() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    // One server of another account: an id that resolves to a record this account cannot
    // see, which is a different condition from an id nothing was registered under.
    let unowned = seed_source_servers(&mgn, OTHER_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");
    let unknown = "s-zzzzzzzzzzzzzzzzz".to_string();

    for (case, server) in [
        ("a server of another account", &unowned),
        ("an id nothing registered", &unknown),
    ] {
        for (operation, body) in [
            (
                "PutSourceServerAction",
                json!({
                    "sourceServerID": server,
                    "actionID": "a1",
                    "actionName": "validate",
                    "documentIdentifier": "AWSMigration-Document",
                    "order": 1001,
                }),
            ),
            (
                "ListSourceServerActions",
                json!({"sourceServerID": server}),
            ),
        ] {
            let (status, error_type, answer) =
                mgn.call_reporting_error_type(operation, &body).await;
            assert_eq!(
                (status, error_code(&answer)),
                (404, "ResourceNotFoundException"),
                "case {case:?} on {operation}: expected 404 ResourceNotFoundException, got \
                 {status} with {answer:?}"
            );
            assert_eq!(
                error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?} on {operation}: expected the x-amzn-errortype header to name \
                 the error shape, got {error_type:?}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(format!("{SOURCE_SERVER_KIND} with Id: '{server}' was not found").as_str()),
                "case {case:?} on {operation}: the refusal names the kind and the requested \
                 id, got {answer:?}"
            );
            assert_eq!(
                answer["resourceId"].as_str(),
                Some(server.as_str()),
                "case {case:?} on {operation}: the refusal reports the requested id, got \
                 {answer:?}"
            );
            assert_eq!(
                answer["resourceType"].as_str(),
                Some(SOURCE_SERVER_KIND),
                "case {case:?} on {operation}: the refusal names the resource kind, got \
                 {answer:?}"
            );
        }
    }

    // The refused writes left the other account's server with no action at all: a
    // refusal is not a write under another key.
    mgn.store()
        .lock()
        .initialized_accounts
        .insert(OTHER_ACCOUNT);
    let (status, page) = mgn
        .call(
            "ListSourceServerActions",
            &json!({"sourceServerID": unowned, "accountID": OTHER_ACCOUNT}),
        )
        .await;
    assert_eq!(
        status, 200,
        "the owning account lists its own server, got {status} with {page:?}"
    );
    assert_eq!(
        ids_of(&page),
        Vec::<String>::new(),
        "a refused write stores nothing, got {page:?}"
    );
}

/// Both operations refuse an account this service is not initialized for, ahead of
/// looking any source server up.
#[tokio::test]
async fn an_uninitialized_account_is_refused_on_both_operations() {
    let (mgn, server) = prepared().await;
    mgn.withdraw_initialization();

    for (operation, body) in [
        (
            "PutSourceServerAction",
            json!({
                "sourceServerID": server,
                "actionID": "a1",
                "actionName": "validate",
                "documentIdentifier": "AWSMigration-Document",
                "order": 1001,
            }),
        ),
        (
            "ListSourceServerActions",
            json!({"sourceServerID": server}),
        ),
    ] {
        let (status, answer) = mgn.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, "UninitializedAccountException"),
            "case {operation}: expected 400 UninitializedAccountException, got {status} with \
             {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some("Account not initialized"),
            "case {operation}: the refusal carries the service's sentence, got {answer:?}"
        );
    }
}

/// A `nextToken` this service never issued is refused rather than served as some page.
#[tokio::test]
async fn an_unissued_pagination_token_is_refused() {
    let (mgn, server) = prepared().await;

    for case in [
        "not-a-token",
        "mgn-source-server-actions-absent",
        "mgn-applications-a",
    ] {
        let (status, answer) = mgn
            .call(
                "ListSourceServerActions",
                &json!({"sourceServerID": server, "nextToken": case}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {answer:?}"
        );
    }
}
