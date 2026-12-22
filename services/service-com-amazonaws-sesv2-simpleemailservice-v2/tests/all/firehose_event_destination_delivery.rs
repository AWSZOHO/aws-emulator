// SPDX-License-Identifier: CC0-1.0

//! A configuration set's Kinesis Data Firehose event destination MOVES DATA: a message sent
//! through that set lands its email events as records on the stream the destination names,
//! and the stream's own Amazon S3 destination then writes them as objects a client reads
//! back.
//!
//! Two halves of one rule, each asserted over its own table of rows.
//!
//! 1. **WHICH destinations an event reaches.** For each event an accepted message produces,
//!    every event destination of the set the message named that is `Enabled` and whose
//!    `MatchingEventTypes` names that event's type receives one notification of it, and every
//!    other destination receives nothing. A `KinesisFirehoseDestination` receives it as a
//!    record put on the stream its `DeliveryStreamArn` names ("You can use Amazon Kinesis Data
//!    Firehose to stream data to other services, such as Amazon S3" —
//!    `KinesisFirehoseDestination`), so what a client finally observes is the stream's
//!    delivered object, not an answer this service made up about it.
//! 2. **HOW MANY of them the stream delivers.** Every such record is delivered to the stream's
//!    own destination with every record its buffer held on a line of its own, so a consumer
//!    reads exactly one event document per event — whatever buffering interval the stream was
//!    created with and however many records one flush carried.
//!    `BufferingHints$IntervalInSeconds` is "buffer incoming data for the specified period of
//!    time, in seconds, before delivering it to the destination" (0..900), beside
//!    `BufferingHints$SizeInMBs` (1..128) —
//!    `smithy_query(query="shape",shape="BufferingHints",model_path="services/service-com-amazonaws-firehose-firehose-20150804/smithy-model/com-amazonaws-firehose-firehose-20150804.json")`.
//!    So the hints decide WHEN a buffer is flushed, and therefore how many records one
//!    delivered object carries — never WHICH events are published, nor how many of them.
//!
//! The rows of the first table differ along what that half generalises over: which event types
//! the destination matches (the acceptance alone, the acceptance with the delivery, a failure
//! alone), what the recipient of the message does with it (an ordinary mailbox, which takes it,
//! and the mailbox simulator's bounce address, which refuses it permanently), how many messages
//! are sent through the set, and whether the destination is enabled at all. Every row asserts
//! the records the destination must receive AND that it received no record of an event type it
//! does not match, so no row can pass by publishing everything.
//!
//! The rows of the second differ along the buffering the stream was created with (the published
//! minimum of each range, intervals that hold every one of a row's sends in a single buffer, and
//! the published maximum buffer size) and how many messages the set carries inside that interval.
//! What a row does NOT assert is HOW the stream grouped those records into objects: which buffer
//! a record rode is the stream's own choice, and the hints are "treated as hints, and therefore
//! Firehose might choose to use different values when it is optimal" (`BufferingHints`).
//!
//! The flow spans four services over ONE engine — SESv2 for the identity, the set, the
//! destination and the sends, IAM for the roles the publish and the delivery are made under,
//! Firehose for the stream, and Amazon S3 for the objects — mounted here beside the three peers
//! that share SESv2's signing name, through the harness this crate's sibling suite
//! [`super::firehose_event_destination_setup_across_services`] states once. It lives in this
//! crate's test target rather than in the router's because it needs those services and no others,
//! and the router's one target links every service crate of the workspace, whose compiled code
//! has to stay inside the x86-64 link budget a release is refused past.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::firehose_event_destination_setup_across_services::{
    create_bucket, create_role, elements, emulator, firehose_ok, iam_ok, request_to, send,
    sesv2_ok, REGION,
};
use crate::send_sandbox_destination_gate::given_production_access;

/// The bucket every stream here delivers into.
const BUCKET: &str = "ses-event-publication";

/// The role Firehose assumes to write a delivered object into that bucket, and the service
/// principal that assumes it.
const DELIVERY_ROLE: &str = "ses-firehose-delivery";
const FIREHOSE_PRINCIPAL: &str = "firehose.amazonaws.com";

