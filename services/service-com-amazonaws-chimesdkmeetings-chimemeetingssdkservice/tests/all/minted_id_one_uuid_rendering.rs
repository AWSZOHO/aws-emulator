// SPDX-License-Identifier: CC0-1.0

//! The ONE rendering behind every identifier this service MINTS.
//!
//! The rule under test: an id this service mints — a `MeetingId`, an `AttendeeId`, or the
//! `id` of a meeting-notification record — is the version-4 UUID text of the sixteen bytes
//! behind it: lowercase hexadecimal in the modelled `GuidString` groups
//! `^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$`
//! (`smithy_query(query="shape",shape="GuidString")`), carrying RFC 4122's version and
//! variant bits. Every assertion below states that rule the one way the workspace states
//! it, `service_common::uuid_from_random_bytes`: an id is re-rendered FROM THE BYTES IT
//! ITSELF SPELLS and must come back byte for byte, which holds only when the groups, the
//! alphabet, the version nibble and the variant bits are all the shared layout's.
//!
//! Both id-minting paths of this crate are driven, since each used to state that layout for
//! itself: the store's own minting primitive, reached through every creation route
//! (`CreateMeeting`, `CreateAttendee`, `BatchCreateAttendee`,
//! `CreateMeetingWithAttendees`), and the record id rendered for a meeting's notification
//! targets. The rows differ along what the rule generalises over: which route minted the
//! id, how many ids one call minted (none, one, several), and which kind of identifier it
//! is — and every minted id is also read back through `GetMeeting`/`GetAttendee`, so the
//! rendering a creation answered with is the one a later reader sees.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

use crate::capability_refusal_message::{call, Reply};

/// The Region every call below is signed for and every meeting is created in.
const REGION: &str = "us-east-1";

/// The group widths of the modelled `GuidString` pattern
/// `^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$`
/// (`smithy_query(query="shape",shape="GuidString",
/// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`),
/// spelled out here rather than imported so a wrong constant in the implementation cannot
/// make this suite pass.
const GUID_GROUP_WIDTHS: [usize; 5] = [8, 4, 4, 4, 12];

/// The emulator under test, with the engine the minted ids are read back through.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A `NotificationsConfiguration` naming one resource target of this emulator, so the
/// meeting's lifecycle changes are owed records — and therefore record ids — at all.
fn notification_targets() -> Value {
    json!({
        "SnsTopicArn": format!(
            "arn:aws:sns:{REGION}:{}:chime-meeting-events",
            ::engine::emulator_account_id()
        )
    })
}

/// The sixteen bytes `id` SPELLS, or `None` when its groups are not the modelled widths of
/// hexadecimal.
fn guid_bytes(id: &str) -> Option<[u8; 16]> {
    let groups: Vec<&str> = id.split('-').collect();
    if groups.len() != GUID_GROUP_WIDTHS.len() {
        return None;
    }
    if !groups
        .iter()
        .zip(GUID_GROUP_WIDTHS)
        .all(|(group, width)| group.len() == width)
    {
        return None;
    }
    let decoded = hex::decode(groups.concat()).ok()?;
    <[u8; 16]>::try_from(decoded.as_slice()).ok()
}

/// Every id one row minted, each with the case label naming where it came from.
#[derive(Default)]
struct Minted {
    ids: Vec<(String, String)>,
}

impl Minted {
    fn record(&mut self, case: &str, id: &str) {
        self.ids.push((case.to_string(), id.to_string()));
    }
}

/// Assert each id is in the one shared rendering, and that no two calls minted the same one.
fn assert_one_rendering(minted: &Minted, seen: &mut BTreeSet<String>) {
    for (case, id) in &minted.ids {
        let bytes = guid_bytes(id).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the modelled GuidString groups of hexadecimal, \
                 got {id:?}"
            )
        });
        assert_eq!(
            &::service_common::uuid_from_random_bytes(bytes),
            id,
            "case {case:?}: expected the shared version-4 UUID rendering of the bytes the \
             id spells, got {id:?}"
        );
        assert!(
            seen.insert(id.clone()),
            "case {case:?}: expected an id no earlier call minted, got {id:?}"
        );
    }
}

/// The member `member` of `record`, as a string.
fn string_member(record: &Value, member: &str, case: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: member `{member}` is not a string in {record:?}"))
        .to_string()
}

/// The `Attendees` a list route answered with.
fn answered_attendees(reply: &Reply, case: &str) -> Vec<Value> {
    match reply.body.get("Attendees") {
        Some(Value::Array(records)) => records.clone(),
        other => panic!("case {case:?}: member `Attendees` is not a list: {other:?}"),
    }
}

