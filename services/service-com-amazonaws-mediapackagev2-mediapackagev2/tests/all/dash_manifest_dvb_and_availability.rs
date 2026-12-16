// SPDX-License-Identifier: CC0-1.0

//! What a submitted DASH manifest's own members are judged against before an origin endpoint
//! is stored with it, driven end-to-end over HTTP through the same router the emulator boots
//! and reusing the restJson1 client in `channel_lifecycle`.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than over one recorded
//! request:
//!
//! 1. A DASH manifest member the model documents for one DASH profile only is accepted only
//!    on a manifest whose own `Profiles` list names that profile, and is otherwise refused
//!    with the `ValidationExceptionType` the model names for that combination
//!    (`DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE`), with nothing stored. The members are
//!    the model's own: `CreateDashManifestConfiguration$DvbSettings` ("For endpoints that use
//!    the DVB-DASH profile only") and a base URL's `DvbPriority` and `DvbWeight` ("For use
//!    with DVB-DASH profiles only") — `smithy_query(query="shape",
//!    shape="CreateDashManifestConfiguration,DashBaseUrl,DashProfile")`, where `DashProfile`
//!    declares exactly one value, `DVB_DASH`.
//! 2. A submitted `AvailabilityStartTimeConfiguration.FixedAvailabilityStartTime` is judged
//!    against the three requirements its own doc states, none of which a constraint trait can
//!    carry on a timestamp: the value "must have hourly granularity, meaning that the
//!    minutes, seconds, and fractional seconds must be zero", "must be on or after
//!    `2024-01-01T00:00:00Z`" and "must be at least 14 days before the current time"
//!    (`smithy_query(query="shape",
//!    shape="DashAvailabilityStartTimeConfiguration")`). A value outside any of them is
//!    refused; a value inside all of them is stored and reported back.
//!
//! The rows differ along what each rule generalises over: which DVB-only member is carried
//! and which structure it sits in, how the profile list is spelled (absent, empty, naming the
//! profile), the list position of the base URL and of the DASH manifest the member sits on,
//! and — for the instant — which of the three requirements it falls outside, including each
//! published bound and one step past it. Every row is driven through BOTH writers of an
//! endpoint: the create, which must mint nothing when it refuses, and the update, which must
//! leave the stored endpoint and its entity tag exactly as they were.

use serde_json::{json, Value};

use crate::channel_lifecycle::{at, error_type, minimal_endpoint, Emulator};

/// The one value the model's `DashProfile` enum declares, and the profile every member in
/// rule 1 is documented for.
const DVB_DASH: &str = "DVB_DASH";

/// Seconds in an hour and in a day — the units the fixed availability start time's own
/// requirements are stated in ("hourly granularity", "at least 14 days before the current
/// time").
const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;

/// The published lower bound of `FixedAvailabilityStartTime` ("must be on or after
/// `2024-01-01T00:00:00Z`"), as epoch seconds.
const LOWER_BOUND_SECS: i64 = 1_704_067_200;

/// How far in the past the same member must be ("at least 14 days before the current time").
const MIN_AGE_DAYS: i64 = 14;

/// A font download block, with every member `DashDvbFontDownload` declares inside the
/// lengths and pattern the model puts on them.
fn font_download() -> Value {
    json!({
        "Url": "https://fonts.example.com/subtitles.woff",
        "MimeType": "font/woff",
        "FontFamily": "sans",
    })
}

/// An error-reporting block, with `DashDvbMetricsReporting`'s required URL and a
/// probability inside its `@range(1, 1000)`.
fn error_metrics() -> Value {
    json!([{"ReportingUrl": "https://metrics.example.com/report", "Probability": 10}])
}

/// The instant the rows are computed against: the current hour, so every derived value
/// already satisfies the granularity requirement and only the requirement a row is about
/// decides its outcome.
fn current_hour() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the host clock is at or after the Unix epoch")
        .as_secs() as i64;
    secs - secs.rem_euclid(HOUR)
}

/// An epoch second as restJson1 carries this member: the model puts `@timestampFormat
/// date-time` on `DashAvailabilityStartTimeConfiguration$FixedAvailabilityStartTime`, so it
/// travels as an ISO-8601 string rather than as epoch seconds.
fn iso(secs: i64) -> String {
    aws_smithy_types::DateTime::from_secs(secs)
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .expect("an epoch second renders as an ISO-8601 date-time")
}

