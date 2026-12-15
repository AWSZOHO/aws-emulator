// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the co-requirement between a meeting's TOP maximum
//! resolution and the attendee count the request has to name beside it.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `chime` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal function's return value.
//!
//! The rule under test: the model documents the top value of each maximum-resolution axis
//! as legal only in a request that ALSO names its own attendee count.
//! `VideoFeatures$MaxResolution` states "Defaults to `HD`. To use `FHD`, you must also
//! provide a `MeetingFeatures:Attendee:MaxCount` value and override the default size limit
//! of 250 attendees." and `ContentFeatures$MaxResolution` states the same sentence for
//! `UHD` (`smithy_query(query="shape",shape="VideoFeatures")` /
//! `smithy_query(query="shape",shape="ContentFeatures")`,
//! `model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json"`).
//! `VideoResolution` and `ContentResolution` are enums, so the boundary validator admits
//! `FHD`/`UHD` on their own and the HANDLER is what relates the two members: a create asking
//! for the top value of an axis without the count is refused with the modelled
//! `BadRequestException` (HTTP 400) and stores nothing, while one that names the count — and
//! one that asks for any resolution below the top — is served and read back unchanged. This
//! is the same class of rule, and the same modelled refusal, as the documented-but-unmodelled
//! rules the same two requests carry on `MediaRegion`
//! (`tests/all/media_region_available_values.rs`) and on `ExternalMeetingId`
//! (`tests/all/external_user_id_rules.rs`).
//!
//! The tables span what the rule generalises over: BOTH axes (`Video` and `Content`) at
//! EVERY value their enums admit — not only the two the rule refuses — crossed with how the
//! request names its attendee count (no `Attendee` structure at all, one that carries no
//! `MaxCount`, and a named `MaxCount` at each published bound of `AttendeeMax` and between
//! them), and with which operation supplies the features (`CreateMeeting` and
//! `CreateMeetingWithAttendees`).

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{
    ops::types::shared_types::{CONTENT_RESOLUTION_VALUES, VIDEO_RESOLUTION_VALUES},
    EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The member a request has to name beside a top resolution, spelled as both documented
/// sentences spell it.
const ATTENDEE_MAX_COUNT_MEMBER: &str = "MeetingFeatures:Attendee:MaxCount";

/// The `MeetingFeatures` members the two maximum-resolution axes are asked for on
/// (`smithy_query(query="shape",shape="MeetingFeaturesConfiguration")`).
const VIDEO_FEATURE_MEMBER: &str = "Video";
const CONTENT_FEATURE_MEMBER: &str = "Content";

/// The TOP value of each axis — the one its `$MaxResolution` documentation admits only
/// beside the attendee count.
const TOP_VIDEO_RESOLUTION: &str = "FHD";
const TOP_CONTENT_RESOLUTION: &str = "UHD";

/// Every value the model's `VideoResolution` enum admits, written out from the model
/// (`smithy_query(query="shape",shape="VideoResolution")` -> `None | HD | FHD`), so the
/// table spans the whole axis rather than the one value the rule refuses.
const DOCUMENTED_VIDEO_RESOLUTIONS: &[&str] = &["None", "HD", "FHD"];

/// Every value the model's `ContentResolution` enum admits
/// (`smithy_query(query="shape",shape="ContentResolution")` -> `None | FHD | UHD`).
const DOCUMENTED_CONTENT_RESOLUTIONS: &[&str] = &["None", "FHD", "UHD"];

/// The published bounds of `MeetingFeatures.Attendee.MaxCount`, the member the rule asks a
/// request to name (`smithy_query(query="shape",shape="AttendeeMax")` -> `@range(min: 1,
/// max: 250)`).
const ATTENDEE_MAX_COUNT_BOUNDS: (i64, i64) = (1, 250);

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    fn text(&self, member: &str) -> Option<&str> {
        self.body.get(member).and_then(Value::as_str)
    }

    /// The `MeetingFeatures` of the `Meeting` a reply carries.
    fn meeting_features(&self) -> Option<&Value> {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingFeatures"))
    }

    /// The `MaxResolution` the reply reports for one axis, or `None` when the meeting
    /// carries no configuration for it.
    fn max_resolution(&self, axis: &str) -> Option<&str> {
        self.meeting_features()
            .and_then(|features| features.get(axis))
            .and_then(|axis| axis.get("MaxResolution"))
            .and_then(Value::as_str)
    }

    /// The `Attendee.MaxCount` the reply reports, or `None` when the meeting names none.
    fn max_count(&self) -> Option<i64> {
        self.meeting_features()
            .and_then(|features| features.get("Attendee"))
            .and_then(|attendee| attendee.get("MaxCount"))
            .and_then(Value::as_i64)
    }

    /// The `MeetingId` of the `Meeting` a reply carries.
    fn meeting_id(&self) -> String {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("response carries no Meeting.MeetingId: {self:?}"))
            .to_string()
    }
}

