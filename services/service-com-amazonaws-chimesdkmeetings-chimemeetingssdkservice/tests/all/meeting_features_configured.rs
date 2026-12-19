// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHICH `MeetingFeatures` a created meeting carries.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `chime` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal function's return value.
//!
//! The rule under test: a feature configuration is a tree of OPTIONAL structures —
//! `Meeting$MeetingFeatures` targets `MeetingFeaturesConfiguration`, whose
//! `Audio`/`Video`/`Content`/`Attendee` members are all optional, and each of those targets
//! a structure whose own single setting (`AudioFeatures$EchoReduction`,
//! `VideoFeatures$MaxResolution`, `ContentFeatures$MaxResolution`,
//! `AttendeeFeatures$MaxCount`) is optional too, with no `@required` and no `@default`
//! anywhere in it
//! (`smithy_query(query="shape",shape="MeetingFeaturesConfiguration,AudioFeatures,VideoFeatures,ContentFeatures,AttendeeFeatures",
//! model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`).
//! A structure that names none of its settings therefore states nothing about the meeting,
//! so a created meeting holds the settings its request NAMED and nothing else: an axis that
//! names no setting is no configuration for that axis, and a request that names no setting
//! on any axis configures no features at all — the member is absent from the create's own
//! answer and from every later read of that meeting.
//!
//! The tables span what the rule generalises over: WHICH axis carries the empty structure
//! (each of the four on its own, all four at once, and the configuration object itself
//! empty), whether a named setting stands beside the empty ones, which of the two operations
//! that accept `MeetingFeatures` minted the meeting, and whether the projection is the
//! create's own answer or a later `GetMeeting`.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The attendee count a request has to name beside the TOP value of either maximum-resolution
/// axis (`VideoFeatures$MaxResolution`: "To use `FHD`, you must also provide a
/// `MeetingFeatures:Attendee:MaxCount` value"), so the fully-named row below is a
/// configuration this service admits.
const COUNT_BESIDE_A_TOP_RESOLUTION: i64 = 25;

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The `Meeting` a reply carries.
    fn meeting(&self) -> &Value {
        self.body
            .get("Meeting")
            .unwrap_or_else(|| panic!("response carries no Meeting: {self:?}"))
    }

    /// The `MeetingFeatures` of that meeting, or `None` when the member is absent.
    fn meeting_features(&self) -> Option<&Value> {
        self.meeting().get("MeetingFeatures")
    }

    fn meeting_id(&self) -> String {
        self.meeting()
            .get("MeetingId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("response carries no Meeting.MeetingId: {self:?}"))
            .to_string()
    }
}

/// Which create supplied the `MeetingFeatures`: the two operations that accept them.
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

    /// A short tag keeping the two creates' `ClientRequestToken`s distinct within one row.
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
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    /// Mint a meeting through `create`, carrying `features` when the row names a member at
    /// all. `CreateMeetingWithAttendees` carries one attendee, the least its model admits.
    async fn create(&self, create: Create, token: &str, features: Option<&Value>) -> Reply {
        let mut request = json!({
            "ClientRequestToken": token,
            "MediaRegion": "us-east-1",
            "ExternalMeetingId": format!("ext-{token}"),
        });
        if let Some(features) = features {
            request["MeetingFeatures"] = features.clone();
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

    /// Admit one attendee to a meeting, naming no capability set — which takes the
    /// meeting's own documented defaults.
    async fn create_attendee(&self, meeting_id: &str, external_user_id: &str) -> Reply {
        self.call(
            "POST",
            &format!("/meetings/{meeting_id}/attendees"),
            Some(&json!({ "ExternalUserId": external_user_id })),
        )
        .await
    }
}

/// One row: what the request names under `MeetingFeatures`, and what the meeting therefore
/// carries.
struct Row {
    case: &'static str,
    /// The request's `MeetingFeatures` member, or `None` for a request carrying none.
    requested: Option<Value>,
    /// The `MeetingFeatures` every projection of the minted meeting reports, or `None` when
    /// the member is absent from it.
    expected: Option<Value>,
}

/// The table: each axis carrying an empty structure on its own, all four at once, the
/// configuration object itself empty, and each of those beside a named setting — plus a
/// configuration naming every axis, which is reported in full.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no MeetingFeatures member at all",
            requested: None,
            expected: None,
        },
        Row {
            case: "an empty configuration object",
            requested: Some(json!({})),
            expected: None,
        },
        Row {
            case: "an empty Audio axis",
            requested: Some(json!({ "Audio": {} })),
            expected: None,
        },
        Row {
            case: "an empty Video axis",
            requested: Some(json!({ "Video": {} })),
            expected: None,
        },
        Row {
            case: "an empty Content axis",
            requested: Some(json!({ "Content": {} })),
            expected: None,
        },
        Row {
            case: "an empty Attendee axis",
            requested: Some(json!({ "Attendee": {} })),
            expected: None,
        },
        Row {
            case: "all four axes present and all four empty",
            requested: Some(json!({
                "Audio": {},
                "Video": {},
                "Content": {},
                "Attendee": {},
            })),
            expected: None,
        },
        Row {
            case: "a named echo reduction beside three empty axes",
            requested: Some(json!({
                "Audio": { "EchoReduction": "AVAILABLE" },
                "Video": {},
                "Content": {},
                "Attendee": {},
            })),
            expected: Some(json!({ "Audio": { "EchoReduction": "AVAILABLE" } })),
        },
        Row {
            case: "a named video resolution beside an empty Audio axis",
            requested: Some(json!({
                "Audio": {},
                "Video": { "MaxResolution": "HD" },
            })),
            expected: Some(json!({ "Video": { "MaxResolution": "HD" } })),
        },
        Row {
            case: "a named content resolution beside an empty Attendee axis",
            requested: Some(json!({
                "Content": { "MaxResolution": "FHD" },
                "Attendee": {},
            })),
            expected: Some(json!({ "Content": { "MaxResolution": "FHD" } })),
        },
        Row {
            case: "a named attendee count beside two empty axes",
            requested: Some(json!({
                "Audio": {},
                "Video": {},
                "Attendee": { "MaxCount": COUNT_BESIDE_A_TOP_RESOLUTION },
            })),
            expected: Some(json!({
                "Attendee": { "MaxCount": COUNT_BESIDE_A_TOP_RESOLUTION },
            })),
        },
        Row {
            case: "every axis naming its setting",
            requested: Some(json!({
                "Audio": { "EchoReduction": "UNAVAILABLE" },
                "Video": { "MaxResolution": "FHD" },
                "Content": { "MaxResolution": "UHD" },
                "Attendee": { "MaxCount": COUNT_BESIDE_A_TOP_RESOLUTION },
            })),
            expected: Some(json!({
                "Audio": { "EchoReduction": "UNAVAILABLE" },
                "Video": { "MaxResolution": "FHD" },
                "Content": { "MaxResolution": "UHD" },
                "Attendee": { "MaxCount": COUNT_BESIDE_A_TOP_RESOLUTION },
            })),
        },
    ]
}

