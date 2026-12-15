// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION whose `TransactItems` list is past the 100-action cap is refused
//! with, driven end to end.
//!
//! RULE under test: a COLLECTION member past the `@length` MAXIMUM the model declares for it
//! is refused 400 `ValidationException` whose message is the constraint envelope over ONE
//! clause that QUOTES THE REJECTED COLLECTION — in the object form this service's request
//! validator renders a structure in, every value of it taken from the request as the request
//! sent it — names the member by the lowerCamel path that validator builds (`transactItems`)
//! and states the bound that was broken. A member the request left out is quoted as the unset
//! field it is, and nothing the emulator computed about the request reaches the clause: not
//! the element count, not a summary of the collection.
//!
//! Both transaction operations declare that bound on the same member
//! (`smithy_query(query="operation", operation="TransactGetItems,TransactWriteItems")`:
//! `TransactItems` is `@required`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItemList")` and `TransactWriteItemList` are both
//! `@length{min:1,max:100}`), so both state the same member and the same bound, each over the
//! frames its own actions come in (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItem,TransactWriteItem,Get,Put,Delete,Update,ConditionCheck")`
//! gives every frame's members and their order). The sibling members whose refusals carry the
//! same quoting form are the PartiQL transaction's statement list
//! (`tests/all/partiql_transaction_statement_cap.rs`) and the batched write's request map. The
//! EMPTY list is the OTHER end of this bound and keeps the clause that echoes no value
//! (`tests/all/collection_cap_constraint_reports.rs` pins both ends).
//!
//! The rows differ along what the rule generalises over: the operation (the transactional
//! read and the transactional write), the ACTION its elements state (`Get`, `Put`, `Delete`,
//! `Update`, `ConditionCheck`, and a list mixing two of them), how far past the bound the
//! list went (one past it and half again as many), how many tables the actions name, and what
//! the items carry (a bare key, attributes of several datatypes). The bound itself is driven
//! AT the bound, where the call is served, and one past it.
//!
//! Every call goes over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
// The attribute-value frame itself is the PartiQL cap suite's to state — that file holds the one
// hand-written copy of it the suites keep apart from the crate's own renderer — so this suite
// borrows it rather than keeping a second copy that could drift.
use crate::partiql_transaction_statement_cap::coral_value;
use crate::table_items::create_active_table;

/// The tables the rows address, each keyed on one string attribute.
const TABLE: &str = "TransactCap";

/// The second table, so a list naming two tables is quoted with both.
const OTHER: &str = "TransactCapOther";

/// That key attribute.
const KEY: &str = "pk";

/// The cap both transactional lists declare.
const CAP: usize = 100;

/// The member path a refusal of those lists names, as the request validator builds one.
const MEMBER_PATH: &str = "transactItems";

/// The most of a quoted collection one clause carries, which is where the rendering stops.
/// Read from the crate so the suite and the bound it asserts cannot drift apart.
const RENDER_CEILING: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_RENDERED_VALUE_BYTES;

/// How the rendering writes a member the request left unset.
const UNSET: &str = "null";

/// The field the service's own request objects carry that this model does not declare, so no
/// request this emulator is sent can set it.
const TRAILING: &str = "workloadProfileName=null";