/// Which create took the `MeetingFeatures`: the two operations that accept them.
#[derive(Clone, Copy, Debug)]
enum Create {
    Meeting,
    MeetingWithAttendees,
}

impl Create {
    const ALL: [Create; 2] = [Create::Meeting, Create::MeetingWithAttendees];

    fn name(self) -> &'static str {
        match self {
            Create::Meeting => "CreateMeeting",
            Create::MeetingWithAttendees => "CreateMeetingWithAttendees",
        }
    }

    /// A short tag for this route, used to keep the `ClientRequestToken`s of the two
    /// creates distinct within one row.
    fn slug(self) -> &'static str {
        match self {
            Create::Meeting => "m",
            Create::MeetingWithAttendees => "mwa",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Create::Meeting => "/meetings",
            Create::MeetingWithAttendees => "/meetings?operation=create-attendees",
        }
    }
}

/// How a row names `MeetingFeatures.Attendee`.
#[derive(Clone, Copy, Debug)]
enum Count {
    /// No `Attendee` structure at all.
    Absent,
    /// An `Attendee` structure that carries no `MaxCount`, which names no count either.
    Unnamed,
    /// A `MaxCount`, at this value.
    Named(i64),
}

impl Count {
    /// Whether this row names a count, which is what the co-requirement asks of a request.
    fn names_a_count(self) -> bool {
        matches!(self, Count::Named(_))
    }

    /// The `MaxCount` a later read has to report back, or `None` when the row names none.
    fn max_count(self) -> Option<i64> {
        match self {
            Count::Named(max_count) => Some(max_count),
            _ => None,
        }
    }
}

/// The `MeetingFeatures` of one row, or `None` when the row names no feature at all (the
/// request then carries no `MeetingFeatures` member, which is what the documented defaults
/// are the meaning of).
fn features(video: Option<&str>, content: Option<&str>, count: Count) -> Option<Value> {
    let mut config = Map::new();
    if let Some(video) = video {
        config.insert("Video".to_string(), json!({ "MaxResolution": video }));
    }
    if let Some(content) = content {
        config.insert("Content".to_string(), json!({ "MaxResolution": content }));
    }
    match count {
        Count::Absent => {}
        Count::Unnamed => {
            config.insert("Attendee".to_string(), json!({}));
        }
        Count::Named(max_count) => {
            config.insert("Attendee".to_string(), json!({ "MaxCount": max_count }));
        }
    }
    (!config.is_empty()).then_some(Value::Object(config))
}

/// How a request asking for the top resolution of an axis without the count is refused, as
/// this service words it: fixed text naming the member that has to be supplied, as the
/// documentation spells it, and the axis setting that demanded it.
fn expected_message(feature_member: &str, resolution: &str) -> String {
    format!(
        "{ATTENDEE_MAX_COUNT_MEMBER} must be provided if MeetingFeatures is configured with \
         {feature_member}:MaxResolution:{resolution}"
    )
}