/// A `CreateOriginEndpoint` / `UpdateOriginEndpoint` body publishing `manifests` as the
/// endpoint's DASH manifest set. CMAF is a container type that serves the DASH family.
pub(crate) fn endpoint_with_dash(manifests: Value) -> Value {
    json!({"ContainerType": "CMAF", "DashManifests": manifests})
}

/// What a write carrying the row's configuration must answer.
///
/// `pub(crate)` with [`Case`], [`drive`], [`endpoint_with_dash`] and [`dash_member`]: the
/// crate's other DASH-manifest suites judge the same class of rule over the same kind of
/// table, through both writers of an endpoint, so they drive it through this one harness.
pub(crate) enum Expected {
    /// 200, with these JSON pointers reporting these values on every projection of the
    /// endpoint. `Value::Null` means the endpoint reports no such member.
    Stored(Vec<(String, Value)>),
    /// 400 `ValidationException` carrying this `ValidationExceptionType`, naming this member
    /// path, and stating this requirement — with the store left alone.
    Refused {
        exception_type: &'static str,
        member: String,
        requirement: String,
    },
}

/// One row: the endpoint configuration a write submits, and what the service answers.
pub(crate) struct Case {
    pub(crate) label: String,
    pub(crate) body: Value,
    pub(crate) expected: Expected,
}

/// The `ValidationExceptionType` the model names for a DVB attribute carried without the
/// DVB-DASH profile.
const DVB_WITHOUT_PROFILE: &str = "DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE";

/// The `ValidationExceptionType` the enum carries for a member that is wrong in a way none
/// of its other values names — what a refused fixed availability start time reports, since
/// the enum names no value for that member.
const MEMBER_INVALID: &str = "MEMBER_INVALID";

/// The sentence a DVB-only member's refusal states, for the member a row carries.
fn dvb_requirement(label: &str) -> String {
    format!(
        "{label} can only be configured on a DASH manifest whose Profiles include \
         {DVB_DASH}. To use {label}, add the {DVB_DASH} profile to the manifest"
    )
}

/// The member path a DASH manifest's own member is at, as this service's validation
/// messages spell a list element.
pub(crate) fn dash_member(index: usize, member: &str) -> String {
    format!("dashManifests.{}.member.{member}", index + 1)
}