/// One attribute value as the request sent it, rendered in that frame: the wire datatype
/// names the field it fills, a set is bracketed, and `M`/`L` nest the same rendering.
///
/// `pub` so the suites that drive this refusal from their own tables state the expectation
/// from here rather than keeping a second copy of the rendering.
pub fn coral_attribute(value: &Value) -> String {
    let (datatype, held) = value
        .as_object()
        .and_then(|members| members.iter().next())
        .map(|(datatype, held)| (datatype.as_str(), held))
        .unwrap_or(("S", value));
    match datatype {
        "S" | "N" => coral_value(
            if datatype == "S" { "s" } else { "n" },
            held.as_str().unwrap_or_default(),
        ),
        "B" => coral_value("b", held.as_str().unwrap_or_default()),
        "SS" | "NS" | "BS" => {
            let members: Vec<&str> = held
                .as_array()
                .map(|members| members.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let field = match datatype {
                "SS" => "sS",
                "NS" => "nS",
                _ => "bS",
            };
            coral_value(field, &format!("[{}]", members.join(", ")))
        }
        "M" => coral_value("m", &coral_map(held)),
        "L" => {
            let elements: Vec<String> = held
                .as_array()
                .map(|elements| elements.iter().map(coral_attribute).collect())
                .unwrap_or_default();
            coral_value("l", &format!("[{}]", elements.join(", ")))
        }
        "NULL" => coral_value("nULL", &held.as_bool().unwrap_or(true).to_string()),
        _ => coral_value("bOOL", &held.as_bool().unwrap_or_default().to_string()),
    }
}

/// An item or a key map in that rendering: `{<attribute>=<frame>}`, the attributes in NAME
/// order (a map arrives as a `HashMap`, whose iteration order is not the request's).
///
/// `pub` for the reason [`coral_attribute`] is.
pub fn coral_map(map: &Value) -> String {
    let entries: BTreeMap<&str, &Value> = map
        .as_object()
        .map(|members| {
            members
                .iter()
                .map(|(name, held)| (name.as_str(), held))
                .collect()
        })
        .unwrap_or_default();
    let rendered: Vec<String> = entries
        .into_iter()
        .map(|(name, held)| format!("{name}={}", coral_attribute(held)))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// One member of a frame carrying text the request sent, or the unset field for one it left
/// out.
fn text_member(slot: &Value, member: &str) -> String {
    slot.get(member)
        .and_then(Value::as_str)
        .map_or_else(|| UNSET.to_string(), str::to_string)
}

/// One member of a frame carrying a map of substitution NAMES, in alias order.
fn name_map_member(slot: &Value, member: &str) -> String {
    let Some(aliases) = slot.get(member).and_then(Value::as_object) else {
        return UNSET.to_string();
    };
    let ordered: BTreeMap<&str, &str> = aliases
        .iter()
        .map(|(alias, name)| (alias.as_str(), name.as_str().unwrap_or_default()))
        .collect();
    let rendered: Vec<String> = ordered
        .into_iter()
        .map(|(alias, name)| format!("{alias}={name}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// One member of a frame carrying a map of substitution VALUES, each in the attribute-value
/// frame.
fn value_map_member(slot: &Value, member: &str) -> String {
    match slot.get(member) {
        Some(values) => coral_map(values),
        None => UNSET.to_string(),
    }
}

/// The members every transactional WRITE slot ends in, in the order the model declares them.
fn slot_tail(slot: &Value) -> String {
    format!(
        "conditionExpression={}, expressionAttributeNames={}, expressionAttributeValues={}, \
         returnValuesOnConditionCheckFailure={}, {TRAILING}",
        text_member(slot, "ConditionExpression"),
        name_map_member(slot, "ExpressionAttributeNames"),
        value_map_member(slot, "ExpressionAttributeValues"),
        text_member(slot, "ReturnValuesOnConditionCheckFailure"),
    )
}

/// One element of the rejected list as the clause quotes it: the read's one frame, or the
/// write's four action members with the three the element did not state spelled unset.
///
/// `pub` for the reason [`coral_attribute`] is.
pub fn coral_action(element: &Value) -> String {
    if let Some(get) = element.get("Get") {
        return format!(
            "TransactGetItem(get=Get(key={}, tableName={}, projectionExpression={}, \
             expressionAttributeNames={}, {TRAILING}))",
            coral_map(&get["Key"]),
            text_member(get, "TableName"),
            text_member(get, "ProjectionExpression"),
            name_map_member(get, "ExpressionAttributeNames"),
        );
    }
    let condition_check = element.get("ConditionCheck").map_or_else(
        || UNSET.to_string(),
        |slot| {
            format!(
                "ConditionCheck(key={}, tableName={}, {})",
                coral_map(&slot["Key"]),
                text_member(slot, "TableName"),
                slot_tail(slot),
            )
        },
    );
    let put = element.get("Put").map_or_else(
        || UNSET.to_string(),
        |slot| {
            format!(
                "Put(item={}, tableName={}, {})",
                coral_map(&slot["Item"]),
                text_member(slot, "TableName"),
                slot_tail(slot),
            )
        },
    );
    let delete = element.get("Delete").map_or_else(
        || UNSET.to_string(),
        |slot| {
            format!(
                "Delete(key={}, tableName={}, {})",
                coral_map(&slot["Key"]),
                text_member(slot, "TableName"),
                slot_tail(slot),
            )
        },
    );
    let update = element.get("Update").map_or_else(
        || UNSET.to_string(),
        |slot| {
            format!(
                "Update(key={}, updateExpression={}, tableName={}, {})",
                coral_map(&slot["Key"]),
                text_member(slot, "UpdateExpression"),
                text_member(slot, "TableName"),
                slot_tail(slot),
            )
        },
    );
    format!(
        "TransactWriteItem(conditionCheck={condition_check}, put={put}, delete={delete}, \
         update={update})"
    )
}

/// The rejected list as the clause quotes it: every action in REQUEST order, cut at the
/// ceiling one quoted collection carries ([`RENDER_CEILING`]).
///
/// `pub` for the reason [`coral_attribute`] is.
pub fn quoted_actions(actions: &[Value]) -> String {
    let rendered: Vec<String> = actions.iter().map(coral_action).collect();
    let whole = format!("[{}]", rendered.join(", "));
    if whole.len() <= RENDER_CEILING {
        return whole;
    }
    let mut end = RENDER_CEILING;
    while end > 0 && !whole.is_char_boundary(end) {
        end -= 1;
    }
    whole[..end].to_string()
}

/// The WHOLE message a `TransactItems` list past the cap earns, on either transaction
/// operation: the envelope over one clause that quotes the rejected list, names the member by
/// the validator's path and states the bound it broke.
///
/// It takes the actions the request carried, because the clause quotes them: the list is the
/// clause's one variable part, and the table names, keys and attribute values in it are the
/// request's own.
///
/// Shared with the sibling suites that drive the same refusal from their own tables, so the
/// wording is stated once.
pub fn expected_cap_message(actions: &[Value]) -> String {
    format!(
        "1 validation error detected: Value '{}' at '{MEMBER_PATH}' failed to satisfy \
         constraint: Member must have length less than or equal to {CAP}",
        quoted_actions(actions)
    )
}

/// The key of element `index` of this row's table, as a `Key` map.
fn key(index: usize) -> Value {
    json!({KEY: {"S": format!("k{index}")}})
}

/// The table element `index` names: every third one addresses the second table, so a list
/// spanning two tables is quoted with both.
fn table_of(index: usize) -> &'static str {
    if index.is_multiple_of(3) {
        OTHER
    } else {
        TABLE
    }
}

/// An item carrying the key of `index` and one further attribute.
fn item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "tally": {"N": index.to_string()},
    })
}

/// An item carrying attributes of several datatypes, so the rendering is driven over every
/// shape a value comes in rather than over one string.
fn wide_item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "note": {"S": format!("note {index}")},
        "tally": {"N": index.to_string()},
        "flag": {"BOOL": index.is_multiple_of(2)},
        "tags": {"SS": ["a", "b"]},
        "scores": {"NS": ["1", "2"]},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "listed": {"L": [{"S": "one"}, {"N": "2"}]},
        "nothing": {"NULL": true},
    })
}