/// RULE: a created meeting carries the feature settings its request NAMED and nothing else —
/// an axis structure naming none of its settings is no configuration for that axis, and a
/// request naming no setting on any axis configures no features at all, so the create's own
/// answer and every later read of that meeting leave the member out.
#[tokio::test]
async fn a_meeting_carries_only_the_feature_settings_its_create_named() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        for create in Create::ALL {
            let case = format!("{} ({})", row.case, create.name());
            let token = format!("tok-{index}-{}", create.slug());
            let created = emulator
                .create(create, &token, row.requested.as_ref())
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the create expected 200, got {} with {:?}",
                created.status, created.body
            );
            assert_eq!(
                created.meeting_features(),
                row.expected.as_ref(),
                "case {case:?}: expected the create to report MeetingFeatures {:?}, got {:?}",
                row.expected,
                created.meeting_features()
            );

            // The same meeting read back, so what is pinned is the STORED configuration
            // rather than one create's answer.
            let read = emulator.get_meeting(&created.meeting_id()).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetMeeting expected 200, got {} with {:?}",
                read.status, read.body
            );
            assert_eq!(
                read.meeting_features(),
                row.expected.as_ref(),
                "case {case:?}: expected GetMeeting to report MeetingFeatures {:?}, got {:?}",
                row.expected,
                read.meeting_features()
            );
        }
    }
}

/// RULE (what dropping an unconfigured axis leaves behind): a meeting that configures no
/// features runs at the documented defaults of an absent member, so an attendee admitted
/// to it without a capability set gets the default set — `SendReceive` on all three members,
/// which is what a meeting whose maximum resolutions are the documented `HD`/`FHD` gives.
#[tokio::test]
async fn a_meeting_whose_axes_named_nothing_runs_at_the_documented_defaults() {
    let emulator = Emulator::new();

    for (index, (case, requested)) in [
        ("no MeetingFeatures member at all", None),
        ("an empty configuration object", Some(json!({}))),
        (
            "all four axes present and all four empty",
            Some(json!({ "Audio": {}, "Video": {}, "Content": {}, "Attendee": {} })),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let token = format!("tok-defaults-{index}");
        let created = emulator
            .create(Create::Meeting, &token, requested.as_ref())
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create expected 200, got {} with {:?}",
            created.status, created.body
        );

        let attendee = emulator
            .create_attendee(&created.meeting_id(), &format!("user-{token}"))
            .await;
        assert_eq!(
            attendee.status, 200,
            "case {case:?}: CreateAttendee expected 200, got {} with {:?}",
            attendee.status, attendee.body
        );
        let capabilities = attendee
            .body
            .get("Attendee")
            .and_then(|attendee| attendee.get("Capabilities"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            capabilities,
            json!({
                "Audio": "SendReceive",
                "Video": "SendReceive",
                "Content": "SendReceive",
            }),
            "case {case:?}: expected the documented default capability set, got \
             {capabilities:?}"
        );
    }
}
