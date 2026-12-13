// SPDX-License-Identifier: CC0-1.0

//! The ONE translation of the ids a list route MINTED into the attendee events a meeting's
//! notification targets are owed, driven through BOTH routes that admit a list of attendee
//! request items.
//!
//! The rule under test: the attendee events a call owes are exactly the attendees it MINTED,
//! one `chime:AttendeeAdded` each, in the order the items were asked for, each named by the
//! record the meeting HOLDS for it — so an item that resolved to an attendee the meeting
//! already held owes none, an item the meeting refused owes none, and an id the meeting does
//! not hold owes none either. `BatchCreateAttendee` and `CreateMeetingWithAttendees` read
//! that translation from the one place it is stated
//! (`crate::state::minted_attendee_events`, beside the loop that mints the ids), so neither
//! route can owe its targets a different set of events than the other for the same outcome.
//!
//! Each row drives a real list call over the wire — `MultiServiceRouter::dispatch` over a
//! restJson1 request signed for the `chime` signing name, through the harness the sibling
//! suites use — and then renders what that call's minted ids owe against the meeting AS
//! STORED, which is what the handlers hand to `meeting_notifications`. What the targets
//! finally receive is the cross-service suite's observation
//! (`core/router/tests/all/chime_meeting_events_reach_their_notification_targets.rs`); what
//! this suite pins is which events each route's minted ids render as, for both routes at
//! once.
//!
//! The rows differ along what the rule generalises over: how many attendees the call minted
//! (none, one, several), why an item minted nobody (the meeting refused it, or it named an
//! identity the meeting already held), and the route the list arrived through. Every row also
//! probes an `AttendeeId` the meeting does not hold beside the ids it does, since a record
//! names the attendee as stored.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

use crate::capability_refusal_message::{call, capability_set, Reply};

/// The Region every call below is signed for, which is the Region a record reports when the
/// stored meeting carries no ARN to read one off.
const REGION: &str = "us-east-1";

/// The `detail.eventType` an attendee that has just been added is reported as, spelled out
/// here rather than imported so a wrong constant in the implementation cannot make this
/// suite pass.
const ATTENDEE_ADDED: &str = "chime:AttendeeAdded";

/// An `AttendeeId` no meeting below holds: the GUID form this service mints ids in, probed
/// beside the ids a call really minted.
const ABSENT_ATTENDEE_ID: &str = "00000000-0000-4000-8000-000000000000";

/// The meeting feature that makes a video capability asking to send or receive media
/// inadmissible, which is how a row has the meeting refuse an item.
fn video_none() -> Value {
    json!({ "Video": { "MaxResolution": "None" } })
}

/// The emulator under test, with the engine the store it wrote is read back through.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A `NotificationsConfiguration` naming one resource target of this emulator, so the
/// meeting's lifecycle changes are owed records at all.
fn notification_targets() -> Value {
    json!({
        "SnsTopicArn": format!(
            "arn:aws:sns:{REGION}:{}:chime-meeting-events",
            ::engine::emulator_account_id()
        )
    })
}

/// One request item: the identity it names, the capability set it carries (when any), and
/// whether the meeting must refuse it.
struct Item {
    user: &'static str,
    capabilities: Option<Value>,
    refused: bool,
}

impl Item {
    /// An item carrying no capability set, which takes the meeting's documented defaults and
    /// so is admitted by every meeting below.
    fn admitted(user: &'static str) -> Self {
        Self {
            user,
            capabilities: None,
            refused: false,
        }
    }

    /// An item carrying a capability set the row's meeting features forbid.
    fn refused(user: &'static str) -> Self {
        Self {
            user,
            capabilities: Some(capability_set("SendReceive", "SendReceive", "None")),
            refused: true,
        }
    }

    /// The item as the wire carries it.
    fn wire(&self) -> Value {
        let mut item = json!({ "ExternalUserId": self.user });
        if let Some(capabilities) = &self.capabilities {
            item["Capabilities"] = capabilities.clone();
        }
        item
    }
}

