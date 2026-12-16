// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHEN a request-supplied capability set is judged, relative
//! to the identity the request names.
//!
//! The rule under test: a capability set a request CARRIES is judged against the meeting the
//! request names — the meeting's own `MeetingFeatures`, and whether its attendees'
//! capabilities are that meeting's to write at all — BEFORE the store is asked which
//! attendee that meeting holds, so a set the meeting does not admit is the modelled
//! `BadRequestException` (HTTP 400) whatever the `AttendeeId` beside it resolves to. The
//! documentation states that 400 unconditionally ("all API requests that include
//! `SendReceive`, `Send`, or `Receive` for `AttendeeCapabilities:Video` will be rejected
//! with ValidationError 400",
//! `smithy_query(query="doc",shape="UpdateAttendeeCapabilities")`), so the verdict follows
//! from the request and the meeting alone.
//!
//! The ordering is only between those two verdicts: a `MeetingId` the store cannot resolve
//! names no features to judge a set against, so such a request still earns the refusal the
//! pair of ids earns, whatever set it carried.
//!
//! The rows span the class the rule generalises over: each of the three documented
//! capability corner cases, crossed with WHAT the `AttendeeId` names (nothing at all, in
//! either case form; another meeting's attendee; an attendee this meeting held until it was
//! deleted; and — the control — an attendee this meeting really holds), crossed with whether
//! the meeting owns its attendees' capabilities at all (a plain meeting and a replica of
//! another).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capability_refusal_message::{
    call, capability_set, expected_refusal, get_attendee, new_attendee, new_meeting, router,
    update_capabilities, Reply,
};

/// A well-formed `GuidString` (modelled pattern
/// `^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$`) that names nothing here.
const ABSENT_GUID: &str = "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";

/// The same absent id in the pattern's upper-case form.
const UPPER_CASE_ABSENT_GUID: &str = "1A2B3C4D-5E6F-4A7B-8C9D-0E1F2A3B4C5D";

/// How a replica meeting refuses every request that would set its attendees' capabilities.
const REPLICA_REFUSAL: &str = "Cannot set capabilities for replica meeting attendees";

/// One row of the forbidden-set table: the meeting's `MeetingFeatures` with the effective
/// maximum resolutions they give it, and a set that meeting does not admit.
struct ForbiddenSet {
    case: &'static str,
    features: Option<Value>,
    video_resolution: &'static str,
    content_resolution: &'static str,
    audio: &'static str,
    video: &'static str,
    content: &'static str,
}

/// The three documented corner cases, each with a meeting that forbids the set beside it.
///
/// The documented defaults are `HD` for video and `FHD` for content
/// (`VideoFeatures$MaxResolution` / `ContentFeatures$MaxResolution`, "Defaults to …").
fn forbidden_sets() -> Vec<ForbiddenSet> {
    vec![
        ForbiddenSet {
            case: "video SendReceive in a Video:MaxResolution:None meeting",
            features: Some(json!({ "Video": { "MaxResolution": "None" } })),
            video_resolution: "None",
            content_resolution: "FHD",
            audio: "SendReceive",
            video: "SendReceive",
            content: "None",
        },
        ForbiddenSet {
            case: "video Receive in a Video:MaxResolution:None meeting",
            features: Some(json!({ "Video": { "MaxResolution": "None" } })),
            video_resolution: "None",
            content_resolution: "FHD",
            audio: "None",
            video: "Receive",
            content: "None",
        },
        ForbiddenSet {
            case: "content Send in a Content:MaxResolution:None meeting",
            features: Some(json!({ "Content": { "MaxResolution": "None" } })),
            video_resolution: "HD",
            content_resolution: "None",
            audio: "Send",
            video: "SendReceive",
            content: "Send",
        },
        ForbiddenSet {
            case: "content reception without video reception, default features",
            features: None,
            video_resolution: "HD",
            content_resolution: "FHD",
            audio: "None",
            video: "None",
            content: "SendReceive",
        },
        ForbiddenSet {
            case: "content reception with a video capability that only sends",
            features: None,
            video_resolution: "HD",
            content_resolution: "FHD",
            audio: "SendReceive",
            video: "Send",
            content: "Receive",
        },
    ]
}

/// What the `AttendeeId` of a row names, as a case name and the id itself.
type AttendeeCase = (&'static str, String);

/// Assert one reply is the modelled 400 `BadRequestException` carrying `message`.
fn assert_bad_request(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        (reply.status, reply.error_code.as_deref()),
        (400, Some("BadRequestException")),
        "case {case:?}: expected the modelled 400 BadRequestException, got {} {:?} with {:?}",
        reply.status,
        reply.error_code,
        reply.body
    );
    assert_eq!(
        reply.message().as_deref(),
        Some(message),
        "case {case:?}: expected Message {message:?}, got {:?}",
        reply.message()
    );
}