/// The refusal a row earns, restated from the documentation rather than from the handler:
/// a request that names no count may not ask for the top value of either axis.
///
/// A request at the top of BOTH axes breaks the rule twice; it is answered about `Video`,
/// the first axis `MeetingFeaturesConfiguration` declares, so one request gets one answer.
fn refusal_for(video: Option<&str>, content: Option<&str>, count: Count) -> Option<String> {
    if count.names_a_count() {
        return None;
    }
    if video == Some(TOP_VIDEO_RESOLUTION) {
        return Some(expected_message(VIDEO_FEATURE_MEMBER, TOP_VIDEO_RESOLUTION));
    }
    if content == Some(TOP_CONTENT_RESOLUTION) {
        return Some(expected_message(
            CONTENT_FEATURE_MEMBER,
            TOP_CONTENT_RESOLUTION,
        ));
    }
    None
}

/// The values of one axis a row may name: every value its enum admits, plus the axis left
/// out of the request entirely.
fn axis_values(documented: &[&'static str]) -> Vec<Option<&'static str>> {
    std::iter::once(None)
        .chain(documented.iter().copied().map(Some))
        .collect()
}

/// How a row names its count: both ways of naming none, and a `MaxCount` at each published
/// bound of `AttendeeMax` and between them.
fn count_values() -> Vec<Count> {
    vec![
        Count::Absent,
        Count::Unnamed,
        Count::Named(ATTENDEE_MAX_COUNT_BOUNDS.0),
        Count::Named(10),
        Count::Named(ATTENDEE_MAX_COUNT_BOUNDS.1),
    ]
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://meetings-chime.us-east-1.amazonaws.com{path}"))
            .header("authorization", SIGNED_FOR_CHIME)
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        // restJson1 carries the wire error code in `x-amzn-errortype`; fall back to the
        // body's `__type` so a missing header never reads as "no error code".
        let error_code = header_code.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        });
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// Mint a meeting through `create` with `features`. `CreateMeetingWithAttendees`
    /// carries one attendee, which is the least its model admits and fits inside every
    /// count a row names.
    async fn create(&self, create: Create, token: &str, features: Option<Value>) -> Reply {
        let mut request = json!({
            "ClientRequestToken": token,
            "MediaRegion": "us-east-1",
            "ExternalMeetingId": format!("ext-{token}"),
        });
        if let Some(features) = features {
            request["MeetingFeatures"] = features;
        }
        if matches!(create, Create::MeetingWithAttendees) {
            request["Attendees"] = json!([{ "ExternalUserId": format!("user-{token}") }]);
        }
        self.call("POST", create.path(), Some(&request)).await
    }

    /// Read a meeting back the way a later caller does.
    async fn get_meeting(&self, meeting_id: &str) -> Reply {
        self.call("GET", &format!("/meetings/{meeting_id}"), None)
            .await
    }
}

/// Bookkeeping of this file's own catalogs rather than a check of the service: the values
/// written out above from each enum's documentation are the values the model declares, so
/// no row below can pass against an axis that has quietly grown or lost a value.
#[test]
fn the_written_out_resolutions_are_the_modelled_enum_values() {
    for (axis, written, modelled) in [
        (
            "VideoResolution",
            DOCUMENTED_VIDEO_RESOLUTIONS,
            VIDEO_RESOLUTION_VALUES,
        ),
        (
            "ContentResolution",
            DOCUMENTED_CONTENT_RESOLUTIONS,
            CONTENT_RESOLUTION_VALUES,
        ),
    ] {
        let mut written: Vec<&str> = written.to_vec();
        written.sort_unstable();
        let mut modelled: Vec<&str> = modelled.to_vec();
        modelled.sort_unstable();
        assert_eq!(
            written, modelled,
            "case {axis:?}: expected the written-out values to be the modelled ones, got \
             {written:?} against {modelled:?}"
        );
    }
}