/// One row: the meeting features the list is sent against, the identities the meeting
/// already holds when the list arrives, and the list itself.
struct Case {
    name: &'static str,
    features: Option<Value>,
    /// Identities created in the meeting BEFORE the list call. Only a route whose meeting
    /// already exists can present them; the route that mints the meeting in the same call
    /// holds nobody.
    held: &'static [&'static str],
    items: Vec<Item>,
}

impl Case {
    fn wire_items(&self) -> Value {
        Value::Array(self.items.iter().map(Item::wire).collect())
    }

    /// The identities this call MINTS an attendee for, in REQUEST order, given the
    /// identities `held` the meeting already holds: an item the meeting refuses mints
    /// nobody, and an identity it already holds is resolved rather than minted.
    fn minted_users(&self, held: &[&'static str]) -> Vec<&'static str> {
        self.items
            .iter()
            .filter(|item| !item.refused && !held.contains(&item.user))
            .map(|item| item.user)
            .collect()
    }
}

/// An operation that admits a LIST of attendee request items.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// `POST /meetings/{MeetingId}/attendees?operation=batch-create`: items into a meeting
    /// this service already holds, which may already hold attendees.
    BatchCreateAttendee,
    /// `POST /meetings?operation=create-attendees`: items into the meeting the same call
    /// mints, which holds nobody.
    CreateMeetingWithAttendees,
}

/// Both routes the translation has to agree across.
const ROUTES: [Route; 2] = [
    Route::BatchCreateAttendee,
    Route::CreateMeetingWithAttendees,
];

/// What one list call left behind: the meeting the items went into and the attendees it
/// answered with.
struct Admitted {
    meeting_id: String,
    answered: Vec<Value>,
}

impl Route {
    fn name(self) -> &'static str {
        match self {
            Route::BatchCreateAttendee => "BatchCreateAttendee",
            Route::CreateMeetingWithAttendees => "CreateMeetingWithAttendees",
        }
    }

    /// The identities the meeting already holds when this route's list arrives.
    fn held(self, case: &Case) -> &'static [&'static str] {
        match self {
            Route::BatchCreateAttendee => case.held,
            // The meeting is minted by the same call, so it holds nobody.
            Route::CreateMeetingWithAttendees => &[],
        }
    }

    /// Send `case`'s list through this route, into a meeting whose create named a
    /// notification target.
    async fn send(self, router: &MultiServiceRouter, case: &Case, token: &str) -> Admitted {
        let label = format!("{} via {}", case.name, self.name());
        match self {
            Route::BatchCreateAttendee => {
                let meeting_id = meeting_with_targets(router, token, case.features.as_ref()).await;
                for user in case.held {
                    let held = call(
                        router,
                        "POST",
                        &format!("/meetings/{meeting_id}/attendees"),
                        Some(&json!({ "ExternalUserId": user })),
                    )
                    .await;
                    assert_eq!(
                        held.status, 200,
                        "case {label:?}: CreateAttendee {user:?} expected 200, got {} with {:?}",
                        held.status, held.body
                    );
                }
                let reply = call(
                    router,
                    "POST",
                    &format!("/meetings/{meeting_id}/attendees?operation=batch-create"),
                    Some(&json!({ "Attendees": case.wire_items() })),
                )
                .await;
                assert_eq!(
                    reply.status, 200,
                    "case {label:?}: expected 200, got {} with {:?}",
                    reply.status, reply.body
                );
                Admitted {
                    meeting_id,
                    answered: answered_attendees(&reply, &label),
                }
            }
            Route::CreateMeetingWithAttendees => {
                let mut request = json!({
                    "ClientRequestToken": token,
                    "MediaRegion": REGION,
                    "ExternalMeetingId": format!("ext-{token}"),
                    "NotificationsConfiguration": notification_targets(),
                    "Attendees": case.wire_items(),
                });
                if let Some(features) = &case.features {
                    request["MeetingFeatures"] = features.clone();
                }
                let reply = call(
                    router,
                    "POST",
                    "/meetings?operation=create-attendees",
                    Some(&request),
                )
                .await;
                assert_eq!(
                    reply.status, 200,
                    "case {label:?}: expected 200, got {} with {:?}",
                    reply.status, reply.body
                );
                let meeting_id = reply
                    .body
                    .get("Meeting")
                    .and_then(|meeting| meeting.get("MeetingId"))
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {label:?}: the answer carries no MeetingId"))
                    .to_string();
                Admitted {
                    meeting_id,
                    answered: answered_attendees(&reply, &label),
                }
            }
        }
    }
}