/// The `Capabilities` of the attendee a reply carries.
fn capabilities_of(reply: &Reply) -> Value {
    reply
        .body
        .get("Attendee")
        .and_then(|attendee| attendee.get("Capabilities"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Create a meeting replicating `primary` and answer its minted `MeetingId`.
///
/// `CreateMeetingRequest$PrimaryMeetingId` is what makes a meeting a replica of another
/// ("When specified, replicates the media from the primary meeting to the new meeting",
/// `smithy_query(query="doc",shape="CreateMeetingRequest",member="PrimaryMeetingId")`).
async fn new_replica(router: &MultiServiceRouter, token: &str, primary: &str) -> String {
    let reply = call(
        router,
        "POST",
        "/meetings",
        Some(&json!({
            "ClientRequestToken": token,
            "MediaRegion": "us-east-1",
            "ExternalMeetingId": format!("ext-{token}"),
            "PrimaryMeetingId": primary,
        })),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "CreateMeeting {token:?} replicating {primary:?}: expected 200, got {} with {:?}",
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

/// Delete one attendee of a meeting, so a row can name an `AttendeeId` the meeting HELD.
async fn delete_attendee(router: &MultiServiceRouter, meeting_id: &str, attendee_id: &str) {
    let reply = call(
        router,
        "DELETE",
        &format!("/meetings/{meeting_id}/attendees/{attendee_id}"),
        None,
    )
    .await;
    assert_eq!(
        reply.status, 204,
        "DeleteAttendee {attendee_id:?}: expected 204, got {} with {:?}",
        reply.status, reply.body
    );
}

/// A set the meeting's features forbid is refused with the modelled 400 and that rule's
/// sentence whatever the `AttendeeId` names — an attendee of the meeting, one of another
/// meeting, one the meeting no longer holds, or nothing at all — and writes nothing.
#[tokio::test]
async fn a_forbidden_capability_set_is_refused_before_the_attendee_id_is_resolved() {
    let router = router();
    // An attendee of a DIFFERENT meeting, so a row can name an id this service holds but
    // this meeting does not.
    let other_meeting = new_meeting(&router, "tok-prec-other", None).await;
    let other_attendee = new_attendee(&router, &other_meeting, "user-prec-other").await;
    let other_before = capabilities_of(&get_attendee(&router, &other_meeting, &other_attendee).await);

    for (index, row) in forbidden_sets().into_iter().enumerate() {
        let meeting_id = new_meeting(&router, &format!("tok-prec-{index}"), row.features).await;
        let held = new_attendee(&router, &meeting_id, &format!("user-prec-held-{index}")).await;
        let dropped = new_attendee(&router, &meeting_id, &format!("user-prec-gone-{index}")).await;
        delete_attendee(&router, &meeting_id, &dropped).await;
        let held_before = capabilities_of(&get_attendee(&router, &meeting_id, &held).await);

        let requested = capability_set(row.audio, row.video, row.content);
        let message = expected_refusal(
            row.video,
            row.content,
            row.video_resolution,
            row.content_resolution,
        )
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the row must name a set the meeting does not admit",
                row.case
            )
        });

        let attendees: Vec<AttendeeCase> = vec![
            ("an AttendeeId that names nothing", ABSENT_GUID.to_string()),
            (
                "an AttendeeId that names nothing, in upper case",
                UPPER_CASE_ABSENT_GUID.to_string(),
            ),
            ("another meeting's attendee", other_attendee.clone()),
            ("an attendee this meeting no longer holds", dropped.clone()),
            ("an attendee this meeting holds", held.clone()),
        ];
        for (attendee_case, attendee_id) in attendees {
            let case = format!("{} with {attendee_case}", row.case);
            let reply = update_capabilities(&router, &meeting_id, &attendee_id, &requested).await;
            assert_bad_request(&case, &reply, message);
        }

        // A refused call writes nothing: the attendee the meeting holds keeps the set it was
        // created with.
        let after = get_attendee(&router, &meeting_id, &held).await;
        assert_eq!(
            (after.status, capabilities_of(&after)),
            (200, held_before),
            "case {:?}: a refused update must leave the stored set alone, got {} with {:?}",
            row.case,
            after.status,
            capabilities_of(&after)
        );
    }

    // Nor did any row touch the other meeting's attendee it named.
    let after_other = get_attendee(&router, &other_meeting, &other_attendee).await;
    assert_eq!(
        (after_other.status, capabilities_of(&after_other)),
        (200, other_before),
        "case \"the other meeting's attendee\": a refused update must write nothing, \
         got {} with {:?}",
        after_other.status,
        capabilities_of(&after_other)
    );
}

/// A replica meeting does not own its attendees' capability set, so every request that would
/// set one is refused with the modelled 400 before the `AttendeeId` is resolved too.
#[tokio::test]
async fn a_replica_meeting_refuses_a_capability_write_before_the_attendee_id_is_resolved() {
    let router = router();
    let primary = new_meeting(&router, "tok-prec-primary", None).await;
    let replica = new_replica(&router, "tok-prec-replica", &primary).await;
    let held = new_attendee(&router, &replica, "user-prec-replica-held").await;
    let held_before = capabilities_of(&get_attendee(&router, &replica, &held).await);

    // Sets a NON-replica meeting with these features would admit, so the only reason any of
    // them is refused is the meeting the request names.
    let sets = [
        capability_set("SendReceive", "SendReceive", "SendReceive"),
        capability_set("None", "None", "None"),
        capability_set("Send", "Receive", "Receive"),
    ];
    let attendees: Vec<AttendeeCase> = vec![
        ("an AttendeeId that names nothing", ABSENT_GUID.to_string()),
        ("an attendee this replica holds", held.clone()),
    ];
    for requested in &sets {
        for (attendee_case, attendee_id) in &attendees {
            let case = format!("replica meeting, {requested} for {attendee_case}");
            let reply = update_capabilities(&router, &replica, attendee_id, requested).await;
            assert_bad_request(&case, &reply, REPLICA_REFUSAL);
        }
    }

    let after = get_attendee(&router, &replica, &held).await;
    assert_eq!(
        (after.status, capabilities_of(&after)),
        (200, held_before),
        "case \"a replica's held attendee\": a refused update must write nothing, \
         got {} with {:?}",
        after.status,
        capabilities_of(&after)
    );
}

/// The ordering is between the two verdicts only: a `MeetingId` this store cannot resolve
/// names no features to judge a set against, so such a request earns the refusal the PAIR of
/// ids earns — whatever set it carried — and a set the meeting admits leaves the pairing
/// refusal in place as well.
#[tokio::test]
async fn an_unresolvable_meeting_still_earns_the_refusal_its_pair_of_ids_earns() {
    let router = router();
    let meeting_id = new_meeting(&router, "tok-prec-pairing", None).await;
    let held = new_attendee(&router, &meeting_id, "user-prec-pairing").await;
    let ended_meeting = new_meeting(&router, "tok-prec-ended", None).await;
    let ended_attendee = new_attendee(&router, &ended_meeting, "user-prec-ended").await;
    let dropped = call(&router, "DELETE", &format!("/meetings/{ended_meeting}"), None).await;
    assert_eq!(
        dropped.status, 204,
        "DeleteMeeting: expected 204, got {} with {:?}",
        dropped.status, dropped.body
    );

    // A set NO meeting in this table admits (content reception without video reception),
    // beside one every meeting here admits.
    let forbidden = capability_set("SendReceive", "None", "SendReceive");
    let admissible = capability_set("SendReceive", "Receive", "None");

    // (case, MeetingId, AttendeeId, set, expected status, expected error, expected message)
    let rows: Vec<(&str, &str, &str, &Value, u16, &str, String)> = vec![
        (
            "a forbidden set for a MeetingId that never named a meeting",
            ABSENT_GUID,
            UPPER_CASE_ABSENT_GUID,
            &forbidden,
            404,
            "NotFoundException",
            format!("Meeting <{ABSENT_GUID}> not found"),
        ),
        (
            "a forbidden set for a meeting that has ended",
            ended_meeting.as_str(),
            ended_attendee.as_str(),
            &forbidden,
            404,
            "NotFoundException",
            "The meeting has ended".to_string(),
        ),
        (
            "a forbidden set for a held attendee paired with an absent meeting",
            ABSENT_GUID,
            held.as_str(),
            &forbidden,
            403,
            "ForbiddenException",
            format!("Attendee <{held}> is not in the meeting <{ABSENT_GUID}>"),
        ),
        (
            "an admissible set for an AttendeeId the live meeting does not hold",
            meeting_id.as_str(),
            UPPER_CASE_ABSENT_GUID,
            &admissible,
            403,
            "ForbiddenException",
            format!("Attendee <{UPPER_CASE_ABSENT_GUID}> is not in the meeting <{meeting_id}>"),
        ),
    ];
    for (case, meeting, attendee, requested, status, error_code, message) in rows {
        let reply = update_capabilities(&router, meeting, attendee, requested).await;
        assert_eq!(
            (reply.status, reply.error_code.as_deref()),
            (status, Some(error_code)),
            "case {case:?}: expected {status} {error_code}, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message().as_deref(),
            Some(message.as_str()),
            "case {case:?}: expected Message {message:?}, got {:?}",
            reply.message()
        );
    }

    // The attendee the live meeting holds is untouched by any of it, and the admissible set
    // is still applied when the ids do resolve.
    let applied = update_capabilities(&router, &meeting_id, &held, &admissible).await;
    assert_eq!(
        (applied.status, capabilities_of(&applied)),
        (200, admissible.clone()),
        "case \"an admissible set for ids that resolve\": expected 200 carrying the set, \
         got {} with {:?}",
        applied.status,
        capabilities_of(&applied)
    );
    let read_back = get_attendee(&router, &meeting_id, &held).await;
    assert_eq!(
        (read_back.status, capabilities_of(&read_back)),
        (200, admissible),
        "case \"an admissible set read back\": expected the applied set, got {} with {:?}",
        read_back.status,
        capabilities_of(&read_back)
    );
}
