// SPDX-License-Identifier: CC0-1.0

//! What an event stream's `properties` are judged against, over the wire.
//!
//! RULE: a `properties` map put into Amazon Personalize is the schema columns of the
//! dataset the call writes into, written in another spelling, so every record of the batch
//! is checked against those columns before any of it is stored — a column whose declared
//! Avro type admits no `null` and which the record states nowhere outside its properties
//! must carry a value, and a value the record does carry must be one the column's declared
//! type holds. The dataset an event-stream record is a record of is the interaction
//! dataset of the tracker's dataset group: the Item interactions dataset for `PutEvents`,
//! the Action interactions dataset for `PutActionInteractions`.
//!
//! The suite drives both streams through the production router, so what it asserts is the
//! status a client sees and the stream the store retains — this service answers an empty
//! body, so the stored stream is the whole observable result.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState};

/// The region the request's SigV4 credential scope names, and the account the ARNs below
/// are written for. Nothing in this service is regional; the scope is what routes.
const REGION: &str = "us-east-1";

/// The dataset group every tracker of this suite belongs to, as `CreateEventTracker` would
/// record it: a Personalize dataset group's ARN resource is `dataset-group/<name>`.
const GROUP: &str = "arn:aws:personalize:us-east-1:123456789012:dataset-group/demo";

/// The tracking id the control plane would have minted for the group's tracker.
const TRACKING_ID: &str = "tracker-1";

/// An Item interactions schema: the three fields Amazon Personalize requires of an
/// interactions schema (user, item, time) and the reserved `EVENT_TYPE`, which an event
/// states in its own members, plus one required column and one optional column that only a
/// `properties` map can fill. `NUMBER_OF_RATINGS` is the column
/// `smithy_query(query="doc", shape="Event", member="properties")` names as the one
/// `{"numberOfRatings": "12"}` writes.
const INTERACTIONS_SCHEMA: &str = r#"{"type":"record","name":"Interactions",
    "namespace":"com.amazonaws.personalize.schema","fields":[
    {"name":"USER_ID","type":"string"},
    {"name":"ITEM_ID","type":"string"},
    {"name":"TIMESTAMP","type":"long"},
    {"name":"EVENT_TYPE","type":"string"},
    {"name":"NUMBER_OF_RATINGS","type":"int"},
    {"name":"DISCOUNT","type":["null","string"]}],"version":"1.0"}"#;

/// The same for an Action interactions schema, whose documented example column is
/// `NUMBER_OF_ACTIONS` (`smithy_query(query="doc", shape="ActionInteraction",
/// member="properties")`).
const ACTION_INTERACTIONS_SCHEMA: &str = r#"{"type":"record","name":"ActionInteractions",
    "namespace":"com.amazonaws.personalize.schema","fields":[
    {"name":"USER_ID","type":"string"},
    {"name":"ACTION_ID","type":"string"},
    {"name":"TIMESTAMP","type":"long"},
    {"name":"EVENT_TYPE","type":"string"},
    {"name":"NUMBER_OF_ACTIONS","type":"int"},
    {"name":"CHANNEL","type":["null","string"]}],"version":"1.0"}"#;

/// One wire answer, reduced to what a client can branch on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: String,
}