/// Create a meeting with `features` (when any) whose create names a notification target, and
/// answer its minted `MeetingId`.
async fn meeting_with_targets(
    router: &MultiServiceRouter,
    token: &str,
    features: Option<&Value>,
) -> String {
    let mut request = json!({
        "ClientRequestToken": token,
        "MediaRegion": REGION,
        "ExternalMeetingId": format!("ext-{token}"),
        "NotificationsConfiguration": notification_targets(),
    });
    if let Some(features) = features {
        request["MeetingFeatures"] = features.clone();
    }
    let reply = call(router, "POST", "/meetings", Some(&request)).await;
    assert_eq!(
        reply.status, 200,
        "CreateMeeting {token:?}: expected 200, got {} with {:?}",
        reply.status, reply.body
    );
    reply
        .body
        .get("Meeting")
        .and_then(|meeting| meeting.get("MeetingId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateMeeting {token:?} returned no MeetingId"))
        .to_string()
}

/// The `Attendees` a list call answered with.
fn answered_attendees(reply: &Reply, case: &str) -> Vec<Value> {
    match reply.body.get("Attendees") {
        Some(Value::Array(records)) => records.clone(),
        other => panic!("case {case:?}: member `Attendees` is not a list: {other:?}"),
    }
}

/// The `AttendeeId` the answer reports for the identity `user`.
fn attendee_id_of(answered: &[Value], user: &str, case: &str) -> String {
    answered
        .iter()
        .find(|record| record.get("ExternalUserId").and_then(Value::as_str) == Some(user))
        .and_then(|record| record.get("AttendeeId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no attendee answered for {user:?}: {answered:?}"))
        .to_string()
}

/// A member of a record's `detail`, as a string.
fn detail_member(payload: &Value, member: &str, case: &str) -> String {
    payload
        .get("detail")
        .and_then(|detail| detail.get(member))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: `detail.{member}` is not a string in {payload:?}")
        })
        .to_string()
}

/// The rows the translation has to answer the same way on both routes.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "one item, minted",
            features: None,
            held: &[],
            items: vec![Item::admitted("solo")],
        },
        Case {
            name: "three items, all minted",
            features: None,
            held: &[],
            items: vec![
                Item::admitted("first"),
                Item::admitted("second"),
                Item::admitted("third"),
            ],
        },
        Case {
            name: "an item the meeting refuses mints nobody",
            features: Some(video_none()),
            held: &[],
            items: vec![
                Item::refused("refused-head"),
                Item::admitted("minted-middle"),
                Item::refused("refused-tail"),
            ],
        },
        Case {
            name: "every item refused, so nothing is minted",
            features: Some(video_none()),
            held: &[],
            items: vec![Item::refused("refused-one"), Item::refused("refused-two")],
        },
        Case {
            name: "an item naming an identity the meeting already holds mints nobody",
            features: None,
            held: &["held"],
            items: vec![Item::admitted("held"), Item::admitted("fresh")],
        },
    ]
}