/// A creation route that mints ids.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// `POST /meetings`, then one `POST /meetings/{MeetingId}/attendees` per identity.
    CreateMeetingThenAttendees,
    /// `POST /meetings`, then one `POST /meetings/{MeetingId}/attendees?operation=batch-create`
    /// carrying every identity.
    BatchCreateAttendee,
    /// `POST /meetings?operation=create-attendees`: the meeting and its attendees in one call.
    CreateMeetingWithAttendees,
}

impl Route {
    fn name(self) -> &'static str {
        match self {
            Route::CreateMeetingThenAttendees => "CreateMeeting + CreateAttendee",
            Route::BatchCreateAttendee => "BatchCreateAttendee",
            Route::CreateMeetingWithAttendees => "CreateMeetingWithAttendees",
        }
    }
}

/// One row: the route the ids are minted through, and the identities it asks for.
struct Case {
    route: Route,
    users: &'static [&'static str],
}

impl Case {
    fn label(&self) -> String {
        format!("{} for {} attendees", self.route.name(), self.users.len())
    }
}

/// The rows: every creation route, over calls that mint no attendee, one, and several.
fn cases() -> Vec<Case> {
    vec![
        Case {
            route: Route::CreateMeetingThenAttendees,
            users: &[],
        },
        Case {
            route: Route::CreateMeetingThenAttendees,
            users: &["solo"],
        },
        Case {
            route: Route::CreateMeetingThenAttendees,
            users: &["first", "second", "third"],
        },
        Case {
            route: Route::BatchCreateAttendee,
            users: &["batched"],
        },
        Case {
            route: Route::BatchCreateAttendee,
            users: &["batched-one", "batched-two", "batched-three"],
        },
        Case {
            route: Route::CreateMeetingWithAttendees,
            users: &["joined"],
        },
        Case {
            route: Route::CreateMeetingWithAttendees,
            users: &["joined-one", "joined-two"],
        },
    ]
}

/// Create a meeting whose create names a notification target and answer its `MeetingId`.
async fn create_meeting(router: &MultiServiceRouter, token: &str, case: &str) -> String {
    let reply = call(
        router,
        "POST",
        "/meetings",
        Some(&json!({
            "ClientRequestToken": token,
            "MediaRegion": REGION,
            "ExternalMeetingId": format!("ext-{token}"),
            "NotificationsConfiguration": notification_targets(),
        })),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: CreateMeeting expected 200, got {} with {:?}",
        reply.status, reply.body
    );
    string_member(
        &reply.body.get("Meeting").cloned().unwrap_or(Value::Null),
        "MeetingId",
        case,
    )
}

/// Drive `case`'s route and answer the `MeetingId` it minted together with every id minted
/// along the way.
async fn mint(router: &MultiServiceRouter, case: &Case, token: &str) -> (String, Minted) {
    let label = case.label();
    let mut minted = Minted::default();
    let meeting_id = match case.route {
        Route::CreateMeetingThenAttendees => {
            let meeting_id = create_meeting(router, token, &label).await;
            for user in case.users {
                let reply = call(
                    router,
                    "POST",
                    &format!("/meetings/{meeting_id}/attendees"),
                    Some(&json!({ "ExternalUserId": user })),
                )
                .await;
                assert_eq!(
                    reply.status, 200,
                    "case {label:?}: CreateAttendee {user:?} expected 200, got {} with {:?}",
                    reply.status, reply.body
                );
                let record = reply.body.get("Attendee").cloned().unwrap_or(Value::Null);
                minted.record(
                    &format!("{label}: AttendeeId"),
                    &string_member(&record, "AttendeeId", &label),
                );
            }
            meeting_id
        }
        Route::BatchCreateAttendee => {
            let meeting_id = create_meeting(router, token, &label).await;
            let items: Vec<Value> = case
                .users
                .iter()
                .map(|user| json!({ "ExternalUserId": user }))
                .collect();
            let reply = call(
                router,
                "POST",
                &format!("/meetings/{meeting_id}/attendees?operation=batch-create"),
                Some(&json!({ "Attendees": items })),
            )
            .await;
            assert_eq!(
                reply.status, 200,
                "case {label:?}: expected 200, got {} with {:?}",
                reply.status, reply.body
            );
            for record in answered_attendees(&reply, &label) {
                minted.record(
                    &format!("{label}: AttendeeId"),
                    &string_member(&record, "AttendeeId", &label),
                );
            }
            meeting_id
        }
        Route::CreateMeetingWithAttendees => {
            let items: Vec<Value> = case
                .users
                .iter()
                .map(|user| json!({ "ExternalUserId": user }))
                .collect();
            let reply = call(
                router,
                "POST",
                "/meetings?operation=create-attendees",
                Some(&json!({
                    "ClientRequestToken": token,
                    "MediaRegion": REGION,
                    "ExternalMeetingId": format!("ext-{token}"),
                    "NotificationsConfiguration": notification_targets(),
                    "Attendees": items,
                })),
            )
            .await;
            assert_eq!(
                reply.status, 200,
                "case {label:?}: expected 200, got {} with {:?}",
                reply.status, reply.body
            );
            for record in answered_attendees(&reply, &label) {
                minted.record(
                    &format!("{label}: AttendeeId"),
                    &string_member(&record, "AttendeeId", &label),
                );
            }
            string_member(
                &reply.body.get("Meeting").cloned().unwrap_or(Value::Null),
                "MeetingId",
                &label,
            )
        }
    };
    minted.record(&format!("{label}: MeetingId"), &meeting_id);
    (meeting_id, minted)
}