/// The rows about rule 1 — the members only a DVB-DASH manifest carries.
fn dvb_cases() -> Vec<Case> {
    vec![
        Case {
            label: "DvbSettings on a manifest that names no profile at all".to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "DvbSettings": {"FontDownload": font_download()},
            }])),
            expected: Expected::Refused {
                exception_type: DVB_WITHOUT_PROFILE,
                member: dash_member(0, "dvbSettings"),
                requirement: dvb_requirement("DvbSettings"),
            },
        },
        Case {
            label: "DvbSettings beside an EMPTY profile list, which the member's \
                    `@length(0, 5)` admits"
                .to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "Profiles": [],
                "DvbSettings": {"ErrorMetrics": error_metrics()},
            }])),
            expected: Expected::Refused {
                exception_type: DVB_WITHOUT_PROFILE,
                member: dash_member(0, "dvbSettings"),
                requirement: dvb_requirement("DvbSettings"),
            },
        },
        Case {
            label: "DvbSettings on the SECOND DASH manifest, while the first names the \
                    profile"
                .to_string(),
            body: endpoint_with_dash(json!([
                {
                    "ManifestName": "dvb",
                    "Profiles": [DVB_DASH],
                    "DvbSettings": {"FontDownload": font_download()},
                },
                {
                    "ManifestName": "plain",
                    "DvbSettings": {"FontDownload": font_download()},
                },
            ])),
            expected: Expected::Refused {
                exception_type: DVB_WITHOUT_PROFILE,
                member: dash_member(1, "dvbSettings"),
                requirement: dvb_requirement("DvbSettings"),
            },
        },
        Case {
            label: "a base URL's DvbPriority without the profile".to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "BaseUrls": [{"Url": "https://cdn.example.com/a", "DvbPriority": 1}],
            }])),
            expected: Expected::Refused {
                exception_type: DVB_WITHOUT_PROFILE,
                member: dash_member(0, "baseUrls.1.member.dvbPriority"),
                requirement: dvb_requirement("DvbPriority"),
            },
        },
        Case {
            label: "a base URL's DvbWeight at the SECOND position, without the profile"
                .to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "BaseUrls": [
                    {"Url": "https://cdn.example.com/a"},
                    {"Url": "https://cdn.example.com/b", "DvbWeight": 15000},
                ],
            }])),
            expected: Expected::Refused {
                exception_type: DVB_WITHOUT_PROFILE,
                member: dash_member(0, "baseUrls.2.member.dvbWeight"),
                requirement: dvb_requirement("DvbWeight"),
            },
        },
        Case {
            label: "DvbSettings on a manifest that names the profile: stored and echoed"
                .to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "Profiles": [DVB_DASH],
                "DvbSettings": {
                    "FontDownload": font_download(),
                    "ErrorMetrics": error_metrics(),
                },
            }])),
            expected: Expected::Stored(vec![
                (
                    "/DashManifests/0/DvbSettings/FontDownload/FontFamily".to_string(),
                    json!("sans"),
                ),
                (
                    "/DashManifests/0/DvbSettings/ErrorMetrics/0/Probability".to_string(),
                    json!(10),
                ),
                (
                    "/DashManifests/0/Profiles/0".to_string(),
                    json!(DVB_DASH),
                ),
            ]),
        },
        Case {
            label: "both base-URL members on a manifest that names the profile".to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "Profiles": [DVB_DASH],
                "BaseUrls": [{
                    "Url": "https://cdn.example.com/a",
                    "ServiceLocation": "a",
                    "DvbPriority": 1,
                    "DvbWeight": 100,
                }],
            }])),
            expected: Expected::Stored(vec![
                (
                    "/DashManifests/0/BaseUrls/0/DvbPriority".to_string(),
                    json!(1),
                ),
                (
                    "/DashManifests/0/BaseUrls/0/DvbWeight".to_string(),
                    json!(100),
                ),
            ]),
        },
        Case {
            label: "a base URL carrying NO DVB member, on a manifest that names no profile: \
                    the rule constrains nothing"
                .to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "BaseUrls": [{"Url": "https://cdn.example.com/a", "ServiceLocation": "a"}],
            }])),
            expected: Expected::Stored(vec![
                (
                    "/DashManifests/0/BaseUrls/0/ServiceLocation".to_string(),
                    json!("a"),
                ),
                ("/DashManifests/0/DvbSettings".to_string(), Value::Null),
            ]),
        },
    ]
}