/// Both list routes owe their meeting's notification targets exactly one
/// `chime:AttendeeAdded` per attendee they MINTED, in request order, each naming the
/// attendee the meeting holds — and nothing for an item that minted nobody or for an id the
/// meeting does not hold.
#[tokio::test]
async fn both_list_routes_owe_one_attendee_added_event_per_minted_attendee() {
    let (router, engine) = emulator();
    let store = state::service_state(&*engine).expect("the Chime SDK Meetings store");

    for (row, case) in cases().into_iter().enumerate() {
        for (index, route) in ROUTES.into_iter().enumerate() {
            let label = format!("{} via {}", case.name, route.name());
            // The token names the row and the route rather than the case's prose, so every
            // create carries a value the modelled `ClientRequestToken` admits.
            let token = format!("tok-{row}-{index}");
            let admitted = route.send(&router, &case, &token).await;

            // What the rule says this call minted, named by the ids the answer reports for
            // those identities.
            let minted_users = case.minted_users(route.held(&case));
            let expected: Vec<(String, &'static str)> = minted_users
                .iter()
                .map(|user| (attendee_id_of(&admitted.answered, user, &label), *user))
                .collect();

            // Every id the call minted, plus one the meeting does not hold: a record names
            // the attendee as stored, so the absent id owes nothing.
            let mut probed: Vec<String> = expected.iter().map(|(id, _)| id.clone()).collect();
            probed.push(ABSENT_ATTENDEE_ID.to_string());

            // The store guard is taken and released inside this block: nothing below awaits
            // while it is held, exactly as the handlers render under it and deliver after.
            let rendered = {
                let held_store = store.lock();
                let stored = held_store
                    .meetings
                    .get(&admitted.meeting_id)
                    .unwrap_or_else(|| panic!("case {label:?}: the store holds no meeting"));
                let events: Vec<state::MeetingEvent<'_>> =
                    state::minted_attendee_events(stored, &probed).collect();
                let named: Vec<(&'static str, String, String)> = events
                    .iter()
                    .map(|event| {
                        let attendee = event
                            .attendee()
                            .unwrap_or_else(|| panic!("case {label:?}: an event names nobody"));
                        (
                            event.event_type(),
                            attendee.attendee_id.clone().unwrap_or_default(),
                            attendee.external_user_id.clone().unwrap_or_default(),
                        )
                    })
                    .collect();
                let records = state::meeting_notifications(stored, events, REGION);
                (named, records)
            };
            let (named, records) = rendered;

            let expected_named: Vec<(&'static str, String, String)> = expected
                .iter()
                .map(|(attendee_id, user)| {
                    (ATTENDEE_ADDED, attendee_id.clone(), (*user).to_string())
                })
                .collect();
            assert_eq!(
                named, expected_named,
                "case {label:?}: expected one AttendeeAdded per minted attendee in request \
                 order, got {named:?}"
            );

            // The records those events render as, which is what each configured target
            // receives.
            assert_eq!(
                records.len(),
                expected.len(),
                "case {label:?}: expected {} records, got {records:?}",
                expected.len()
            );
            for (record, (attendee_id, user)) in records.iter().zip(&expected) {
                assert_eq!(
                    record.event_type(),
                    ATTENDEE_ADDED,
                    "case {label:?}: expected {ATTENDEE_ADDED}, got {:?}",
                    record.event_type()
                );
                assert!(
                    !record.targets().is_empty(),
                    "case {label:?}: a record is owed to the configured target, got {:?}",
                    record.targets()
                );
                let payload: Value = serde_json::from_str(record.payload())
                    .unwrap_or_else(|_| panic!("case {label:?}: a record is not JSON"));
                assert_eq!(
                    detail_member(&payload, "eventType", &label),
                    ATTENDEE_ADDED,
                    "case {label:?}: expected {ATTENDEE_ADDED} in {payload:?}"
                );
                assert_eq!(
                    detail_member(&payload, "attendeeId", &label),
                    *attendee_id,
                    "case {label:?}: expected the minted AttendeeId in {payload:?}"
                );
                assert_eq!(
                    detail_member(&payload, "externalUserId", &label),
                    *user,
                    "case {label:?}: expected the identity the item named in {payload:?}"
                );
                assert_eq!(
                    detail_member(&payload, "meetingId", &label),
                    admitted.meeting_id,
                    "case {label:?}: expected the meeting the attendee was added to in \
                     {payload:?}"
                );
            }
        }
    }
}