/// The role SESv2 sends a configuration set's events under
/// (`KinesisFirehoseDestination$IamRoleArn`), and the service principal that assumes it.
const PUBLISHING_ROLE: &str = "ses-event-publishing";
const SES_PRINCIPAL: &str = "ses.amazonaws.com";

/// The verified sending identity every message below is sent from, and an address inside it.
const IDENTITY: &str = "publication.example.com";
const SENDER: &str = "events@publication.example.com";

/// The mailbox simulator's address for a recipient that refuses a message permanently:
/// "bounce@simulator.amazonses.com" is answered by SES itself, which is what makes the failure
/// deterministic.
const BOUNCE_MAILBOX: &str = "bounce@simulator.amazonses.com";

/// The permissions each role needs: the record write into the stream
/// (`KinesisFirehoseDestination$IamRoleArn`, the role SES "uses to send email events to the
/// Amazon Kinesis Data Firehose stream") and the object write the delivery itself makes.
const ROLE_POLICY: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"#,
    r#"["firehose:PutRecord","firehose:PutRecordBatch","s3:PutObject"],"Resource":"*"}]}"#
);

/// The event type every destination of the buffering table matches, and the spelling the
/// published document carries for it: `EventType`'s `SEND` is published as `Send`.
const MATCHED_EVENT_TYPE: &str = "SEND";
const PUBLISHED_EVENT_TYPE: &str = "Send";

/// How long a condition the clock owes is waited for before a case fails: far longer than the
/// longest interval any row below buffers for, the span a stream takes to become `ACTIVE` and
/// the span an identity takes to verify together, so a loaded machine does not fail a case the
/// clock would have served.
const SETTLE_DEADLINE: Duration = Duration::from_secs(180);

/// How often a condition is re-read while waiting for it.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row of the publication table: the destination's matching event types, what is sent
/// through the set, and the records the destination must then receive.
struct PublicationRow {
    case: &'static str,
    /// Names this row's stream, prefix, configuration set and destination, so no row reads
    /// another's records.
    slug: &'static str,
    /// `EventDestinationDefinition$MatchingEventTypes`.
    matching_event_types: &'static [&'static str],
    /// `EventDestinationDefinition$Enabled`.
    enabled: bool,
    /// One recipient per message the row sends through the set.
    recipients: &'static [&'static str],
    /// The `eventType` of each record the destination must receive, ascending — the published
    /// spelling of an event, which is not the modelled `EventType` value (`SEND` -> `Send`).
    expected: &'static [&'static str],
}

const PUBLICATION_ROWS: &[PublicationRow] = &[
    PublicationRow {
        case: "two messages through a destination matching the acceptance",
        slug: "fh-send",
        matching_event_types: &["SEND"],
        enabled: true,
        recipients: &["first@example.net", "second@example.net"],
        expected: &["Send", "Send"],
    },
    PublicationRow {
        case: "one message through a destination matching the acceptance and the delivery",
        slug: "fh-send-delivery",
        matching_event_types: &["SEND", "DELIVERY"],
        enabled: true,
        recipients: &["third@example.net"],
        expected: &["Delivery", "Send"],
    },
    PublicationRow {
        case: "one message to a mailbox that refuses it, matching the failure alone",
        slug: "fh-bounce",
        matching_event_types: &["BOUNCE"],
        enabled: true,
        recipients: &[BOUNCE_MAILBOX],
        expected: &["Bounce"],
    },
    PublicationRow {
        case: "a destination that is off, matching the acceptance",
        slug: "fh-off",
        matching_event_types: &["SEND"],
        enabled: false,
        recipients: &["fourth@example.net"],
        expected: &[],
    },
];

/// One row of the buffering table: the buffering the stream was created with, and how many
/// messages the set carries inside that buffering interval.
struct BufferingRow {
    case: &'static str,
    /// Names this row's stream, prefix, configuration set and destination.
    slug: &'static str,
    /// `BufferingHints$IntervalInSeconds`, whose published range is 0..900.
    interval_in_seconds: u32,
    /// `BufferingHints$SizeInMBs`, whose published range is 1..128. No row's records come
    /// anywhere near it, so the interval is what flushes every buffer here.
    size_in_mibs: u32,
    /// One message per recipient, all sent through this row's set back to back — so they fall
    /// inside one buffering interval of it.
    recipients: &'static [&'static str],
}