/// The action kinds a row's elements state, each as it builds element `index`.
#[derive(Clone, Copy)]
enum Action {
    Get,
    Put,
    WidePut,
    Delete,
    Update,
    ConditionCheck,
    /// A `Put` at an even position and a `Delete` at an odd one.
    PutAndDelete,
}

impl Action {
    /// Element `index` of a list of this kind.
    fn element(self, index: usize) -> Value {
        let table = table_of(index);
        match self {
            Self::Get => json!({"Get": {"TableName": table, "Key": key(index)}}),
            Self::Put => json!({"Put": {"TableName": table, "Item": item(index)}}),
            Self::WidePut => json!({"Put": {"TableName": table, "Item": wide_item(index)}}),
            Self::Delete => json!({"Delete": {"TableName": table, "Key": key(index)}}),
            Self::Update => json!({"Update": {
                "TableName": table,
                "Key": key(index),
                "UpdateExpression": "SET tally = :n",
                "ExpressionAttributeValues": {":n": {"N": index.to_string()}},
            }}),
            Self::ConditionCheck => json!({"ConditionCheck": {
                "TableName": table,
                "Key": key(index),
                "ConditionExpression": "attribute_not_exists(#n)",
                "ExpressionAttributeNames": {"#n": "note"},
            }}),
            Self::PutAndDelete => {
                if index.is_multiple_of(2) {
                    Self::Put.element(index)
                } else {
                    Self::Delete.element(index)
                }
            }
        }
    }

