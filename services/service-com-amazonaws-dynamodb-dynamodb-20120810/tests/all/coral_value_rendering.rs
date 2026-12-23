// SPDX-License-Identifier: CC0-1.0

//! The OBJECT rendering a DynamoDB constraint clause quotes a refused structure value in,
//! written here from the REQUEST the suites send — so a suite asserts the whole message AWS
//! states rather than a transcribed one.
//!
//! A clause of AWS's request validator quotes the value that broke the constraint, and for the
//! one member carrying request OBJECTS whose clause states them — a batched write's request
//! map — that value is the service's own rendering of those objects: every attribute value
//! written over the whole frame of the service's attribute value object, and every map's
//! entries in name order. A suite builds the rendering of what it SENT and compares the
//! refusal with it, so no row carries a value transcribed from one recorded run.
//!
//! A clause about a capped LIST member states what the list CARRIED where the recorded
//! refusal of that member quotes it — the two transactional action lists and the PartiQL
//! transaction's statement list — and the member path and the bound alone where it does not
//! (every empty collection, the batched read's key list, the request map itself).

use serde_json::Value;

/// The fields of the service's own attribute value object, in the order it states them. Six
/// of them belong to no member this model declares, so nothing a request sends can fill one;
/// they are part of the frame all the same, because the frame is what the refusal states.
const ATTRIBUTE_VALUE_FIELDS: [&str; 16] = [
    "s", "n", "b", "iNT", "dECIMAL", "dOUBLE", "sS", "nS", "bS", "iNTSET", "dECIMALSET",
    "dOUBLESET", "m", "l", "nULL", "bOOL",
];

/// How the rendering writes a member the request left unset.
const NULL: &str = "null";

/// The field the service's own request objects carry beside the members this model declares:
/// a workload profile no request this emulator is sent can set, so it renders unset.
const TRAILING_REQUEST_FIELDS: &str = "workloadProfileName=null";

/// The field this rendering writes one wire datatype under.
fn field_of(datatype: &str) -> &'static str {
    match datatype {
        "S" => "s",
        "N" => "n",
        "B" => "b",
        "SS" => "sS",
        "NS" => "nS",
        "BS" => "bS",
        "M" => "m",
        "L" => "l",
        "NULL" => "nULL",
        "BOOL" => "bOOL",
        other => panic!("{other} is no AttributeValue datatype"),
    }
}

/// One `AttributeValue` as the rendering states it: its whole frame, with the one datatype it
/// carries filled in and every other field unset.
pub(crate) fn attribute_value(value: &Value) -> String {
    let members = value
        .as_object()
        .unwrap_or_else(|| panic!("an AttributeValue is an object, got {value}"));
    let (datatype, held) = members
        .iter()
        .next()
        .unwrap_or_else(|| panic!("an AttributeValue carries one datatype, got {value}"));
    let rendered = match datatype.as_str() {
        "S" | "N" | "B" => held.as_str().unwrap_or_default().to_string(),
        "BOOL" | "NULL" => held.to_string(),
        "SS" | "NS" | "BS" => {
            let members: Vec<String> = held
                .as_array()
                .unwrap_or_else(|| panic!("a set carries a list, got {held}"))
                .iter()
                .map(|member| member.as_str().unwrap_or_default().to_string())
                .collect();
            format!("[{}]", members.join(", "))
        }
        "L" => {
            let elements: Vec<String> = held
                .as_array()
                .unwrap_or_else(|| panic!("a list carries a list, got {held}"))
                .iter()
                .map(attribute_value)
                .collect();
            format!("[{}]", elements.join(", "))
        }
        "M" => value_map(held),
        other => panic!("{other} is no AttributeValue datatype"),
    };
    frame(field_of(datatype), &rendered)
}

/// The attribute value frame with `field` carrying `rendered`.
fn frame(field: &str, rendered: &str) -> String {
    let fields: Vec<String> = ATTRIBUTE_VALUE_FIELDS
        .iter()
        .map(|declared| {
            if *declared == field {
                format!("{declared}={rendered}")
            } else {
                format!("{declared}={NULL}")
            }
        })
        .collect();
    format!("AttributeValue({})", fields.join(", "))
}