const BUFFERING_ROWS: &[BufferingRow] = &[
    BufferingRow {
        case: "two sends inside the interval of a one-second buffer",
        slug: "fhb-one-second",
        interval_in_seconds: 1,
        size_in_mibs: 1,
        recipients: &["first@example.net", "second@example.net"],
    },
    BufferingRow {
        case: "two sends into a stream buffering for the shortest interval the hints admit",
        slug: "fhb-no-interval",
        interval_in_seconds: 0,
        size_in_mibs: 1,
        recipients: &["third@example.net", "fourth@example.net"],
    },
    BufferingRow {
        case: "three sends inside one longer interval, under the largest buffer size",
        slug: "fhb-three-in-one",
        interval_in_seconds: 5,
        size_in_mibs: 128,
        recipients: &[
            "fifth@example.net",
            "sixth@example.net",
            "seventh@example.net",
        ],
    },
    BufferingRow {
        case: "a single send inside a multi-second interval",
        slug: "fhb-single",
        interval_in_seconds: 3,
        size_in_mibs: 64,
        recipients: &["eighth@example.net"],
    },
];

/// The subject of message `index` of the row `slug`: distinct per row and per message, so an
/// assertion names exactly which message's event it did or did not find.
fn subject(slug: &str, index: usize) -> String {
    format!("{slug} message {index}")
}

/// The endpoint host an Amazon S3 request of this suite is addressed at.
fn s3_host() -> String {
    format!("s3.{REGION}.amazonaws.com")
}

/// Create `role_name` trusting `service`, with the permissions both writes need, answering the
/// role ARN IAM minted for it.
async fn given_role(router: &MultiServiceRouter, role_name: &str, service: &str) -> String {
    let arn = create_role(router, "setup", role_name, service).await;
    iam_ok(
        router,
        "setup",
        "PutRolePolicy",
        &[
            ("RoleName", role_name),
            ("PolicyName", "publication"),
            ("PolicyDocument", ROLE_POLICY),
        ],
    )
    .await;
    arn
}

/// Every key the bucket holds under `prefix`, in key order, read through `ListObjectsV2`.
async fn keys_under(router: &MultiServiceRouter, case: &str, prefix: &str) -> Vec<String> {
    let answered = send(
        router,
        case,
        &format!("S3 ListObjectsV2 {prefix}"),
        request_to(
            "s3",
            &s3_host(),
            "GET",
            &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
            &[],
            Bytes::new(),
        ),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: listing {prefix:?} must succeed, got {} {}: {}",
        answered.status, answered.code, answered.text
    );
    let mut keys = elements(&answered.text, "Key");
    keys.sort();
    keys
}

/// Every delivered object under `prefix`, in key order, as the JSON documents its own lines
/// carry: a delivered object is the records of one flushed buffer concatenated, and each record
/// is one event document on a line of its own, however many records that buffer held.
async fn delivered_objects(
    router: &MultiServiceRouter,
    case: &str,
    prefix: &str,
) -> Vec<(String, Vec<Value>)> {
    let mut objects = Vec::new();
    for key in keys_under(router, case, prefix).await {
        let answered = send(
            router,
            case,
            &format!("S3 GetObject {key}"),
            request_to(
                "s3",
                &s3_host(),
                "GET",
                &format!("/{BUCKET}/{key}"),
                &[],
                Bytes::new(),
            ),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: reading {key:?} must succeed, got {} {}: {}",
            answered.status, answered.code, answered.text
        );
        let documents = answered
            .text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                serde_json::from_str::<Value>(line).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: every line of {key:?} must be one published event \
                         document, got {line:?}: {error}"
                    )
                })
            })
            .collect();
        objects.push((key, documents));
    }
    objects
}

/// Every event document of `objects`, in key order.
fn documents_of(objects: &[(String, Vec<Value>)]) -> Vec<&Value> {
    objects
        .iter()
        .flat_map(|(_, documents)| documents.iter())
        .collect()
}