    /// `count` elements of this kind.
    fn elements(self, count: usize) -> Vec<Value> {
        (0..count).map(|index| self.element(index)).collect()
    }

    /// The operation a list of actions of this kind belongs to.
    fn operation(self) -> &'static str {
        match self {
            Self::Get => "TransactGetItems",
            _ => "TransactWriteItems",
        }
    }
}

/// The rows: the case, the action its elements state, and the element count.
fn rows() -> Vec<(String, Action, usize)> {
    let actions: [(&str, Action); 7] = [
        ("gets", Action::Get),
        ("puts", Action::Put),
        ("wide puts", Action::WidePut),
        ("deletes", Action::Delete),
        ("updates", Action::Update),
        ("condition checks", Action::ConditionCheck),
        ("puts and deletes", Action::PutAndDelete),
    ];
    let counts = [CAP + 1, CAP + CAP / 2];
    actions
        .into_iter()
        .flat_map(|(named, action)| {
            counts
                .into_iter()
                .map(move |count| (format!("{count} {named}"), action, count))
        })
        .collect()
}

#[tokio::test]
async fn a_transaction_past_the_action_cap_quotes_the_list_it_carried() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    for (case, action, count) in rows() {
        let operation = action.operation();
        let elements = action.elements(count);
        let (status, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(elements.clone())}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        let expected = expected_cap_message(&elements);
        let stated = message(&answered);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_clause_states_nothing_the_emulator_counted_and_is_bounded() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // What the emulator COUNTED about the request may not reach the clause — the walk's own
    // summary of the collection above all — and neither may the operation that refused it.
    let withheld = [
        " items",
        " entries",
        " bytes",
        "emulator",
        "TransactGetItems",
        "TransactWriteItems",
    ];
    for (case, action, count) in rows() {
        let operation = action.operation();
        let (_, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(action.elements(count))}),
        )
        .await;
        let stated = message(&answered);
        for leaked in withheld {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
        // However much the rejected list carried, the quoted value stops at the ceiling one
        // clause carries, so one request cannot amplify into a response of its own choosing.
        assert!(
            stated.len() <= RENDER_CEILING + expected_cap_message(&[]).len(),
            "case {case:?} ({operation}): expected a message bounded by the render ceiling, \
             got {} bytes",
            stated.len()
        );
    }
}

#[tokio::test]
async fn a_refused_transaction_writes_nothing_and_the_list_at_the_cap_is_applied() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // One past the cap: refused, and no item of either table was written.
    let (status, answered) = call(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP + 1))}),
    )
    .await;
    assert_eq!(
        status, 400,
        "a list past the cap is refused, got {status} with {answered}"
    );
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            scanned["Count"], json!(0),
            "the refused transaction must write nothing to {table}, got {scanned}"
        );
    }

    // AT the cap the transaction is served and applied in full, which is what makes the
    // rows above about the bound and not an off-by-one.
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP))}),
    )
    .await;
    let mut written = 0_i64;
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        written += scanned["Count"].as_i64().unwrap_or_default();
    }
    assert_eq!(
        written,
        i64::try_from(CAP).unwrap_or_default(),
        "a transaction at the cap must apply every one of its actions, got {written} items"
    );

    // And the transactional READ at the cap is served too, over the items just written.
    let read = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": Value::Array(Action::Get.elements(CAP))}),
    )
    .await;
    assert_eq!(
        read["Responses"].as_array().map(Vec::len),
        Some(CAP),
        "a read transaction at the cap reports one ItemResponse per element, got {read}"
    );
}