impl Reply {
    /// The `message` of a refusal, or the empty string for an answer carrying none.
    fn message(&self) -> String {
        serde_json::from_str::<Value>(&self.body)
            .ok()
            .and_then(|body| {
                body.get("message")
                    .or_else(|| body.get("Message"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }
}

/// This service alone on a fresh engine, driven in-process through the production router.
/// The engine is kept so the suite can seed the registry the control plane fills
/// (`CreateDataset` / `CreateEventTracker` live in the `personalize` service) and read back
/// what ingestion persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so nothing is verified. The header is still what routes the request.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn post(&self, uri: &str, body: &Value) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/personalize/aws4_request, \
             SignedHeaders=host, Signature=deadbeef"
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", format!("personalize-events.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        Reply {
            status,
            error_type,
            body,
        }
    }

    /// Register the group's event tracker, as `CreateEventTracker` does — or, for an
    /// Action interactions dataset, as `CreateDataset` does with the tracking id it mints.
    fn seed_tracker(&self, dataset_group_arn: Option<&str>) {
        self.store()
            .lock()
            .register_event_tracker(TRACKING_ID, dataset_group_arn.map(str::to_string))
            .expect("the store accepts the tracker");
    }

    /// Register a dataset carrying the schema document the control plane associated with
    /// it, as `CreateDataset` does.
    fn seed_dataset(&self, dataset_arn: &str, schema: Option<&str>) {
        self.store()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset")
            .schema = schema.map(str::to_string);
    }

    fn store(
        &self,
    ) -> ::engine::ServiceState<ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState> {
        service_state(&*self.engine).expect("the shared engine holds this service's store")
    }

    /// The `properties` of every record the tracker's `stream` retains, in ingestion order.
    fn stored_properties(&self, stream: Stream) -> Vec<Option<Value>> {
        let store = self.store();
        let guard = store.lock();
        let Some(tracker) = guard.event_trackers.get(TRACKING_ID) else {
            return Vec::new();
        };
        match stream {
            Stream::ItemInteractions => tracker
                .events
                .iter()
                .map(|event| event.properties.clone())
                .collect(),
            Stream::ActionInteractions => tracker
                .action_interactions
                .iter()
                .map(|interaction| interaction.properties.clone())
                .collect(),
        }
    }

    /// The `eventId` every record the tracker's `stream` retains was ingested under, in
    /// ingestion order: the caller's own id, or the one the service minted for a record
    /// that sent none.
    fn stored_event_ids(&self, stream: Stream) -> Vec<String> {
        let store = self.store();
        let guard = store.lock();
        let Some(tracker) = guard.event_trackers.get(TRACKING_ID) else {
            return Vec::new();
        };
        match stream {
            Stream::ItemInteractions => tracker
                .events
                .iter()
                .map(|event| event.event_id.clone())
                .collect(),
            Stream::ActionInteractions => tracker
                .action_interactions
                .iter()
                .map(|interaction| interaction.event_id.clone())
                .collect(),
        }
    }

    /// The attribution source every record the ITEM-interaction stream retains was
    /// ingested with (`crate::state::StoredEvent::metric_attribution`), in ingestion
    /// order: `None` for a record whose caller sent no `metricAttribution`.
    ///
    /// Only that stream has one — `ActionInteraction` carries no such member.
    fn stored_attribution_sources(&self) -> Vec<Option<String>> {
        let store = self.store();
        let guard = store.lock();
        guard
            .event_trackers
            .get(TRACKING_ID)
            .map(|tracker| {
                tracker
                    .events
                    .iter()
                    .map(|event| {
                        event
                            .metric_attribution
                            .as_ref()
                            .map(|attribution| attribution.event_attribution_source.clone())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// One of the two event streams a tracker ingests, and everything that differs between
/// them: the route, the dataset its records are records of, and the columns of that
/// dataset only a `properties` map can fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stream {
    ItemInteractions,
    ActionInteractions,
}

impl Stream {
    const ALL: [Stream; 2] = [Stream::ItemInteractions, Stream::ActionInteractions];

    fn route(self) -> &'static str {
        match self {
            Stream::ItemInteractions => "/events",
            Stream::ActionInteractions => "/action-interactions",
        }
    }

    /// The ARN of the interaction dataset this stream feeds. A Personalize dataset ARN's
    /// resource is `dataset/<dataset group name>/<DATASET_TYPE>`.
    fn dataset_arn(self) -> &'static str {
        match self {
            Stream::ItemInteractions => {
                "arn:aws:personalize:us-east-1:123456789012:dataset/demo/INTERACTIONS"
            }
            Stream::ActionInteractions => {
                "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTION_INTERACTIONS"
            }
        }
    }

    fn schema(self) -> &'static str {
        match self {
            Stream::ItemInteractions => INTERACTIONS_SCHEMA,
            Stream::ActionInteractions => ACTION_INTERACTIONS_SCHEMA,
        }
    }

    /// The required column of that schema no member of a record fills, as a `properties`
    /// key spells it and as the schema declares it.
    fn judged_key(self) -> &'static str {
        match self {
            Stream::ItemInteractions => "numberOfRatings",
            Stream::ActionInteractions => "numberOfActions",
        }
    }

    fn judged_field(self) -> &'static str {
        match self {
            Stream::ItemInteractions => "NUMBER_OF_RATINGS",
            Stream::ActionInteractions => "NUMBER_OF_ACTIONS",
        }
    }

    /// The OPTIONAL column of that schema (an Avro union with `"null"`).
    fn optional_key(self) -> &'static str {
        match self {
            Stream::ItemInteractions => "discount",
            Stream::ActionInteractions => "channel",
        }
    }

    /// A request body carrying `records` into this stream.
    fn body(self, records: Vec<Value>) -> Value {
        match self {
            Stream::ItemInteractions => json!({
                "trackingId": TRACKING_ID,
                "sessionId": "session-1",
                "userId": "user-1",
                "eventList": records,
            }),
            Stream::ActionInteractions => json!({
                "trackingId": TRACKING_ID,
                "actionInteractions": records,
            }),
        }
    }

    /// One record of this stream, carrying only the members the model makes required plus
    /// the `properties` string the row states (absent when the row states none).
    fn record(self, properties: Option<&str>) -> Value {
        let mut record = match self {
            Stream::ItemInteractions => json!({
                "eventType": "click",
                "sentAt": 1_764_000_000.0,
                "itemId": "item-1",
            }),
            Stream::ActionInteractions => json!({
                "actionId": "action-1",
                "sessionId": "session-1",
                "timestamp": 1_764_000_000.0,
                "eventType": "Taken",
            }),
        };
        if let (Some(object), Some(properties)) = (record.as_object_mut(), properties) {
            object.insert("properties".to_string(), json!(properties));
        }
        record
    }
}

/// What the rule requires for one record, stated without the column's name so a row runs
/// for either stream's judged column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The record fits every column: HTTP 200, and the record is in the stream.
    Accepted,
    /// The judged column admits no null and the record states no value for it.
    MissingRequired,
    /// The record's value is one the judged column's declared type does not hold.
    TypeMismatch,
}

impl Outcome {
    /// The `message` of the 400 this outcome is answered with, for the column `column` in
    /// the one normal form both of its spellings fold to, or `None` for an accepted record.
    fn message(self, column: &str) -> Option<String> {
        match self {
            Outcome::Accepted => None,
            Outcome::MissingRequired => Some(format!(
                "Schema validation failed with {column}: missing required attribute"
            )),
            Outcome::TypeMismatch => Some(format!(
                "Schema validation failed with {column}: type mismatch"
            )),
        }
    }
}

/// One row: the record's `properties`, with `{key}` standing for the judged column's
/// properties key, `{field}` for the schema's own spelling of it and `{optional}` for the
/// optional column's key, and the answer the rule requires.
struct Row {
    properties: Option<&'static str>,
    outcome: Outcome,
}