/// RULE: a create may ask for the top value of a maximum-resolution axis only when the same
/// request names its own `MeetingFeatures.Attendee.MaxCount` — otherwise it is refused with
/// the modelled `BadRequestException` (HTTP 400) and announces no meeting; every other
/// configuration is served and reported back by a later `GetMeeting` exactly as supplied.
#[tokio::test]
async fn the_top_resolution_of_an_axis_needs_the_requests_own_attendee_count() {
    let emulator = Emulator::new();
    let mut refused_rows = 0usize;
    let mut admitted_rows = 0usize;
    let mut index = 0usize;

    for video in axis_values(DOCUMENTED_VIDEO_RESOLUTIONS) {
        for content in axis_values(DOCUMENTED_CONTENT_RESOLUTIONS) {
            for count in count_values() {
                for create in Create::ALL {
                    index += 1;
                    let case = format!(
                        "video {video:?}, content {content:?}, count {count:?} ({})",
                        create.name()
                    );
                    let token = format!("tok-{index}-{}", create.slug());
                    let reply = emulator
                        .create(create, &token, features(video, content, count))
                        .await;

                    match refusal_for(video, content, count) {
                        Some(expected) => {
                            refused_rows += 1;
                            assert_eq!(
                                (
                                    reply.status,
                                    reply.error_code.as_deref(),
                                    reply.text("Message")
                                ),
                                (400, Some("BadRequestException"), Some(expected.as_str())),
                                "case {case:?}: expected the modelled 400 naming the member \
                                 that must be provided, got {} {:?} with {:?}",
                                reply.status,
                                reply.error_code,
                                reply.body
                            );
                            assert!(
                                reply.body.get("Meeting").is_none(),
                                "case {case:?}: a refused create must announce no meeting, \
                                 got {:?}",
                                reply.body
                            );
                        }
                        None => {
                            admitted_rows += 1;
                            assert_eq!(
                                (reply.status, reply.error_code.as_deref()),
                                (200, None),
                                "case {case:?}: expected 200, got {} {:?} with {:?}",
                                reply.status,
                                reply.error_code,
                                reply.body
                            );

                            // Read back through the implemented reader, so what is pinned
                            // is the STORED configuration rather than one create's answer.
                            let read = emulator.get_meeting(&reply.meeting_id()).await;
                            assert_eq!(
                                read.status, 200,
                                "case {case:?}: GetMeeting expected 200, got {} with {:?}",
                                read.status, read.body
                            );
                            assert_eq!(
                                (
                                    read.max_resolution(VIDEO_FEATURE_MEMBER),
                                    read.max_resolution(CONTENT_FEATURE_MEMBER),
                                    read.max_count()
                                ),
                                (video, content, count.max_count()),
                                "case {case:?}: expected GetMeeting to report the features \
                                 as supplied, got {:?}",
                                read.meeting_features()
                            );
                        }
                    }
                }
            }
        }
    }

    assert!(
        refused_rows > 0 && admitted_rows > 0,
        "the table must both refuse and admit configurations, got {refused_rows} refused \
         and {admitted_rows} admitted"
    );
}

/// The configurations the rule refuses: the top value of each axis, and of both at once,
/// asked for by a request that names no count either way of naming none.
fn configurations_without_the_count() -> Vec<(String, Option<Value>, String)> {
    let mut rows = Vec::new();
    for count in [Count::Absent, Count::Unnamed] {
        for (axis, video, content, member, resolution) in [
            (
                "the top video resolution",
                Some(TOP_VIDEO_RESOLUTION),
                None,
                VIDEO_FEATURE_MEMBER,
                TOP_VIDEO_RESOLUTION,
            ),
            (
                "the top content resolution",
                None,
                Some(TOP_CONTENT_RESOLUTION),
                CONTENT_FEATURE_MEMBER,
                TOP_CONTENT_RESOLUTION,
            ),
            (
                "the top video resolution beside a content resolution below the top",
                Some(TOP_VIDEO_RESOLUTION),
                Some("None"),
                VIDEO_FEATURE_MEMBER,
                TOP_VIDEO_RESOLUTION,
            ),
            (
                "the top content resolution beside a video resolution below the top",
                Some("HD"),
                Some(TOP_CONTENT_RESOLUTION),
                CONTENT_FEATURE_MEMBER,
                TOP_CONTENT_RESOLUTION,
            ),
            (
                "the top resolution of both axes",
                Some(TOP_VIDEO_RESOLUTION),
                Some(TOP_CONTENT_RESOLUTION),
                VIDEO_FEATURE_MEMBER,
                TOP_VIDEO_RESOLUTION,
            ),
        ] {
            rows.push((
                format!("{axis}, count {count:?}"),
                features(video, content, count),
                expected_message(member, resolution),
            ));
        }
    }
    rows
}