/// The delivered objects under `prefix` once they carry at least `want` event documents in all
/// — or a failure naming the case once [`SETTLE_DEADLINE`] has passed. The wait is for the
/// CONDITION, never for a span of time.
async fn delivered_events(
    router: &MultiServiceRouter,
    case: &str,
    prefix: &str,
    want: usize,
) -> Vec<(String, Vec<Value>)> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let objects = delivered_objects(router, case, prefix).await;
        if documents_of(&objects).len() >= want {
            return objects;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected at least {want} published event document(s) under \
             {prefix:?}, got {objects:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until the stream `name` reports `ACTIVE`, the state a stream takes records in.
async fn given_active_stream(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = firehose_ok(
            router,
            case,
            "DescribeDeliveryStream",
            &json!({"DeliveryStreamName": name}),
        )
        .await;
        let status = described["DeliveryStreamDescription"]["DeliveryStreamStatus"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status == "ACTIVE" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stream {name:?} must become ACTIVE, got {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until the sending identity reports that it is verified for sending, which is what a
/// send from an address inside it needs.
///
/// A DOMAIN identity is verified by the Easy DKIM records its owner publishes in that domain's
/// own DNS, which this suite mounts no DNS to serve — so it stands in for that publication the
/// way every other sending suite of this target does: the verification instant the identity's
/// record carries is moved into the past, on the record every operation reads, and then
/// published to the account's identity registry the way the service itself publishes it, so the
/// peers mounted over those same identities read the instant this one holds. The wait is then
/// for the CONDITION, never for a span of time.
async fn given_verified_identity(router: &MultiServiceRouter, engine: &engine::InMemoryEngine) {
    sesv2_ok(
        router,
        "setup",
        "POST",
        "/v2/email/identities",
        Some(json!({"EmailIdentity": IDENTITY})),
    )
    .await;
    let names: Vec<String> = {
        let state = engine.state::<service_com_amazonaws_sesv2_simpleemailservice_v2::state::ComAmazonawsSesv2SimpleemailserviceV2State>();
        let past = SystemTime::now()
            .checked_sub(Duration::from_secs(1))
            .expect("an instant before now");
        let mut store = state.lock();
        for record in store.identities.values_mut() {
            record.verification_due_at = past;
        }
        store
            .identities
            .values()
            .map(|record| record.name.clone())
            .collect()
    };
    for name in names {
        service_com_amazonaws_sesv2_simpleemailservice_v2::state::publish_identity(engine, &name);
    }
    // The rows are about the events a send publishes, not about the sandbox's destination gate,
    // so the account may address the mailboxes they name.
    given_production_access(engine);
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = sesv2_ok(
            router,
            "setup",
            "GET",
            &format!("/v2/email/identities/{IDENTITY}"),
            None,
        )
        .await;
        if read["VerifiedForSendingStatus"].as_bool() == Some(true) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the identity {IDENTITY:?} must become verified for sending, got {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The bucket, the two roles and the verified sending identity every row of a table needs,
/// answering the role ARNs: the one the stream delivers under, and the one SESv2 publishes
/// under.
async fn given_publication_estate(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
) -> (String, String) {
    let delivery_role = given_role(router, DELIVERY_ROLE, FIREHOSE_PRINCIPAL).await;
    let publishing_role = given_role(router, PUBLISHING_ROLE, SES_PRINCIPAL).await;
    create_bucket(router, "setup", BUCKET).await;
    given_verified_identity(router, engine).await;
    (delivery_role, publishing_role)
}

/// The stream `slug` delivers through, created with `buffering`, answering the stream ARN
/// Firehose minted.
async fn given_stream(
    router: &MultiServiceRouter,
    case: &str,
    slug: &str,
    delivery_role: &str,
    buffering: Value,
) -> String {
    let created = firehose_ok(
        router,
        case,
        "CreateDeliveryStream",
        &json!({
            "DeliveryStreamName": format!("{slug}-stream"),
            "DeliveryStreamType": "DirectPut",
            "ExtendedS3DestinationConfiguration": {
                "RoleARN": delivery_role,
                "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
                "Prefix": format!("{slug}/"),
                "CompressionFormat": "UNCOMPRESSED",
                "BufferingHints": buffering,
            },
        }),
    )
    .await;
    created["DeliveryStreamARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a DeliveryStreamARN, got {created}"))
        .to_string()
}

/// The configuration set `slug` sends through, carrying the Firehose event destination that
/// names `stream_arn`.
async fn given_set_with_destination(
    router: &MultiServiceRouter,
    case: &str,
    slug: &str,
    publishing_role: &str,
    stream_arn: &str,
    matching_event_types: &[&str],
    enabled: bool,
) {
    sesv2_ok(
        router,
        case,
        "POST",
        "/v2/email/configuration-sets",
        Some(json!({"ConfigurationSetName": format!("{slug}-set")})),
    )
    .await;
    sesv2_ok(
        router,
        case,
        "POST",
        &format!("/v2/email/configuration-sets/{slug}-set/event-destinations"),
        Some(json!({
            "EventDestinationName": format!("{slug}-destination"),
            "EventDestination": {
                "Enabled": enabled,
                "MatchingEventTypes": matching_event_types,
                "KinesisFirehoseDestination": {
                    "IamRoleArn": publishing_role,
                    "DeliveryStreamArn": stream_arn,
                },
            },
        })),
    )
    .await;
}

/// One message to `recipient` through the set of `slug`, answering the `(MessageId, Subject)`
/// pair the send is identified by afterwards.
async fn sent_message(
    router: &MultiServiceRouter,
    case: &str,
    slug: &str,
    index: usize,
    recipient: &str,
) -> (String, String) {
    let subject = subject(slug, index);
    let answered = sesv2_ok(
        router,
        case,
        "POST",
        "/v2/email/outbound-emails",
        Some(json!({
            "FromEmailAddress": SENDER,
            "Destination": {"ToAddresses": [recipient]},
            "ConfigurationSetName": format!("{slug}-set"),
            "Content": {"Simple": {
                "Subject": {"Data": subject},
                "Body": {"Text": {"Data": "the body of a published message"}},
            }},
        })),
    )
    .await;
    let message_id = answered["MessageId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: SendEmail must answer the MessageId it minted, got {answered}")
        })
        .to_string();
    (message_id, subject)
}

/// The `eventType` of each document, ascending, as the publication rows state what a
/// destination receives.
fn event_types(documents: &[&Value]) -> Vec<String> {
    let mut types: Vec<String> = documents
        .iter()
        .map(|document| {
            document["eventType"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    types.sort();
    types
}

/// The `(messageId, subject)` of each document, as a set.
fn published_messages<'a>(documents: &[&'a Value]) -> BTreeSet<(&'a str, &'a str)> {
    documents
        .iter()
        .map(|document| {
            (
                document["mail"]["messageId"].as_str().unwrap_or_default(),
                document["mail"]["commonHeaders"]["subject"]
                    .as_str()
                    .unwrap_or_default(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_firehose_event_destination_publishes_a_sets_events_into_its_stream() {
    let (router, engine) = emulator();
    let (delivery_role, publishing_role) = given_publication_estate(&router, &engine).await;

    // Every row's stream, set and destination, created together so one wait covers the span
    // the creates armed.
    for row in PUBLICATION_ROWS {
        let stream_arn = given_stream(
            &router,
            row.case,
            row.slug,
            &delivery_role,
            // The shortest buffering the hints admit, so a row waits for this emulator's own
            // delivery span and nothing longer.
            json!({"SizeInMBs": 1, "IntervalInSeconds": 0}),
        )
        .await;
        given_set_with_destination(
            &router,
            row.case,
            row.slug,
            &publishing_role,
            &stream_arn,
            row.matching_event_types,
            row.enabled,
        )
        .await;
    }
    for row in PUBLICATION_ROWS {
        given_active_stream(&router, row.case, &format!("{}-stream", row.slug)).await;
    }

    // The sends: one message per recipient, each through its row's own set.
    let mut sent: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for row in PUBLICATION_ROWS {
        for (index, recipient) in row.recipients.iter().enumerate() {
            let message = sent_message(&router, row.case, row.slug, index, recipient).await;
            sent.entry(row.slug).or_default().push(message);
        }
    }

    // The enabled rows first: each must have received exactly the events its destination
    // matches, about the messages its own set carried.
    for row in PUBLICATION_ROWS
        .iter()
        .filter(|row| !row.expected.is_empty())
    {
        let case = row.case;
        let prefix = format!("{}/", row.slug);
        let objects = delivered_events(&router, case, &prefix, row.expected.len()).await;
        let documents = documents_of(&objects);
        assert_eq!(
            event_types(&documents),
            row.expected,
            "case {case:?}: expected exactly the events the destination matches, got {objects:?}"
        );
        let messages = sent.get(row.slug).cloned().unwrap_or_default();
        for document in &documents {
            let message_id = document["mail"]["messageId"].as_str().unwrap_or_default();
            let subject = document["mail"]["commonHeaders"]["subject"]
                .as_str()
                .unwrap_or_default();
            assert!(
                messages
                    .iter()
                    .any(|(sent_id, sent_subject)| sent_id == message_id
                        && sent_subject == subject),
                "case {case:?}: a record must be about one of the messages this set sent \
                 ({messages:?}), got {document:?}"
            );
            assert_eq!(
                document["mail"]["tags"]["ses:configuration-set"],
                json!([format!("{}-set", row.slug)]),
                "case {case:?}: a published event names the configuration set it came from, got \
                 {document:?}"
            );
        }
    }

    // And the row whose destination is OFF received nothing, asserted only now: the rows above
    // sent at the same time and their records have already been delivered, so a destination
    // that was going to publish would have.
    for row in PUBLICATION_ROWS.iter().filter(|row| row.expected.is_empty()) {
        let prefix = format!("{}/", row.slug);
        let objects = delivered_objects(&router, row.case, &prefix).await;
        assert!(
            documents_of(&objects).is_empty(),
            "case {:?}: a destination that is not enabled receives nothing, got {objects:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_firehose_event_destination_delivers_every_send_of_a_buffering_interval() {
    let (router, engine) = emulator();
    let (delivery_role, publishing_role) = given_publication_estate(&router, &engine).await;

    // Every row's stream, set and destination, created together so one wait covers the span
    // the creates armed.
    for row in BUFFERING_ROWS {
        let stream_arn = given_stream(
            &router,
            row.case,
            row.slug,
            &delivery_role,
            json!({
                "SizeInMBs": row.size_in_mibs,
                "IntervalInSeconds": row.interval_in_seconds,
            }),
        )
        .await;
        given_set_with_destination(
            &router,
            row.case,
            row.slug,
            &publishing_role,
            &stream_arn,
            &[MATCHED_EVENT_TYPE],
            true,
        )
        .await;
    }
    for row in BUFFERING_ROWS {
        given_active_stream(&router, row.case, &format!("{}-stream", row.slug)).await;
    }

    // The sends of each row, back to back, so they fall inside one interval of that row's
    // stream: one message per recipient, each through the row's own set.
    let mut sent: Vec<Vec<(String, String)>> = Vec::new();
    for row in BUFFERING_ROWS {
        let mut messages = Vec::new();
        for (index, recipient) in row.recipients.iter().enumerate() {
            messages.push(sent_message(&router, row.case, row.slug, index, recipient).await);
        }
        sent.push(messages);
    }

    for (row, messages) in BUFFERING_ROWS.iter().zip(&sent) {
        let case = row.case;
        let prefix = format!("{}/", row.slug);
        let objects = delivered_events(&router, case, &prefix, messages.len()).await;
        let documents = documents_of(&objects);

        // One event document per send, no matter how the buffering split them over objects:
        // nothing lost, nothing delivered twice.
        assert_eq!(
            documents.len(),
            messages.len(),
            "case {case:?}: expected one published event document per send ({}), got {objects:?}",
            messages.len()
        );
        for (key, carried) in &objects {
            assert!(
                !carried.is_empty(),
                "case {case:?}: a delivered object carries the records of its buffer, one \
                 document per line, got {key:?} with none"
            );
        }

        let types: BTreeSet<String> = event_types(&documents).into_iter().collect();
        assert_eq!(
            types,
            BTreeSet::from([PUBLISHED_EVENT_TYPE.to_string()]),
            "case {case:?}: a destination receives only the events its MatchingEventTypes \
             names, got {objects:?}"
        );

        let expected: BTreeSet<(&str, &str)> = messages
            .iter()
            .map(|(id, subject)| (id.as_str(), subject.as_str()))
            .collect();
        assert_eq!(
            published_messages(&documents),
            expected,
            "case {case:?}: every send of the interval must be published exactly once, got \
             {objects:?}"
        );
        for document in &documents {
            assert_eq!(
                document["mail"]["tags"]["ses:configuration-set"],
                json!([format!("{}-set", row.slug)]),
                "case {case:?}: a published event names the configuration set it came from, got \
                 {document:?}"
            );
        }
    }
}