/// The rows, spanning what the rule generalises over: the JSON type a value is written as,
/// the string form of a typed column's value, the published bound of the declared `int`
/// type and one value past it, the spelling the key is written in, every form a record
/// states no value in (an omitted key, an explicit `null`, no `properties` member at all),
/// and a value for the optional column beside the required one.
const ROWS: &[Row] = &[
    // A value of the declared type, written as that JSON type and as the string that
    // spells it (the form the member's own documentation writes, `{"numberOfRatings":
    // "12"}`).
    Row {
        properties: Some(r#"{"{key}":12}"#),
        outcome: Outcome::Accepted,
    },
    Row {
        properties: Some(r#"{"{key}":"12"}"#),
        outcome: Outcome::Accepted,
    },
    // The schema's own spelling of the column names the same column.
    Row {
        properties: Some(r#"{"{field}":12}"#),
        outcome: Outcome::Accepted,
    },
    // The optional column beside it, written and left explicitly null.
    Row {
        properties: Some(r#"{"{key}":12,"{optional}":"winter"}"#),
        outcome: Outcome::Accepted,
    },
    Row {
        properties: Some(r#"{"{key}":12,"{optional}":null}"#),
        outcome: Outcome::Accepted,
    },
    // The published bounds of the declared 32-bit `int`, and one value past the top.
    Row {
        properties: Some(r#"{"{key}":2147483647}"#),
        outcome: Outcome::Accepted,
    },
    Row {
        properties: Some(r#"{"{key}":-2147483648}"#),
        outcome: Outcome::Accepted,
    },
    Row {
        properties: Some(r#"{"{key}":2147483648}"#),
        outcome: Outcome::TypeMismatch,
    },
    // A value of a JSON type the column does not hold, and a string spelling no value of
    // it.
    Row {
        properties: Some(r#"{"{key}":"not a number"}"#),
        outcome: Outcome::TypeMismatch,
    },
    Row {
        properties: Some(r#"{"{key}":true}"#),
        outcome: Outcome::TypeMismatch,
    },
    Row {
        properties: Some(r#"{"{key}":12.5}"#),
        outcome: Outcome::TypeMismatch,
    },
    // Every form a record states no value for the column in.
    Row {
        properties: Some(r#"{"{optional}":"winter"}"#),
        outcome: Outcome::MissingRequired,
    },
    Row {
        properties: Some("{}"),
        outcome: Outcome::MissingRequired,
    },
    Row {
        properties: Some(r#"{"{key}":null}"#),
        outcome: Outcome::MissingRequired,
    },
    Row {
        properties: None,
        outcome: Outcome::MissingRequired,
    },
];

/// The `properties` string a row states for `stream`, with its placeholders filled in.
fn properties_of(stream: Stream, row: &Row) -> Option<String> {
    row.properties.map(|properties| {
        properties
            .replace("{key}", stream.judged_key())
            .replace("{field}", stream.judged_field())
            .replace("{optional}", stream.optional_key())
    })
}

/// The column a refusal states, in the one normal form both of its spellings fold to —
/// asked of the crate's own normalisation, so a change to it cannot leave this suite
/// asserting a stale form.
fn column_in_message(stream: Stream) -> String {
    crate::state::column_in_message(stream.judged_field())
}

/// An emulator whose tracker belongs to [`GROUP`] and whose interaction dataset carries
/// `stream`'s schema — the pair the control plane records for a group that ingests.
fn seeded(stream: Stream) -> Emulator {
    let emulator = Emulator::new();
    emulator.seed_dataset(stream.dataset_arn(), Some(stream.schema()));
    emulator.seed_tracker(Some(GROUP));
    emulator
}

/// A record of either event stream is validated against the columns of the interaction
/// dataset of its tracker's dataset group, exactly as a metadata record is validated
/// against the columns of the dataset its `datasetArn` names: a record stating no value
/// for a column the schema requires, or a value the column's declared Avro type does not
/// hold, is refused `InvalidInputException` (400) and the stream keeps nothing; a record
/// that fits every column is answered 200 and ingested with the `properties` it sent.
#[tokio::test]
async fn an_event_streams_properties_are_judged_against_its_interaction_datasets_columns() {
    for stream in Stream::ALL {
        let column = column_in_message(stream);
        for row in ROWS {
            let properties = properties_of(stream, row);
            let case = format!("{} record {properties:?}", stream.route());
            let emulator = seeded(stream);
            let reply = emulator
                .post(
                    stream.route(),
                    &stream.body(vec![stream.record(properties.as_deref())]),
                )
                .await;

            match row.outcome.message(&column) {
                None => {
                    assert_eq!(
                        (reply.status, reply.body.as_str()),
                        (200, ""),
                        "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
                        reply.status,
                        reply.error_type,
                        reply.body
                    );
                    let stored = emulator.stored_properties(stream);
                    let expected: Vec<Option<Value>> = vec![properties
                        .as_deref()
                        .map(|properties| serde_json::from_str(properties).expect("valid JSON"))];
                    assert_eq!(
                        stored, expected,
                        "case {case:?}: an accepted record is ingested with the properties it \
                         sent, got {stored:?}"
                    );
                }
                Some(expected) => {
                    assert_eq!(
                        (reply.status, reply.error_type.as_str()),
                        (400, "InvalidInputException"),
                        "case {case:?}: expected HTTP 400 InvalidInputException, got {} {:?} {:?}",
                        reply.status,
                        reply.error_type,
                        reply.body
                    );
                    assert_eq!(
                        reply.message(),
                        expected,
                        "case {case:?}: expected the message {expected:?}, got {:?}",
                        reply.body
                    );
                    let stored = emulator.stored_properties(stream);
                    assert!(
                        stored.is_empty(),
                        "case {case:?}: a refused batch ingests nothing, got {stored:?}"
                    );
                }
            }
        }
    }
}

/// The batch has ONE status, so a batch carrying one record that does not fit the dataset's
/// columns ingests none of the batch — whichever position that record takes in it.
#[tokio::test]
async fn a_batch_with_one_record_that_does_not_fit_the_columns_ingests_none_of_it() {
    for stream in Stream::ALL {
        let good = properties_of(
            stream,
            &Row {
                properties: Some(r#"{"{key}":12}"#),
                outcome: Outcome::Accepted,
            },
        )
        .expect("the row states properties");
        let bad = properties_of(
            stream,
            &Row {
                properties: Some(r#"{"{key}":"not a number"}"#),
                outcome: Outcome::TypeMismatch,
            },
        )
        .expect("the row states properties");

        for position in 0..3usize {
            let case = format!("{} batch with the unusable record at {position}", stream.route());
            let records: Vec<Value> = (0..3usize)
                .map(|index| {
                    stream.record(Some(if index == position {
                        bad.as_str()
                    } else {
                        good.as_str()
                    }))
                })
                .collect();
            let emulator = seeded(stream);
            let reply = emulator.post(stream.route(), &stream.body(records)).await;

            assert_eq!(
                (reply.status, reply.error_type.as_str()),
                (400, "InvalidInputException"),
                "case {case:?}: expected HTTP 400 InvalidInputException, got {} {:?} {:?}",
                reply.status,
                reply.error_type,
                reply.body
            );
            assert_eq!(
                reply.message(),
                format!(
                    "Schema validation failed with {}: type mismatch",
                    column_in_message(stream)
                ),
                "case {case:?}: expected the type-mismatch refusal, got {:?}",
                reply.body
            );
            let stored = emulator.stored_properties(stream);
            assert!(
                stored.is_empty(),
                "case {case:?}: a batch with one unusable record stores none of it, got {stored:?}"
            );
        }
    }
}

/// The columns an event-stream record states in its OWN MEMBERS — the user, the session,
/// the kind of event, its instant, the entity it is about, its value, the recommendation it
/// answered, the impression it was shown in, the attribution source it carries and the
/// event's own id — are filled from those members, so a schema declaring EVERY one of them
/// required asks a `properties` map for none of them: a record carrying no `properties` at
/// all is ingested, under the event id the call settled on — the caller's own, or the
/// generated one a record that sent none is stamped with.
#[tokio::test]
async fn the_columns_a_record_states_in_its_own_members_are_asked_of_no_properties_map() {
    // Every column a schema can declare that one of the two records' members fills,
    // declared required (a bare Avro type name admits no null) — including the ones the
    // other stream's record has no member for, which is why each stream gets its own list.
    // The members are those of the record's own shape beside `properties`, plus the ones
    // the call carries for it (`smithy_query(query="shape", shape="Event")` /
    // `shape="ActionInteraction"`, and `shape="PutEventsRequest"` for the user and the
    // session of the whole call).
    let member_columns: [(Stream, &[&str]); 2] = [
        (
            Stream::ItemInteractions,
            &[
                "USER_ID",
                "SESSION_ID",
                "EVENT_TYPE",
                "TIMESTAMP",
                "ITEM_ID",
                "EVENT_VALUE",
                "RECOMMENDATION_ID",
                "IMPRESSION",
                "EVENT_ATTRIBUTION_SOURCE",
                "EVENT_ID",
            ],
        ),
        (
            Stream::ActionInteractions,
            &[
                "USER_ID",
                "SESSION_ID",
                "EVENT_TYPE",
                "TIMESTAMP",
                "ACTION_ID",
                "RECOMMENDATION_ID",
                "IMPRESSION",
                "EVENT_ID",
            ],
        ),
    ];

    for (stream, columns) in member_columns {
        let fields: Vec<String> = columns
            .iter()
            .map(|column| format!(r#"{{"name":"{column}","type":"string"}}"#))
            .collect();
        let schema = format!(
            r#"{{"type":"record","name":"Interactions",
            "namespace":"com.amazonaws.personalize.schema","fields":[{}],"version":"1.0"}}"#,
            fields.join(",")
        );
        for sends_the_event_id in [false, true] {
            let case = format!(
                "{} against {columns:?}, record sending the event id: {sends_the_event_id}",
                stream.route()
            );
            let emulator = Emulator::new();
            emulator.seed_dataset(stream.dataset_arn(), Some(&schema));
            emulator.seed_tracker(Some(GROUP));

            let reply = emulator
                .post(
                    stream.route(),
                    &stream.body(vec![record_stating_the_event_id(stream, sends_the_event_id)]),
                )
                .await;
            assert_eq!(
                (reply.status, reply.body.as_str()),
                (200, ""),
                "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
                reply.status,
                reply.error_type,
                reply.body
            );
            // One record is ingested, under the id the call settled on: the helper reads the
            // stream the push went to, so it states the count as well as the id.
            assert_ingested_under_the_settled_event_id(&emulator, stream, sends_the_event_id, &case);
        }
    }
}

/// The columns a record of `stream` states in its own members that a `properties` map may
/// still write a key for: the member columns no reserved keyword covers
/// ([`crate::state::RESERVED_PROPERTY_KEYS`] refuses a key naming one of the six it
/// reserves before any column is read), paired as a properties key spells the column and as
/// a schema declares it.
///
/// `Event` carries the item and the event value as members of its own
/// (`smithy_query(query="shape", shape="Event")`: `itemId` "corresponds to the `ITEM_ID`
/// field", `eventValue` "corresponds to the `EVENT_VALUE` field"); `ActionInteraction`
/// carries the action (`actionId` "corresponds to the `ACTION_ID` field"); and both carry
/// the event's own id (`eventId`, "An ID associated with the event").
fn member_columns_a_properties_map_may_write(
    stream: Stream,
) -> &'static [(&'static str, &'static str)] {
    match stream {
        Stream::ItemInteractions => &[
            ("itemId", "ITEM_ID"),
            ("eventValue", "EVENT_VALUE"),
            // `Event` carries the metric attribution too (`metricAttribution`, whose
            // `eventAttributionSource` is "The source of the event, such as a third
            // party").
            ("eventAttributionSource", "EVENT_ATTRIBUTION_SOURCE"),
            // Either record carries the event's own id (`eventId`, "An ID associated with
            // the event").
            ("eventId", "EVENT_ID"),
        ],
        Stream::ActionInteractions => &[("actionId", "ACTION_ID"), ("eventId", "EVENT_ID")],
    }
}

/// A schema document declaring ONE column, so the answer a record gets is the answer that
/// column gave: the field `field` with the `type` member `declared_type`, written as the
/// control plane records a schema.
fn schema_of_one_column(stream: Stream, field: &str, declared_type: &str) -> String {
    let record = match stream {
        Stream::ItemInteractions => "Interactions",
        Stream::ActionInteractions => "ActionInteractions",
    };
    format!(
        r#"{{"type":"record","name":"{record}","namespace":"com.amazonaws.personalize.schema",
        "fields":[{{"name":"{field}","type":{declared_type}}}],"version":"1.0"}}"#
    )
}

/// One row of the member-column table: the Avro `type` the column is declared with, what
/// the record's `properties` write for it (`{key}` stands for the properties spelling of
/// the column's name and `{field}` for the schema's own spelling), and the answer the rule
/// requires.
struct MemberColumnRow {
    declared_type: &'static str,
    properties: Option<&'static str>,
    outcome: Outcome,
}

/// The rows, spanning both halves of the exemption: the forms a record states NO value for
/// such a column in (no `properties` member at all, an empty map, an explicit `null`),
/// which the exemption admits however the column is declared; and the JSON type of a value
/// the record DOES write for it, which the exemption does not touch — spanning the declared
/// type (a string type, an integer type, a union with `"null"`), the JSON type written and
/// the spelling the key is written in.
const MEMBER_COLUMN_ROWS: &[MemberColumnRow] = &[
    // The exemption: Amazon Personalize fills the column from the record's own member, so
    // the properties map is never asked for it, even declared with a type admitting no
    // null.
    MemberColumnRow {
        declared_type: r#""string""#,
        properties: None,
        outcome: Outcome::Accepted,
    },
    MemberColumnRow {
        declared_type: r#""string""#,
        properties: Some("{}"),
        outcome: Outcome::Accepted,
    },
    MemberColumnRow {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":null}"#),
        outcome: Outcome::Accepted,
    },
    MemberColumnRow {
        declared_type: r#""long""#,
        properties: Some(r#"{"{field}":null}"#),
        outcome: Outcome::Accepted,
    },
    // Its bound: a value the record does write for the column is a value OF that column,
    // so the type rule is asked of it like any other column's value.
    MemberColumnRow {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":"other"}"#),
        outcome: Outcome::Accepted,
    },
    MemberColumnRow {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":"other"}"#),
        outcome: Outcome::Accepted,
    },
    MemberColumnRow {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: Outcome::TypeMismatch,
    },
    MemberColumnRow {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":true}"#),
        outcome: Outcome::TypeMismatch,
    },
    MemberColumnRow {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":1700000000}"#),
        outcome: Outcome::Accepted,
    },
    MemberColumnRow {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":"other"}"#),
        outcome: Outcome::TypeMismatch,
    },
    MemberColumnRow {
        declared_type: r#"["null","string"]"#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: Outcome::TypeMismatch,
    },
];

/// The exemption those member columns carry is from the REQUIRED-value rule only: leaving
/// one out of a `properties` map is not leaving it unset, but a key the map does write for
/// one states a value OF that column, so it is checked against the column's declared Avro
/// type like any other value — a JSON type the type does not hold is
/// `InvalidInputException` (400) and the stream keeps nothing.
#[tokio::test]
async fn a_value_written_for_a_column_the_record_states_in_its_members_is_still_type_checked() {
    for stream in Stream::ALL {
        for (key, field) in member_columns_a_properties_map_may_write(stream) {
            let column = crate::state::column_in_message(field);
            for row in MEMBER_COLUMN_ROWS {
                let properties = row.properties.map(|properties| {
                    properties.replace("{key}", key).replace("{field}", field)
                });
                let case = format!(
                    "{} column {field} declared {} record {properties:?}",
                    stream.route(),
                    row.declared_type
                );
                let emulator = Emulator::new();
                emulator.seed_dataset(
                    stream.dataset_arn(),
                    Some(&schema_of_one_column(stream, field, row.declared_type)),
                );
                emulator.seed_tracker(Some(GROUP));

                let reply = emulator
                    .post(
                        stream.route(),
                        &stream.body(vec![stream.record(properties.as_deref())]),
                    )
                    .await;

                match row.outcome.message(&column) {
                    None => {
                        assert_eq!(
                            (reply.status, reply.body.as_str()),
                            (200, ""),
                            "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
                            reply.status,
                            reply.error_type,
                            reply.body
                        );
                        let stored = emulator.stored_properties(stream);
                        let expected: Vec<Option<Value>> = vec![properties.as_deref().map(
                            |properties| serde_json::from_str(properties).expect("valid JSON"),
                        )];
                        assert_eq!(
                            stored, expected,
                            "case {case:?}: a record that fits the column is ingested with the \
                             properties it sent, got {stored:?}"
                        );
                    }
                    Some(expected) => {
                        assert_eq!(
                            (reply.status, reply.error_type.as_str()),
                            (400, "InvalidInputException"),
                            "case {case:?}: expected HTTP 400 InvalidInputException, got {} {:?} \
                             {:?}",
                            reply.status,
                            reply.error_type,
                            reply.body
                        );
                        assert_eq!(
                            reply.message(),
                            expected,
                            "case {case:?}: expected the message {expected:?}, got {:?}",
                            reply.body
                        );
                        let stored = emulator.stored_properties(stream);
                        assert!(
                            stored.is_empty(),
                            "case {case:?}: a refused batch ingests nothing, got {stored:?}"
                        );
                    }
                }
            }
        }
    }
}

/// The bound of the rule, the same one the metadata puts keep: a stream whose columns this
/// store was never told constrains nothing. A tracker registered with no dataset group, a
/// group holding no dataset of the stream's own type, and a dataset registered without a
/// schema each check a record against NO columns — so a record that the seeded schema would
/// have refused is ingested.
///
/// Two of those three seeds leave the action-interaction stream with no Action interactions
/// dataset behind its tracking id, which is what makes that stream ingestible at all
/// (`crate::state::EventTracker::ingests_action_interactions`), so for that stream they are
/// the capability refusal rather than an unconstrained record — the rows state which, and
/// `action_interactions_capability` is where that refusal is pinned.
#[tokio::test]
async fn a_stream_whose_columns_are_unknown_judges_no_record() {
    for stream in Stream::ALL {
        // Each row seeds one of the three ways the columns are unknown, over a store that
        // otherwise looks exactly like the seeded one, and states whether the stream's own
        // interaction dataset is registered for the tracker's group after it.
        type Seed = fn(&Emulator, Stream);
        let unknown: [(&str, Seed, bool); 3] = [
            ("a tracker registered with no dataset group", |emulator, stream| {
                emulator.seed_dataset(stream.dataset_arn(), Some(stream.schema()));
                emulator.seed_tracker(None);
            }, false),
            ("a group holding no dataset of the stream's type", |emulator, stream| {
                // The group's dataset of ANOTHER type, carrying the schema the stream's own
                // dataset would have carried: a record of this stream is no record of it.
                emulator.seed_dataset(
                    "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ITEMS",
                    Some(stream.schema()),
                );
                emulator.seed_tracker(Some(GROUP));
            }, false),
            ("a dataset registered without a schema", |emulator, stream| {
                emulator.seed_dataset(stream.dataset_arn(), None);
                emulator.seed_tracker(Some(GROUP));
            }, true),
        ];

        for (label, seed, own_dataset_stands_behind_the_tracker) in unknown {
            let case = format!("{} with {label}", stream.route());
            let emulator = Emulator::new();
            seed(&emulator, stream);

            if stream == Stream::ActionInteractions && !own_dataset_stands_behind_the_tracker {
                let reply = emulator
                    .post(stream.route(), &stream.body(vec![stream.record(None)]))
                    .await;
                assert_eq!(
                    (reply.status, reply.message().as_str()),
                    (400, "ActionInteractions is not supported."),
                    "case {case:?}: expected the capability refusal, got {} {:?} {:?}",
                    reply.status,
                    reply.error_type,
                    reply.body
                );
                assert!(
                    emulator.stored_properties(stream).is_empty(),
                    "case {case:?}: a refused call must persist nothing, got {:?}",
                    emulator.stored_properties(stream)
                );
                continue;
            }

            let reply = emulator
                .post(stream.route(), &stream.body(vec![stream.record(None)]))
                .await;
            assert_eq!(
                (reply.status, reply.body.as_str()),
                (200, ""),
                "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
                reply.status,
                reply.error_type,
                reply.body
            );
            assert_eq!(
                emulator.stored_properties(stream).len(),
                1,
                "case {case:?}: a record checked against no columns is ingested, got {:?}",
                emulator.stored_properties(stream)
            );
        }
    }
}

/// A dataset of another group is not this group's dataset: the tracker's group and the
/// dataset's own ARN have to name ONE group, so a schema recorded for a dataset of a
/// different group judges nothing here.
#[tokio::test]
async fn a_dataset_of_another_group_judges_no_record_of_this_groups_stream() {
    for stream in Stream::ALL {
        let elsewhere = stream.dataset_arn().replace("dataset/demo/", "dataset/other/");
        let case = format!("{} against the dataset {elsewhere}", stream.route());
        let emulator = Emulator::new();
        emulator.seed_dataset(&elsewhere, Some(stream.schema()));
        // The tracker's OWN group holds the stream's dataset too, registered without a
        // schema: that is what the action-interaction stream is ingestible through at all,
        // and a dataset without a schema declares no column, so the only columns anywhere
        // in the store are the other group's.
        emulator.seed_dataset(stream.dataset_arn(), None);
        emulator.seed_tracker(Some(GROUP));

        let reply = emulator
            .post(stream.route(), &stream.body(vec![stream.record(None)]))
            .await;
        assert_eq!(
            (reply.status, reply.body.as_str()),
            (200, ""),
            "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
            reply.status,
            reply.error_type,
            reply.body
        );
        assert_eq!(
            emulator.stored_properties(stream).len(),
            1,
            "case {case:?}: a record checked against no columns is ingested, got {:?}",
            emulator.stored_properties(stream)
        );
    }
}

/// The attribution source an item-interaction record states, written as a value of the
/// member the model requires of `MetricAttribution` — any printable text is one
/// (`smithy_query(query="shape", shape="MetricAttribution")`: `eventAttributionSource`,
/// length 0..1024, pattern `^[\x20-\x7E]*[\x21-\x7E]+[\x20-\x7E]*$`).
const ATTRIBUTION_SOURCE: &str = "thirdPartyAdNetwork";

/// Every name a schema can declare a metric-attribution column of an interaction dataset
/// under, and whether an item-interaction record states that column in a member of its own:
/// the attribution SOURCE is the value `Event` carries (`metricAttribution`, "Contains
/// information about the metric attribution associated with an event", whose one member
/// `eventAttributionSource` is "The source of the event, such as a third party" —
/// `smithy_query(query="shape", shape="Event")` and `smithy_query(query="shape",
/// shape="MetricAttribution")`), so a column named after it is filled from the record;
/// a column named after the STRUCTURE carrying it is no value the record states, so it is
/// asked of the properties map like any other column. Each name is written in the schema's
/// own spelling and in the camel case a `properties` key would use, which are two spellings
/// of one field name.
const ATTRIBUTION_COLUMNS: [(&str, bool); 4] = [
    ("EVENT_ATTRIBUTION_SOURCE", true),
    ("eventAttributionSource", true),
    ("METRIC_ATTRIBUTION", false),
    ("metricAttribution", false),
];

/// An item-interaction record states the attribution SOURCE in a member of its own, so a
/// column of its dataset named after that member is filled from the record and asked of no
/// `properties` map, in whichever spelling the schema declares it and whether or not the
/// record sends the attribution: such a record is answered 200 and ingested, with the
/// attribution it sent persisted.
///
/// The bounds of the same rule, both refused `InvalidInputException` (400) with nothing
/// ingested: a column named after the STRUCTURE that carries the source is a column no
/// member of the record states a value for, and `ActionInteraction` carries no attribution
/// at all, so neither spelling is exempt for the action-interaction stream.
#[tokio::test]
async fn the_metric_attribution_column_is_asked_of_no_item_interaction_properties_map() {
    for stream in Stream::ALL {
        for (column, states_the_column) in ATTRIBUTION_COLUMNS {
            // Only the item-interaction record HAS the member, so only it can send one,
            // and only its dataset's column is filled from that member.
            let exempt = states_the_column && stream == Stream::ItemInteractions;
            let sends_attribution: &[bool] = match stream {
                Stream::ItemInteractions => &[false, true],
                Stream::ActionInteractions => &[false],
            };
            for &sends in sends_attribution {
                let case = format!(
                    "{} against the required column {column}, record sending the attribution: \
                     {sends}",
                    stream.route()
                );
                let emulator = Emulator::new();
                // Declared with a bare Avro type name, which admits no null: the column
                // requires a value of every record unless the record states it elsewhere.
                emulator.seed_dataset(
                    stream.dataset_arn(),
                    Some(&schema_of_one_column(stream, column, r#""string""#)),
                );
                emulator.seed_tracker(Some(GROUP));

                let mut record = stream.record(None);
                if sends {
                    record
                        .as_object_mut()
                        .expect("the record is a JSON object")
                        .insert(
                            "metricAttribution".to_string(),
                            json!({ "eventAttributionSource": ATTRIBUTION_SOURCE }),
                        );
                }
                let reply = emulator.post(stream.route(), &stream.body(vec![record])).await;

                if exempt {
                    assert_eq!(
                        (reply.status, reply.body.as_str()),
                        (200, ""),
                        "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
                        reply.status,
                        reply.error_type,
                        reply.body
                    );
                    let stored = emulator.stored_attribution_sources();
                    let expected = vec![sends.then(|| ATTRIBUTION_SOURCE.to_string())];
                    assert_eq!(
                        stored, expected,
                        "case {case:?}: the record is ingested with the attribution it sent, got \
                         {stored:?}"
                    );
                } else {
                    assert_eq!(
                        (reply.status, reply.error_type.as_str()),
                        (400, "InvalidInputException"),
                        "case {case:?}: expected HTTP 400 InvalidInputException, got {} {:?} {:?}",
                        reply.status,
                        reply.error_type,
                        reply.body
                    );
                    let expected = format!(
                        "Schema validation failed with {}: missing required attribute",
                        crate::state::column_in_message(column)
                    );
                    assert_eq!(
                        reply.message(),
                        expected,
                        "case {case:?}: expected the message {expected:?}, got {:?}",
                        reply.body
                    );
                    let stored = emulator.stored_properties(stream);
                    assert!(
                        stored.is_empty(),
                        "case {case:?}: a refused batch ingests nothing, got {stored:?}"
                    );
                }
            }
        }
    }
}

/// The event id a record states in its own `eventId` member, written as a value the member
/// admits (`smithy_query(query="shape", shape="ActionInteraction")`: `eventId`, a string of
/// length 1..256).
const SENT_EVENT_ID: &str = "event-1";

/// The bounds the model puts on the id a record is ingested under, which a generated one
/// keeps too (`ActionInteraction$eventId` / `Event$eventId`, length 1..256).
const EVENT_ID_LENGTH: std::ops::RangeInclusive<usize> = 1..=256;

/// Every spelling a schema can declare the event-id column of an interaction dataset under:
/// the schema's own and the camel case a `properties` key would use, two spellings of one
/// field name ([`crate::state::names_same_field`]).
const EVENT_ID_COLUMNS: [&str; 2] = ["EVENT_ID", "eventId"];

/// One record of `stream`, stating the event's own id in the member the model carries it in
/// when `sends` and leaving that member out otherwise — the two ways a caller leaves the
/// event-id column of its dataset to be filled.
fn record_stating_the_event_id(stream: Stream, sends: bool) -> Value {
    let mut record = stream.record(None);
    if sends {
        record
            .as_object_mut()
            .expect("the record is a JSON object")
            .insert("eventId".to_string(), json!(SENT_EVENT_ID));
    }
    record
}

/// The id the one ingested record of `stream` is held under: the caller's own when the
/// record `sends` one, otherwise a generated id the member admits (`Event$eventId` /
/// `ActionInteraction$eventId`, length 1..256) and which is therefore not the sent one.
fn assert_ingested_under_the_settled_event_id(
    emulator: &Emulator,
    stream: Stream,
    sends: bool,
    case: &str,
) {
    let stored = emulator.stored_event_ids(stream);
    if sends {
        assert_eq!(
            stored,
            vec![SENT_EVENT_ID.to_string()],
            "case {case:?}: the record is ingested under the id it sent, got {stored:?}"
        );
    } else {
        assert_eq!(
            stored.len(),
            1,
            "case {case:?}: the record is ingested, got {stored:?}"
        );
        assert!(
            EVENT_ID_LENGTH.contains(&stored[0].len()) && stored[0] != SENT_EVENT_ID,
            "case {case:?}: expected a generated event id the member admits, got {stored:?}"
        );
    }
}

/// Either stream's record states the event's id in a member of its own, so a column of its
/// dataset named after that member is filled from the record and asked of no `properties`
/// map, in whichever spelling the schema declares it — and whether or not the caller sent
/// an id, since a record that sent none is stamped with a generated one ("If an event ID is
/// not provided, Amazon Personalize generates a unique ID for the event"), which is just as
/// much a value the service fills the column from.
///
/// So such a record is answered 200 and ingested, under the id the call settled on.
#[tokio::test]
async fn the_event_id_column_is_asked_of_no_properties_map() {
    for stream in Stream::ALL {
        for column in EVENT_ID_COLUMNS {
            for sends in [false, true] {
                let case = format!(
                    "{} against the required column {column}, record sending the event id: \
                     {sends}",
                    stream.route()
                );
                let emulator = Emulator::new();
                // Declared with a bare Avro type name, which admits no null: the column
                // requires a value of every record unless the record states it elsewhere.
                emulator.seed_dataset(
                    stream.dataset_arn(),
                    Some(&schema_of_one_column(stream, column, r#""string""#)),
                );
                emulator.seed_tracker(Some(GROUP));

                let reply = emulator
                    .post(
                        stream.route(),
                        &stream.body(vec![record_stating_the_event_id(stream, sends)]),
                    )
                    .await;

                assert_eq!(
                    (reply.status, reply.body.as_str()),
                    (200, ""),
                    "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
                    reply.status,
                    reply.error_type,
                    reply.body
                );
                assert_ingested_under_the_settled_event_id(&emulator, stream, sends, &case);
            }
        }
    }
}

/// The spelling a dataset's schema declares the field a reserved `properties` keyword names
/// in: the upper-snake form of the keyword (`userId` becomes `USER_ID`), which is how a
/// Personalize interactions schema writes its fields and which
/// [`crate::state::names_same_field`] folds to the same field as the keyword itself.
fn schema_field_of(keyword: &str) -> String {
    let mut field = String::new();
    for character in keyword.chars() {
        if character.is_ascii_uppercase() && !field.is_empty() {
            field.push('_');
        }
        field.push(character.to_ascii_uppercase());
    }
    field
}

/// Both halves of the reserved-keyword rule read ONE statement of which keys are reserved,
/// so they agree for EVERY keyword of it, in either stream: a `properties` map carrying a
/// key that names a reserved keyword is refused `InvalidInputException` (400) with the
/// service's own sentence, and a column of the dataset named after that same keyword — which
/// the record states in a member of its own, which is why the keyword is reserved — is
/// filled from the record and asked of no properties map, so a record sending no properties
/// at all is answered 200 and ingested however that column is declared.
///
/// The cases are driven from [`crate::state::RESERVED_PROPERTY_KEYS`] itself rather than
/// from a list written out here, so a keyword added to or removed from the reserved set is
/// carried into both halves by this suite as well: a column named after a reserved keyword
/// can never be simultaneously required of a properties map and forbidden in one.
#[tokio::test]
async fn a_column_named_by_a_reserved_keyword_is_asked_of_no_properties_map_in_either_stream() {
    for stream in Stream::ALL {
        for keyword in crate::state::RESERVED_PROPERTY_KEYS {
            let field = schema_field_of(keyword);
            assert!(
                crate::state::names_same_field(keyword, &field),
                "case {keyword:?}: expected {field:?} to be another spelling of it"
            );

            // The exempting half, spanning the spelling the schema declares the column in
            // and the Avro type it declares (a bare type name admits no null, so the column
            // requires a value of every record that does not state it elsewhere).
            for column in [keyword.to_string(), field.clone()] {
                for declared_type in [r#""string""#, r#""long""#] {
                    let case = format!(
                        "{} against the required column {column} declared {declared_type}",
                        stream.route()
                    );
                    let emulator = Emulator::new();
                    emulator.seed_dataset(
                        stream.dataset_arn(),
                        Some(&schema_of_one_column(stream, &column, declared_type)),
                    );
                    emulator.seed_tracker(Some(GROUP));

                    let reply = emulator
                        .post(stream.route(), &stream.body(vec![stream.record(None)]))
                        .await;

                    assert_eq!(
                        (reply.status, reply.body.as_str()),
                        (200, ""),
                        "case {case:?}: expected HTTP 200 with an empty body, got {} {:?} {:?}",
                        reply.status,
                        reply.error_type,
                        reply.body
                    );
                    let stored = emulator.stored_properties(stream);
                    assert_eq!(
                        stored,
                        vec![None],
                        "case {case:?}: expected one record ingested carrying no properties, \
                         got {stored:?}"
                    );
                }
            }

            // The forbidding half, in both spellings of that one field.
            for key in [keyword.to_string(), field.clone()] {
                let case = format!("{} properties keyed {key:?}", stream.route());
                let emulator = Emulator::new();
                emulator.seed_dataset(
                    stream.dataset_arn(),
                    Some(&schema_of_one_column(stream, &field, r#""string""#)),
                );
                emulator.seed_tracker(Some(GROUP));

                let properties = format!(r#"{{"{key}":"a value"}}"#);
                let reply = emulator
                    .post(
                        stream.route(),
                        &stream.body(vec![stream.record(Some(&properties))]),
                    )
                    .await;

                assert_eq!(
                    (reply.status, reply.error_type.as_str(), reply.message()),
                    (
                        400,
                        "InvalidInputException",
                        crate::state::reserved_property_key_message(keyword)
                    ),
                    "case {case:?}: expected the reserved-keyword refusal, got {reply:?}"
                );
                let stored = emulator.stored_properties(stream);
                assert!(
                    stored.is_empty(),
                    "case {case:?}: a refused batch ingests nothing, got {stored:?}"
                );
            }
        }
    }
}
