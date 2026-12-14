// SPDX-License-Identifier: CC0-1.0

//! The ONE question "which configuration set does this name name in this region?", asked by
//! the operations that ADDRESS a set by name and by the send that reports on one.
//!
//! RULE: a configuration set name identifies a set of the region the request was signed for,
//! resolved against that region's partition and nowhere else — so every operation that needs
//! the set a name names resolves it the same way, and a name the addressing operations say
//! resolves to nothing is a name the send has no event destinations for either. The two
//! paths differ only in what they do with that answer: an addressing operation refuses a
//! name that resolves to nothing (HTTP 404), while a send that named such a name simply has
//! no subscription to report on and is served.
//!
//! The rows differ along what the rule generalises over: where the named set lives (the
//! region signed for, another region, both regions, nowhere at all), the form of the name
//! (delimiters, digits, a single character, a name differing from an existing one only in
//! case) and how many event destinations the set holds (none, one, several).
//!
//! What a resolved destination then DOES with the events is `voice_event_publication.rs`'s
//! and the cross-service delivery suite's; what this suite pins is that both paths read one
//! answer out of one store.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::ops::types::resource_resolution;
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The region every request of this suite is signed for, and so the region every name below
/// is resolved in.
const SIGNED_FOR: &str = "us-east-1";

/// Another region, where a set of the same name is another set.
const ELSEWHERE: &str = "eu-west-1";