/// A map of attribute values — an `Item`, a `Key`, an `ExpressionAttributeValues` table — as
/// the rendering states it: the entries in NAME order, because the map a request sent does not
/// keep the order it wrote them in.
pub(crate) fn value_map(map: &Value) -> String {
    let entries: Vec<String> = ordered(map)
        .into_iter()
        .map(|(name, value)| format!("{name}={}", attribute_value(value)))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// One map's entries in name order.
fn ordered(map: &Value) -> Vec<(&String, &Value)> {
    let mut entries: Vec<(&String, &Value)> = map
        .as_object()
        .unwrap_or_else(|| panic!("a map is an object, got {map}"))
        .iter()
        .collect();
    entries.sort_by(|one, two| one.0.cmp(two.0));
    entries
}

/// A map of substitution TOKENS to attribute names — an `ExpressionAttributeNames` table —
/// as the rendering states it, its entries in token order for the same reason.
pub(crate) fn name_map(map: &Value) -> String {
    let entries: Vec<String> = ordered(map)
        .into_iter()
        .map(|(token, name)| format!("{token}={}", name.as_str().unwrap_or_default()))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// One TEXT member of a request object as the rendering states it: the text the request sent,
/// or the unset field for a member it left out.
fn text(member: Option<&Value>) -> String {
    match member.and_then(Value::as_str) {
        Some(sent) => sent.to_string(),
        None => NULL.to_string(),
    }
}

/// One member carrying a map of attribute VALUES, or the unset field for one left out.
fn values(member: Option<&Value>) -> String {
    member.map_or_else(|| NULL.to_string(), value_map)
}

/// One member carrying a substitution NAME map, or the unset field for one left out.
fn names(member: Option<&Value>) -> String {
    member.map_or_else(|| NULL.to_string(), name_map)
}

/// The members every action of a transactional WRITE ends in: its two substitution maps, its
/// return option and the field the service's own request object carries.
fn write_action_tail(action: &Value) -> String {
    format!(
        "expressionAttributeNames={}, expressionAttributeValues={}, \
         returnValuesOnConditionCheckFailure={}, {TRAILING_REQUEST_FIELDS}",
        names(action.get("ExpressionAttributeNames")),
        values(action.get("ExpressionAttributeValues")),
        text(action.get("ReturnValuesOnConditionCheckFailure")),
    )
}

/// ONE element of a transactional request as the clause that quotes the list states it: the
/// element's own frame around the action it carries, each action over the members the model
/// declares for it, in that order, with every member the element left out written as the
/// unset field it is.
///
/// Built from the JSON the suite SENT, so no row carries a rendering transcribed from one
/// recorded run.
pub(crate) fn transact_action(element: &Value) -> String {
    if let Some(get) = element.get("Get") {
        return format!(
            "TransactGetItem(get=Get(key={}, tableName={}, projectionExpression={}, \
             expressionAttributeNames={}, {TRAILING_REQUEST_FIELDS}))",
            values(get.get("Key")),
            text(get.get("TableName")),
            text(get.get("ProjectionExpression")),
            names(get.get("ExpressionAttributeNames")),
        );
    }
    let check = element.get("ConditionCheck").map_or_else(
        || NULL.to_string(),
        |check| {
            format!(
                "ConditionCheck(key={}, tableName={}, conditionExpression={}, {})",
                values(check.get("Key")),
                text(check.get("TableName")),
                text(check.get("ConditionExpression")),
                write_action_tail(check),
            )
        },
    );
    let put = element.get("Put").map_or_else(
        || NULL.to_string(),
        |put| {
            format!(
                "Put(item={}, tableName={}, conditionExpression={}, {})",
                values(put.get("Item")),
                text(put.get("TableName")),
                text(put.get("ConditionExpression")),
                write_action_tail(put),
            )
        },
    );
    let delete = element.get("Delete").map_or_else(
        || NULL.to_string(),
        |delete| {
            format!(
                "Delete(key={}, tableName={}, conditionExpression={}, {})",
                values(delete.get("Key")),
                text(delete.get("TableName")),
                text(delete.get("ConditionExpression")),
                write_action_tail(delete),
            )
        },
    );
    let update = element.get("Update").map_or_else(
        || NULL.to_string(),
        |update| {
            format!(
                "Update(key={}, updateExpression={}, tableName={}, conditionExpression={}, {})",
                values(update.get("Key")),
                text(update.get("UpdateExpression")),
                text(update.get("TableName")),
                text(update.get("ConditionExpression")),
                write_action_tail(update),
            )
        },
    );
    format!(
        "TransactWriteItem(conditionCheck={check}, put={put}, delete={delete}, update={update})"
    )
}

/// A LIST of such frames as the clause quotes it: the bracketed list, held to the longest
/// value one clause quotes
/// (`service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_RENDERED_VALUE_BYTES`, the
/// published ceiling on a quoted collection), so a list whose rendering runs past it is
/// quoted as far as it goes.
pub(crate) fn quoted_list(frames: &[String]) -> String {
    let mut quoted = format!("[{}]", frames.join(", "));
    let ceiling = service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_RENDERED_VALUE_BYTES;
    if quoted.len() > ceiling {
        quoted.truncate(ceiling);
    }
    quoted
}