/// Every id every creation route mints, and the `id` of the record the same meeting's
/// notification target is owed, are rendered by the one shared version-4 UUID layout — and
/// the ids a creation answered with are the ids a later read reports.
#[tokio::test]
async fn every_minted_identifier_is_in_the_one_uuid_rendering() {
    let (router, engine) = emulator();
    let store = state::service_state(&*engine).expect("the Chime SDK Meetings store");
    // Every id minted anywhere in this run: no two calls, and no two kinds of identifier,
    // may mint the same value.
    let mut seen = BTreeSet::new();

    for (row, case) in cases().into_iter().enumerate() {
        let label = case.label();
        // The token names the row rather than the case's prose, so every create carries a
        // value the modelled `ClientRequestToken` admits.
        let token = format!("tok-{row}");
        let (meeting_id, mut minted) = mint(&router, &case, &token).await;

        // The record id the meeting's configured target is owed, rendered from the meeting
        // AS STORED — the second path that mints an id in this form. The guard is taken and
        // released inside this block, exactly as the handlers render under it.
        let records = {
            let held_store = store.lock();
            let stored = held_store
                .meetings
                .get(&meeting_id)
                .unwrap_or_else(|| panic!("case {label:?}: the store holds no meeting"));
            state::meeting_notifications(stored, [state::MeetingEvent::MeetingStarted], REGION)
        };
        assert_eq!(
            records.len(),
            1,
            "case {label:?}: expected one record for the configured target, got {}",
            records.len()
        );
        for record in &records {
            let payload: Value = serde_json::from_str(record.payload())
                .unwrap_or_else(|_| panic!("case {label:?}: a record is not JSON"));
            minted.record(
                &format!("{label}: record id"),
                &string_member(&payload, "id", &label),
            );
        }

        assert_one_rendering(&minted, &mut seen);

        // What a later reader sees: the same ids, through the reads that report them.
        let read_meeting = call(&router, "GET", &format!("/meetings/{meeting_id}"), None).await;
        assert_eq!(
            read_meeting.status, 200,
            "case {label:?}: GetMeeting expected 200, got {} with {:?}",
            read_meeting.status, read_meeting.body
        );
        assert_eq!(
            string_member(
                &read_meeting.body.get("Meeting").cloned().unwrap_or(Value::Null),
                "MeetingId",
                &label,
            ),
            meeting_id,
            "case {label:?}: GetMeeting reports a MeetingId the create did not mint"
        );
        for (minted_case, id) in &minted.ids {
            if !minted_case.ends_with("AttendeeId") {
                continue;
            }
            let read_attendee = call(
                &router,
                "GET",
                &format!("/meetings/{meeting_id}/attendees/{id}"),
                None,
            )
            .await;
            assert_eq!(
                read_attendee.status, 200,
                "case {label:?}: GetAttendee {id:?} expected 200, got {} with {:?}",
                read_attendee.status, read_attendee.body
            );
            assert_eq!(
                &string_member(
                    &read_attendee
                        .body
                        .get("Attendee")
                        .cloned()
                        .unwrap_or(Value::Null),
                    "AttendeeId",
                    &label,
                ),
                id,
                "case {label:?}: GetAttendee reports an AttendeeId the create did not mint"
            );
        }
    }
}