/// One HTTP answer: the status and the parsed JSON body (`Value::Null` when empty).
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The `__type` discriminator of a `restJson1` error envelope, or `""` on a success.
    fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The detail text of an error envelope, or `""` when it carries none.
    fn message(&self) -> &str {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The names of the event destinations a `GetConfigurationSetEventDestinations` answer
    /// reports, in the order it reports them.
    fn event_destination_names(&self) -> Vec<String> {
        self.body
            .get("EventDestinations")
            .and_then(Value::as_array)
            .map(|destinations| {
                destinations
                    .iter()
                    .map(|destination| {
                        destination
                            .get("Name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The emulator under test, over the one shared engine the suite also reads the store from.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The emulator verifies signatures itself; a service never checks them.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // The account holds the entitlement this API's resource-scoped actions need, so every
        // row below reaches resolution at all (`legacy_surface_authorization.rs` owns that
        // half).
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router, engine }
    }

    /// Dispatch one request of this API, signed for `region`.
    async fn call(&self, region: &str, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://sms-voice.{region}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{region}/sms-voice/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request must build");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Answer { status, body }
    }

    /// Create `name` in `region`, holding one event destination per entry of `destinations`.
    async fn create_set(&self, case: &str, region: &str, name: &str, destinations: &[&str]) {
        let created = self
            .call(
                region,
                "POST",
                "/v1/sms-voice/configuration-sets",
                Some(json!({ "ConfigurationSetName": name })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the fixture set {name:?} must be created in {region}, got {} {}",
            created.status, created.body
        );
        for destination in destinations {
            let attached = self
                .call(
                    region,
                    "POST",
                    &format!("/v1/sms-voice/configuration-sets/{name}/event-destinations"),
                    Some(json!({
                        "EventDestinationName": destination,
                        "EventDestination": {
                            "Enabled": true,
                            "MatchingEventTypes": ["COMPLETED_CALL"],
                        },
                    })),
                )
                .await;
            assert_eq!(
                attached.status, 200,
                "case {case:?}: the fixture destination {destination:?} must be created, got {} {}",
                attached.status, attached.body
            );
        }
    }

    /// `GetConfigurationSetEventDestinations` on `name`, signed for `region` — one of the
    /// operations that ADDRESS a set by name.
    async fn get_destinations(&self, region: &str, name: &str) -> Answer {
        self.call(
            region,
            "GET",
            &format!("/v1/sms-voice/configuration-sets/{name}/event-destinations"),
            None,
        )
        .await
    }

    /// `SendVoiceMessage` naming `name` where it names one, signed for `region` — the
    /// operation that REPORTS on the set a name names.
    async fn send_voice(&self, region: &str, name: Option<&str>) -> Answer {
        let mut body = json!({
            "DestinationPhoneNumber": "+14255550182",
            "Content": { "PlainTextMessage": { "Text": "a call" } },
        });
        if let Some(name) = name {
            body["ConfigurationSetName"] = Value::String(name.to_owned());
        }
        self.call(region, "POST", "/v1/sms-voice/voice/message", Some(body))
            .await
    }

    /// The destinations `name` resolves to in `region`, as the one lookup both paths use
    /// answers it, or `None` when that region holds no such set.
    fn resolved_destinations(&self, region: &str, name: &str) -> Option<Vec<String>> {
        let state = self
            .engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>();
        let store = state.lock();
        resource_resolution::configuration_set(&store, region, name)
            .ok()
            .map(|set| {
                set.event_destinations
                    .values()
                    .map(|destination| destination.name.clone())
                    .collect()
            })
    }

    /// The `(region, configuration set name)` pairs of every recorded send, oldest first.
    fn recorded(&self) -> Vec<(String, Option<String>)> {
        self.engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .sent_messages
            .iter()
            .map(|message| (message.region.clone(), message.configuration_set_name.clone()))
            .collect()
    }
}

/// One row: the name both paths resolve, and where sets of that name were created.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The event destinations of the set created in the region signed for, when one was.
    here: Option<&'static [&'static str]>,
    /// The event destinations of the set created in the other region, when one was.
    there: Option<&'static [&'static str]>,
}

/// Where a set of the resolved name lives and what it holds — the rows the rule generalises
/// over: the name's form, which regions hold a set of that name, and how many destinations it
/// holds.
const ROWS: &[Row] = &[
    Row {
        case: "a set of the region signed for, holding several destinations",
        name: "voice-events",
        here: Some(&["to-logs", "to-sns"]),
        there: None,
    },
    Row {
        case: "a set of the region signed for holding no destination at all",
        name: "Set_1",
        here: Some(&[]),
        there: None,
    },
    Row {
        case: "a dotted name held by the region signed for",
        name: "sets.with.dots",
        here: Some(&["to-sns"]),
        there: None,
    },
    Row {
        case: "a one-character name held by the region signed for",
        name: "a",
        here: Some(&["to-sns"]),
        there: None,
    },
    Row {
        case: "a digits-only name held by the region signed for",
        name: "0123456789",
        here: Some(&["to-sns"]),
        there: None,
    },
    Row {
        case: "the same name in both regions: two sets, each its own",
        name: "voice-events",
        here: Some(&["to-logs"]),
        there: Some(&["to-firehose", "to-sns"]),
    },
    Row {
        case: "a name only the other region holds a set under",
        name: "voice-events",
        here: None,
        there: Some(&["to-sns"]),
    },
    Row {
        case: "a name differing only in case from the set the region holds",
        name: "VOICE-EVENTS",
        here: None,
        there: None,
    },
    Row {
        case: "a name no region holds a set under",
        name: "no-such-set",
        here: None,
        there: None,
    },
];

/// RULE: both paths read ONE answer to "which set does this name name in this region?" out of
/// one store — so the destinations a send reports on are exactly the ones the addressing
/// operation reports for that name in that region, and a name that resolves to nothing is that
/// operation's one refusal while the send that named it is served with nothing to report on.
#[tokio::test]
async fn the_send_and_the_addressing_operations_resolve_one_name_to_one_set() {
    for row in ROWS {
        let case = row.case;
        let harness = Harness::new();
        // The other region is populated FIRST, so a path resolving in the wrong partition
        // would read a set that is already there.
        if let Some(destinations) = row.there {
            harness
                .create_set(case, ELSEWHERE, row.name, destinations)
                .await;
        }
        if let Some(destinations) = row.here {
            harness
                .create_set(case, SIGNED_FOR, row.name, destinations)
                .await;
        }

        // The one lookup's answer for this name in the region every call below is signed for.
        let resolved = harness.resolved_destinations(SIGNED_FOR, row.name);
        let expected: Option<Vec<String>> = row.here.map(|destinations| {
            let mut names: Vec<String> =
                destinations.iter().map(|name| (*name).to_owned()).collect();
            names.sort();
            names
        });
        assert_eq!(
            resolved, expected,
            "case {case:?}: the shared lookup must resolve {:?} in {SIGNED_FOR} to {expected:?}, \
             got {resolved:?}",
            row.name
        );

        // The addressing path: the same answer, as that operation reports or refuses it.
        let addressed = harness.get_destinations(SIGNED_FOR, row.name).await;
        match &resolved {
            Some(names) => {
                assert_eq!(
                    addressed.status, 200,
                    "case {case:?}: a name that resolves is served, got {} {}",
                    addressed.status, addressed.body
                );
                let reported = addressed.event_destination_names();
                assert_eq!(
                    &reported, names,
                    "case {case:?}: the addressing operation reports the resolved set's \
                     destinations {names:?}, got {reported:?}"
                );
            }
            None => {
                assert_eq!(
                    addressed.status, 404,
                    "case {case:?}: a name that resolves to nothing is refused, got {} {}",
                    addressed.status, addressed.body
                );
                assert_eq!(
                    addressed.error_code(),
                    "NotFoundException",
                    "case {case:?}: expected the modelled NotFoundException, got {}",
                    addressed.body
                );
                let expected_message = format!("configuration set {} does not exist", row.name);
                assert_eq!(
                    addressed.message(),
                    expected_message,
                    "case {case:?}: expected {expected_message:?}, got {:?}",
                    addressed.message()
                );
            }
        }

        // The send path: the same answer, which it reports on rather than refuses — so the
        // send is served whether the name resolves or not, and its record names the region
        // the name was resolved in.
        let sent = harness.send_voice(SIGNED_FOR, Some(row.name)).await;
        assert_eq!(
            sent.status, 200,
            "case {case:?}: a send naming {:?} is served, got {} {}",
            row.name, sent.status, sent.body
        );
        assert!(
            sent.body
                .get("MessageId")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty()),
            "case {case:?}: the send answers a MessageId, got {}",
            sent.body
        );
        let recorded = harness.recorded();
        assert_eq!(
            recorded,
            vec![(SIGNED_FOR.to_owned(), Some(row.name.to_owned()))],
            "case {case:?}: the send is recorded against the region it was signed for, got \
             {recorded:?}"
        );

        // And the set the send reported on is still exactly the one the addressing operation
        // resolves: reporting on a set changes neither the store nor that answer.
        let after = harness.resolved_destinations(SIGNED_FOR, row.name);
        assert_eq!(
            after, resolved,
            "case {case:?}: the send must leave the resolved set unchanged, got {after:?}"
        );
        if let Some(destinations) = row.there {
            let other = harness.resolved_destinations(ELSEWHERE, row.name);
            let mut names: Vec<String> =
                destinations.iter().map(|name| (*name).to_owned()).collect();
            names.sort();
            assert_eq!(
                other,
                Some(names.clone()),
                "case {case:?}: the other region still holds its own set {names:?}, got {other:?}"
            );
        }
    }
}

/// RULE: a send that names NO configuration set asks the lookup nothing — there is no name to
/// resolve — and is served with nothing to report on, whatever sets the region holds.
#[tokio::test]
async fn a_send_naming_no_configuration_set_resolves_nothing_and_is_served() {
    let harness = Harness::new();
    let case = "a send naming no configuration set";
    harness
        .create_set(case, SIGNED_FOR, "voice-events", &["to-sns"])
        .await;

    let sent = harness.send_voice(SIGNED_FOR, None).await;
    assert_eq!(
        sent.status, 200,
        "case {case:?}: the send is served, got {} {}",
        sent.status, sent.body
    );
    let recorded = harness.recorded();
    assert_eq!(
        recorded,
        vec![(SIGNED_FOR.to_owned(), None)],
        "case {case:?}: the record names no set, got {recorded:?}"
    );
    // The set the region does hold is untouched by a send that named none.
    let resolved = harness.resolved_destinations(SIGNED_FOR, "voice-events");
    assert_eq!(
        resolved,
        Some(vec!["to-sns".to_owned()]),
        "case {case:?}: the region's own set is unchanged, got {resolved:?}"
    );
}
