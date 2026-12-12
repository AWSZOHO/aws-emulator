// SPDX-License-Identifier: CC0-1.0

//! What a mapping's `DestinationConfig` HOLDS for the destination a request stated — and in
//! particular for the one value that names no resource.
//!
//! RULE: `OnFailure$Destination` is "the Amazon Resource Name (ARN) of the destination
//! resource", and the member's own pattern admits the EMPTY STRING beside an ARN and a Kafka
//! topic (`smithy_query(query="shape", shape="OnFailure,DestinationArn")`), which is the one
//! value that names no resource at all: it is how a caller takes a destination AWAY. So a
//! create or an update stating it leaves the mapping with the slot and NO destination in it —
//! which is what every read of the mapping then reports (`DestinationConfig
//! {"OnFailure": {}}`, the same shape a stream mapping that never named a destination
//! reports) — rather than with the empty string stored as though it were an ARN.
//!
//! Every row drives real HTTP requests through the router and reads the mapping back through
//! `GetEventSourceMapping`, so a value answered but not persisted fails here.
//!
//! The rows differ along what the rule generalises over: WHICH call states the value (the
//! create, an update over a mapping that held a destination, an update over one that held
//! none), the destination the mapping held BEFORE it (a queue, a topic, none at all), and the
//! two spellings of a slot that names nothing (the empty destination, and a slot carrying no
//! `Destination` member at all) against a slot naming a real resource.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_mapping_state, call, create_function, create_mapping, create_request, get_mapping,
    router_on, Answer, KINESIS_SOURCE, MAPPINGS_URI, STATE_ENABLED,
};

/// The Region every request below is signed for, and the account this emulator answers for.
const REGION: &str = "us-east-1";
/// See [`REGION`] (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// A queue of this account, as a failure destination names one.
fn queue_destination() -> String {
    format!("arn:aws:sqs:{REGION}:{ACCOUNT}:failed-batches")
}

/// A topic of this account, the other destination kind `OnFailure$Destination` enumerates.
fn topic_destination() -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:failed-batches")
}

/// `UpdateEventSourceMapping` on the mapping `uuid` names.
async fn update_mapping(router: &MultiServiceRouter, uuid: &str, body: &Value) -> Answer {
    call(router, "PUT", &format!("{MAPPINGS_URI}/{uuid}"), body).await
}

/// The `DestinationConfig` an answer reports, `Value::Null` for one that reports none.
fn destination_config(answer: &Answer) -> Value {
    answer
        .json()
        .get("DestinationConfig")
        .cloned()
        .unwrap_or(Value::Null)
}

/// One row: what the create states as its destination, what an update then states, and the
/// `DestinationConfig` the mapping must report afterwards.
struct Row {
    case: &'static str,
    created: Value,
    updated: Option<Value>,
    reported: Value,
}

fn rows() -> Vec<Row> {
    vec![
        // A create stating a destination holds it, which is what the removal rows below are
        // measured against.
        Row {
            case: "a create naming a queue",
            created: json!({ "OnFailure": { "Destination": queue_destination() } }),
            updated: None,
            reported: json!({ "OnFailure": { "Destination": queue_destination() } }),
        },
        // The empty destination names no resource, so it is not stored as one — on the create
        // as much as on an update.
        Row {
            case: "a create naming the empty destination",
            created: json!({ "OnFailure": { "Destination": "" } }),
            updated: None,
            reported: json!({ "OnFailure": {} }),
        },
        Row {
            case: "a create whose slot carries no Destination member at all",
            created: json!({ "OnFailure": {} }),
            updated: None,
            reported: json!({ "OnFailure": {} }),
        },
        Row {
            case: "an update replacing a queue with the empty destination",
            created: json!({ "OnFailure": { "Destination": queue_destination() } }),
            updated: Some(json!({ "OnFailure": { "Destination": "" } })),
            reported: json!({ "OnFailure": {} }),
        },
        Row {
            case: "an update replacing a topic with the empty destination",
            created: json!({ "OnFailure": { "Destination": topic_destination() } }),
            updated: Some(json!({ "OnFailure": { "Destination": "" } })),
            reported: json!({ "OnFailure": {} }),
        },
        Row {
            case: "an update stating the empty destination over a mapping that held none",
            created: json!({ "OnFailure": {} }),
            updated: Some(json!({ "OnFailure": { "Destination": "" } })),
            reported: json!({ "OnFailure": {} }),
        },
        // And a destination an update really names replaces the one held, so the removal rule
        // is about the empty value alone.
        Row {
            case: "an update replacing a queue with a topic",
            created: json!({ "OnFailure": { "Destination": queue_destination() } }),
            updated: Some(json!({ "OnFailure": { "Destination": topic_destination() } })),
            reported: json!({ "OnFailure": { "Destination": topic_destination() } }),
        },
        Row {
            case: "an update naming a queue over a mapping that held no destination",
            created: json!({ "OnFailure": {} }),
            updated: Some(json!({ "OnFailure": { "Destination": queue_destination() } })),
            reported: json!({ "OnFailure": { "Destination": queue_destination() } }),
        },
    ]
}

#[tokio::test]
async fn an_empty_on_failure_destination_is_held_as_no_destination() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "esm-destination-removal-fn";
    create_function(&router, function).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // One source per row, so no two mappings of this function poll the same records.
        let source = format!("{KINESIS_SOURCE}-{index}");
        let created = create_mapping(
            &router,
            &create_request(
                function,
                Some(&source),
                // "Required for Amazon Kinesis and Amazon DynamoDB Stream event sources."
                &json!({
                    "StartingPosition": "LATEST",
                    "DestinationConfig": row.created,
                }),
            ),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: the create must be accepted, got {} {}",
            created.status,
            created.text()
        );
        let uuid = created
            .string("UUID")
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer a UUID"));

        if let Some(update) = row.updated.as_ref() {
            // An update is admitted once the mapping has settled: a mapping still being stood
            // up is in use, so the write it is asked for is refused until the clock has made
            // the move the create owes it due.
            await_mapping_state(&router, case, &uuid, STATE_ENABLED).await;
            let updated = update_mapping(
                &router,
                &uuid,
                &json!({ "DestinationConfig": update.clone() }),
            )
            .await;
            assert_eq!(
                updated.status,
                202,
                "case {case:?}: the update must be accepted, got {} {}",
                updated.status,
                updated.text()
            );
            assert_eq!(
                destination_config(&updated),
                row.reported,
                "case {case:?}: the update must answer {}, got {}",
                row.reported,
                updated.text()
            );
        }

        // The answer is the stored record read back, so the read decides the row.
        let read = get_mapping(&router, &uuid).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the read must answer 200, got {} {}",
            read.status,
            read.text()
        );
        assert_eq!(
            destination_config(&read),
            row.reported,
            "case {case:?}: the mapping must report {}, got {}",
            row.reported,
            read.text()
        );
    }
}