/// The rows about rule 2 — the fixed availability start time, judged against `now`, the
/// instant the write is made at. Every instant is derived from the current hour, so a row
/// falls outside exactly the one requirement it is about.
fn availability_cases() -> Vec<Case> {
    let now_hour = current_hour();
    let fixed = |instant: &str| {
        endpoint_with_dash(json!([{
            "ManifestName": "dash",
            "AvailabilityStartTimeConfiguration": {"FixedAvailabilityStartTime": instant},
        }]))
    };
    let granularity = "Member must have hourly granularity, with zero minutes, seconds and \
                       fractional seconds"
        .to_string();
    let lower_bound = "Member must have a value on or after 2024-01-01T00:00:00Z".to_string();
    let recency =
        "Member must have a value at least 14 days before the current time".to_string();
    let member = dash_member(
        0,
        "availabilityStartTimeConfiguration.fixedAvailabilityStartTime",
    );
    let refused = |requirement: &String| Expected::Refused {
        exception_type: MEMBER_INVALID,
        member: member.clone(),
        requirement: requirement.clone(),
    };
    let old_enough = now_hour - (MIN_AGE_DAYS + 1) * DAY;
    vec![
        Case {
            label: "non-zero minutes".to_string(),
            body: fixed(&iso(old_enough + 34 * 60)),
            expected: refused(&granularity),
        },
        Case {
            label: "non-zero seconds".to_string(),
            body: fixed(&iso(old_enough + 56)),
            expected: refused(&granularity),
        },
        Case {
            label: "one second past the published lower bound, which is also off the hour"
                .to_string(),
            body: fixed(&iso(LOWER_BOUND_SECS + 1)),
            expected: refused(&granularity),
        },
        Case {
            label: "one hour BEFORE the published lower bound".to_string(),
            body: fixed(&iso(LOWER_BOUND_SECS - HOUR)),
            expected: refused(&lower_bound),
        },
        Case {
            label: "a year before the published lower bound".to_string(),
            body: fixed(&iso(LOWER_BOUND_SECS - 365 * DAY)),
            expected: refused(&lower_bound),
        },
        Case {
            label: "the current hour itself, which is not 14 days in the past".to_string(),
            body: fixed(&iso(now_hour)),
            expected: refused(&recency),
        },
        Case {
            label: "one hour less than 14 days in the past".to_string(),
            body: fixed(&iso(now_hour - MIN_AGE_DAYS * DAY + HOUR)),
            expected: refused(&recency),
        },
        Case {
            label: "one day less than 14 days in the past".to_string(),
            body: fixed(&iso(now_hour - (MIN_AGE_DAYS - 1) * DAY)),
            expected: refused(&recency),
        },
        Case {
            label: "the published lower bound itself, on the hour and long past".to_string(),
            body: fixed(&iso(LOWER_BOUND_SECS)),
            expected: Expected::Stored(vec![(
                "/DashManifests/0/AvailabilityStartTimeConfiguration/\
                 FixedAvailabilityStartTime"
                    .to_string(),
                json!(iso(LOWER_BOUND_SECS)),
            )]),
        },
        Case {
            label: "exactly 14 days before the current hour, the recency bound itself"
                .to_string(),
            body: fixed(&iso(now_hour - MIN_AGE_DAYS * DAY)),
            expected: Expected::Stored(vec![(
                "/DashManifests/0/AvailabilityStartTimeConfiguration/\
                 FixedAvailabilityStartTime"
                    .to_string(),
                json!(iso(now_hour - MIN_AGE_DAYS * DAY)),
            )]),
        },
        Case {
            label: "well past both bounds, beside the DASH settings the service applies"
                .to_string(),
            body: endpoint_with_dash(json!([{
                "ManifestName": "dash",
                "ManifestWindowSeconds": 120,
                "AvailabilityStartTimeConfiguration": {
                    "FixedAvailabilityStartTime": iso(old_enough),
                },
            }])),
            expected: Expected::Stored(vec![
                (
                    "/DashManifests/0/AvailabilityStartTimeConfiguration/\
                     FixedAvailabilityStartTime"
                        .to_string(),
                    json!(iso(old_enough)),
                ),
                (
                    "/DashManifests/0/ManifestWindowSeconds".to_string(),
                    json!(120),
                ),
            ]),
        },
        Case {
            label: "the offending instant on the SECOND DASH manifest, while the first is \
                    inside every bound"
                .to_string(),
            body: endpoint_with_dash(json!([
                {
                    "ManifestName": "good",
                    "AvailabilityStartTimeConfiguration": {
                        "FixedAvailabilityStartTime": iso(old_enough),
                    },
                },
                {
                    "ManifestName": "bad",
                    "AvailabilityStartTimeConfiguration": {
                        "FixedAvailabilityStartTime": iso(now_hour),
                    },
                },
            ])),
            expected: Expected::Refused {
                exception_type: MEMBER_INVALID,
                member: dash_member(
                    1,
                    "availabilityStartTimeConfiguration.fixedAvailabilityStartTime",
                ),
                requirement: recency.clone(),
            },
        },
    ]
}

/// Assert that `body` is this service's `ValidationException` carrying `exception_type`,
/// naming `member` in the message form this whole service states, and stating `requirement`.
fn assert_refused(
    case: &str,
    projection: &str,
    status: u16,
    body: &Value,
    exception_type: &str,
    member: &str,
    requirement: &str,
) {
    assert_eq!(
        status, 400,
        "case {case:?}: {projection} expected 400, got {status} {body}"
    );
    assert_eq!(
        error_type(body),
        "ValidationException",
        "case {case:?}: {projection} expected ValidationException, got {body}"
    );
    assert_eq!(
        body.get("ValidationExceptionType")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        exception_type,
        "case {case:?}: {projection} expected ValidationExceptionType {exception_type}, got \
         {body}"
    );
    let message = body
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let expected = format!("Validation error encountered at request.{member}: {requirement}");
    assert!(
        message.starts_with(&expected),
        "case {case:?}: {projection} expected a message starting {expected:?}, got {message:?}"
    );
}

