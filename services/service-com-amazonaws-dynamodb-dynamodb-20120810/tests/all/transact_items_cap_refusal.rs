// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION whose `TransactItems` list is past the 100-action cap is refused
//! with, driven end to end.
//!
//! RULE under test: a list member past the `@length` MAXIMUM the model declares for it is
//! refused 400 `ValidationException` whose message is the constraint envelope over ONE
//! clause that QUOTES THE REJECTED LIST — in the object form this service's request
//! validator renders a structure in, every value of it taken from the request as the request
//! sent it — names the member by the lowerCamel path that validator builds
//! (`transactItems`), and states the bound that was broken. Nothing the emulator computed
//! about the request reaches the clause: not the element count, not a summary of the
//! collection, not the operation that refused it.
//!
//! Both transaction operations declare that bound on the same member
//! (`smithy_query(query="operation", operation="TransactGetItems,TransactWriteItems")`:
//! `TransactItems` is `@required`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItemList")` and `TransactWriteItemList` are both
//! `@length{min:1,max:100}`), so both state the same member and the same bound, with their
//! own element shape quoted back: a `TransactGetItem` carries the one `Get` the model gives
//! it, a `TransactWriteItem` the four actions it may choose between, each action's members in
//! the order the model declares them (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#Get,com.amazonaws.dynamodb#Put,com.amazonaws.dynamodb#Delete,com.amazonaws.dynamodb#Update,com.amazonaws.dynamodb#ConditionCheck")`)
//! and a member the request left out quoted as the unset field it is. It is the same form
//! the PartiQL transaction's statement list is refused in
//! (`tests/all/partiql_transaction_statement_cap.rs`), which is what makes this a rule about
//! a capped list and not about one operation. The EMPTY list — the other end of this bound —
//! states the member and the bound alone (`tests/all/collection_cap_constraint_reports.rs`
//! pins both ends).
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
// The attribute-value frame is the sibling suite's to state — it holds the ONE hand-written
// statement of it the suites keep apart from the crate's own renderer — so this suite quotes
// its elements through that frame rather than keeping a second copy that could drift.
use crate::partiql_transaction_statement_cap::coral_value;
use crate::table_items::create_active_table;

/// The tables the rows address, each keyed on one string attribute.
const TABLE: &str = "TransactCap";

/// The second table, so a list naming two tables is refused the same way.
const OTHER: &str = "TransactCapOther";

/// That key attribute.
const KEY: &str = "pk";

/// The cap both transactional lists declare.
const CAP: usize = 100;

/// The member path the request validator reports both lists under.
const MEMBER_PATH: &str = "transactItems";

/// The WHOLE message a `TransactItems` list past the cap earns, on either transaction
/// operation: the envelope over one clause quoting the submitted `elements` as the request
/// sent them, naming the member by the validator's path and stating the bound.
///
/// A rendering longer than the ceiling one clause quotes is quoted AS FAR AS IT GOES, which
/// is the bound that keeps one request from amplifying into a response of its own choosing —
/// the ceiling is read from the crate that publishes it
/// ([`service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_RENDERED_VALUE_BYTES`])
/// rather than restated here, and the rendering itself is this suite's own.
///
/// Shared with the sibling suites that drive the same refusal from their own tables, so the
/// wording is stated once.
pub fn expected_cap_message(elements: &[Value]) -> String {
    let frames: Vec<String> = elements.iter().map(rendered_element).collect();
    let quoted = quoted_as_far_as_it_goes(format!("[{}]", frames.join(", ")));
    format!(
        "1 validation error detected: Value '{quoted}' at '{MEMBER_PATH}' failed to satisfy \
         constraint: Member must have length less than or equal to {CAP}"
    )
}

/// `rendered` cut at the ceiling one clause quotes, on a character boundary.
fn quoted_as_far_as_it_goes(rendered: String) -> String {
    let ceiling = service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_RENDERED_VALUE_BYTES;
    if rendered.len() <= ceiling {
        return rendered;
    }
    let mut end = ceiling;
    while !rendered.is_char_boundary(end) {
        end -= 1;
    }
    rendered[..end].to_string()
}

/// One element of either list as the clause quotes it, read off the JSON the request
/// carried: the transactional read's one `Get`, or the write's four action members.
fn rendered_element(element: &Value) -> String {
    match element.get("Get") {
        Some(get) => format!(
            "TransactGetItem(get=Get(key={}, tableName={}, projectionExpression={}, \
             expressionAttributeNames={}, workloadProfileName=null))",
            rendered_map(&get["Key"]),
            text_of(get.get("TableName")),
            text_of(get.get("ProjectionExpression")),
            rendered_names(get.get("ExpressionAttributeNames")),
        ),
        None => format!(
            "TransactWriteItem(conditionCheck={}, put={}, delete={}, update={})",
            rendered_action(element.get("ConditionCheck"), "ConditionCheck"),
            rendered_action(element.get("Put"), "Put"),
            rendered_action(element.get("Delete"), "Delete"),
            rendered_action(element.get("Update"), "Update"),
        ),
    }
}