/// RULE (what a refusal leaves behind): a refused create stores NOTHING — not the meeting,
/// and not the idempotency record of the token it was sent with — so the same token,
/// re-sent with the count the rule asks for, mints a meeting carrying THAT configuration
/// rather than replaying anything the refused call left.
#[tokio::test]
async fn a_create_refused_for_the_missing_count_leaves_the_store_untouched() {
    let emulator = Emulator::new();
    // A count that is neither bound, so the corrected call cannot pass by answering with a
    // default.
    let corrected = Count::Named(7);

    for (index, (case, configuration, expected)) in
        configurations_without_the_count().into_iter().enumerate()
    {
        for create in Create::ALL {
            let name = create.name();
            let token = format!("tok-retry-{index}-{}", create.slug());
            let refused = emulator
                .create(create, &token, configuration.clone())
                .await;
            assert_eq!(
                (refused.status, refused.text("Message")),
                (400, Some(expected.as_str())),
                "case {case:?} ({name}): expected the create refused, got {} with {:?}",
                refused.status,
                refused.body
            );

            // The same configuration, now naming the count the rule asks for.
            let mut named = configuration.clone().unwrap_or_else(|| json!({}));
            named["Attendee"] = json!({ "MaxCount": corrected.max_count() });
            let accepted = emulator.create(create, &token, Some(named)).await;
            assert_eq!(
                (accepted.status, accepted.error_code.as_deref()),
                (200, None),
                "case {case:?} ({name}): the corrected create expected 200, got {} {:?} \
                 with {:?}",
                accepted.status,
                accepted.error_code,
                accepted.body
            );

            let read = emulator.get_meeting(&accepted.meeting_id()).await;
            assert_eq!(
                (read.status, read.max_count()),
                (200, corrected.max_count()),
                "case {case:?} ({name}): expected GetMeeting to report the corrected count, \
                 got {} with {:?}",
                read.status,
                read.body
            );
        }
    }
}

/// RULE (how the refusal reads): the sentence names the member the request has to supply
/// and the axis setting that demanded it, so a caller can correct the request from the
/// answer alone.
#[tokio::test]
async fn the_refusal_names_the_member_to_supply_and_the_axis_that_demanded_it() {
    let emulator = Emulator::new();

    for (index, (axis, video, content, resolution)) in [
        (
            VIDEO_FEATURE_MEMBER,
            Some(TOP_VIDEO_RESOLUTION),
            None,
            TOP_VIDEO_RESOLUTION,
        ),
        (
            CONTENT_FEATURE_MEMBER,
            None,
            Some(TOP_CONTENT_RESOLUTION),
            TOP_CONTENT_RESOLUTION,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for create in Create::ALL {
            let name = create.name();
            let token = format!("tok-words-{index}-{}", create.slug());
            let reply = emulator
                .create(create, &token, features(video, content, Count::Absent))
                .await;
            let message = reply.text("Message").unwrap_or_default().to_string();
            for expected in [
                ATTENDEE_MAX_COUNT_MEMBER.to_string(),
                format!("{axis}:MaxResolution:{resolution}"),
            ] {
                assert!(
                    message.contains(&expected),
                    "case {axis:?} ({name}): expected the refusal to name {expected:?}, got \
                     {message:?}"
                );
            }
        }
    }
}