/// Drive every row through both writers of an origin endpoint.
///
/// A refused row is asserted twice: on the create, which must mint nothing, and on an update
/// of an endpoint that already exists, which must leave it — and the entity tag its caller
/// holds — exactly as it was. A stored row is asserted on the create response, on a later
/// read, and on an update that re-submits the same configuration, so what the service stores
/// is what every projection reports.
pub(crate) async fn drive(prefix: &str, cases: Vec<Case>) {
    let emulator = Emulator::new();

    for (index, case) in cases.into_iter().enumerate() {
        let label = case.label.as_str();
        let group = format!("{prefix}-group-{index}");
        let channel = format!("{prefix}-channel-{index}");
        let endpoint = format!("{prefix}-endpoint-{index}");
        let (status, answer) = emulator.create_group(&group, json!({})).await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateChannelGroup expected 200, got {status} {answer}"
        );
        let (status, answer) = emulator
            .create_channel(&group, &channel, json!({"InputType": "CMAF"}))
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateChannel expected 200, got {status} {answer}"
        );

        let (status, created) = emulator
            .create_endpoint(&group, &channel, &endpoint, case.body.clone())
            .await;

        match &case.expected {
            Expected::Refused {
                exception_type,
                member,
                requirement,
            } => {
                assert_refused(
                    label,
                    "CreateOriginEndpoint",
                    status,
                    &created,
                    exception_type,
                    member,
                    requirement,
                );
                let (status, read) = emulator.get_endpoint(&group, &channel, &endpoint).await;
                assert_eq!(
                    status, 404,
                    "case {label:?}: a refused create must mint nothing, got {status} {read}"
                );

                // The same configuration through the update, against an endpoint that
                // exists: the same refusal, and the stored endpoint untouched.
                let (status, baseline) = emulator
                    .create_endpoint(&group, &channel, &endpoint, minimal_endpoint("CMAF"))
                    .await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: the baseline create expected 200, got {status} {baseline}"
                );
                let (status, answer) = emulator
                    .update_endpoint(&group, &channel, &endpoint, case.body.clone(), &[])
                    .await;
                assert_refused(
                    label,
                    "UpdateOriginEndpoint",
                    status,
                    &answer,
                    exception_type,
                    member,
                    requirement,
                );
                let (status, read) = emulator.get_endpoint(&group, &channel, &endpoint).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: the endpoint must still be readable, got {status} {read}"
                );
                assert_eq!(
                    read["ETag"], baseline["ETag"],
                    "case {label:?}: a refused update must not rotate the entity tag, got \
                     {read}"
                );
                assert_eq!(
                    read["DashManifests"], baseline["DashManifests"],
                    "case {label:?}: a refused update must leave the stored manifest set as \
                     it was, got {read}"
                );
            }
            Expected::Stored(pinned) => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: CreateOriginEndpoint expected 200, got {status} {created}"
                );
                let (status, read) = emulator.get_endpoint(&group, &channel, &endpoint).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: GetOriginEndpoint expected 200, got {status} {read}"
                );
                let (status, updated) = emulator
                    .update_endpoint(&group, &channel, &endpoint, case.body.clone(), &[])
                    .await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: UpdateOriginEndpoint expected 200, got {status} {updated}"
                );
                for (pointer, expected) in pinned {
                    for (projection, answer) in [
                        ("CreateOriginEndpoint", &created),
                        ("GetOriginEndpoint", &read),
                        ("UpdateOriginEndpoint", &updated),
                    ] {
                        let actual = at(answer, pointer);
                        assert_eq!(
                            &actual, expected,
                            "case {label:?}: {projection} {pointer} expected {expected}, got \
                             {actual}"
                        );
                    }
                }
            }
        }
    }
}

/// RULE — a DASH manifest member the model documents for the DVB-DASH profile only is
/// accepted only on a manifest whose own `Profiles` list names that profile, wherever the
/// member sits and whichever manifest of the set carries it; otherwise it is refused with the
/// model's own discriminator and nothing is stored.
#[tokio::test]
async fn a_dvb_only_member_needs_the_dvb_dash_profile_on_its_own_manifest() {
    drive("dash-dvb", dvb_cases()).await;
}

/// RULE — a submitted fixed availability start time is judged against the three requirements
/// its member's doc states (hourly granularity, on or after the published lower bound, and at
/// least 14 days before the current time); a value outside any of them is refused, and a
/// value inside all of them is stored and reported by every projection.
#[tokio::test]
async fn a_fixed_availability_start_time_is_judged_against_its_documented_requirements() {
    drive("dash-asst", availability_cases()).await;
}