/// One action of a transactional write, or the unset field for the three an element does not
/// state: the item or key it addresses, the members the model declares after it, and the
/// workload-profile field the service's own request object carries.
fn rendered_action(action: Option<&Value>, named: &str) -> String {
    let Some(action) = action else {
        return "null".to_string();
    };
    let addressed = match named {
        "Put" => format!("item={}", rendered_map(&action["Item"])),
        _ => format!("key={}", rendered_map(&action["Key"])),
    };
    // `Update` states the expression it applies right after the key it addresses, which is
    // where the model declares that member.
    let expression = match named {
        "Update" => format!("updateExpression={}, ", text_of(action.get("UpdateExpression"))),
        _ => String::new(),
    };
    format!(
        "{named}({addressed}, {expression}tableName={}, conditionExpression={}, \
         expressionAttributeNames={}, expressionAttributeValues={}, \
         returnValuesOnConditionCheckFailure={}, workloadProfileName=null)",
        text_of(action.get("TableName")),
        text_of(action.get("ConditionExpression")),
        rendered_names(action.get("ExpressionAttributeNames")),
        match action.get("ExpressionAttributeValues") {
            Some(values) => rendered_map(values),
            None => "null".to_string(),
        },
        text_of(action.get("ReturnValuesOnConditionCheckFailure")),
    )
}

/// One text member as the clause quotes it: the string the request sent, or the unset field
/// for a member it left out.
fn text_of(member: Option<&Value>) -> String {
    match member.and_then(Value::as_str) {
        Some(text) => text.to_string(),
        None => "null".to_string(),
    }
}

/// A map of substitution NAMES as the clause quotes it: `{<alias>=<attribute>}`, in alias
/// order, or the unset field for a member the request left out.
fn rendered_names(member: Option<&Value>) -> String {
    let Some(entries) = member.and_then(Value::as_object) else {
        return "null".to_string();
    };
    let ordered: BTreeMap<&String, &Value> = entries.iter().collect();
    let rendered: Vec<String> = ordered
        .into_iter()
        .map(|(alias, name)| format!("{alias}={}", name.as_str().unwrap_or_default()))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// An item, a key or a value table as the clause quotes it: `{<attribute>=<value>}`, the
/// attributes in NAME order (a map arrives as a map, whose order is not the request's), each
/// value in the attribute-value frame.
fn rendered_map(map: &Value) -> String {
    let entries = map.as_object().expect("a map of attribute values");
    let ordered: BTreeMap<&String, &Value> = entries.iter().collect();
    let rendered: Vec<String> = ordered
        .into_iter()
        .map(|(name, value)| format!("{name}={}", rendered_value(value)))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// One attribute value in that frame: the member the request sent carrying its value, every
/// other field of the frame unset.
fn rendered_value(value: &Value) -> String {
    let (member, held) = value
        .as_object()
        .and_then(|members| members.iter().next())
        .expect("an attribute value states one member");
    match member.as_str() {
        "S" => coral_value("s", held.as_str().unwrap_or_default()),
        "N" => coral_value("n", held.as_str().unwrap_or_default()),
        "B" => coral_value("b", held.as_str().unwrap_or_default()),
        "BOOL" => coral_value("bOOL", &held.to_string()),
        "NULL" => coral_value("nULL", &held.to_string()),
        "SS" => coral_value("sS", &rendered_texts(held)),
        "NS" => coral_value("nS", &rendered_texts(held)),
        "BS" => coral_value("bS", &rendered_texts(held)),
        "M" => coral_value("m", &rendered_map(held)),
        "L" => coral_value(
            "l",
            &format!(
                "[{}]",
                held.as_array()
                    .expect("a list of attribute values")
                    .iter()
                    .map(rendered_value)
                    .collect::<Vec<String>>()
                    .join(", ")
            ),
        ),
        other => panic!("no attribute value member is named {other}"),
    }
}

/// The texts of a set member, in the order the request listed them.
fn rendered_texts(held: &Value) -> String {
    let texts: Vec<&str> = held
        .as_array()
        .expect("a set of texts")
        .iter()
        .map(|text| text.as_str().unwrap_or_default())
        .collect();
    format!("[{}]", texts.join(", "))
}

/// The key of element `index` of this row's table, as a `Key` map.
fn key(index: usize) -> Value {
    json!({KEY: {"S": format!("k{index}")}})
}

/// The table element `index` names: every third one addresses the second table, so a list
/// spanning two tables is driven too.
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

/// An item carrying attributes of several datatypes, so the refusal is driven over every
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
async fn a_transaction_past_the_action_cap_quotes_the_rejected_list_at_the_validator_s_path() {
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
            "case {case:?} ({operation}): expected the rejected list quoted back, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_clause_states_nothing_the_emulator_counted_about_the_request() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // What the REQUEST carried is quoted back, and nothing the emulator COUNTED about it is:
    // not the walk's own summary of the collection, not a byte total, and not the operation
    // that refused it.
    let withheld = [
        " items", " entries", " bytes", "emulator", "TransactGetItems", "TransactWriteItems",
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
