// SPDX-License-Identifier: CC0-1.0

//! The FRACTION every instant a recorded resource of this service serves carries.
//!
//! # The rule under test
//!
//! Every `@timestampFormat("date-time")` member reporting an instant this service RECORDED
//! serves a UTC RFC 3339 instant whose fractional-second part names whole MILLISECONDS, so
//! it is at most three digits wide — whatever resource family serves it, whatever the member
//! is called, and whether it is read back from the one resource or from the listing that
//! resource appears in. An Amazon Bedrock control-plane record holds its instants at
//! millisecond resolution, so the finer reading of the clock the instant came from is no part
//! of what a client is handed: a strict RFC 3339 reader either refuses a finer fraction or
//! silently shortens it, and a client that round-trips the value through a millisecond clock
//! can then never reproduce the value it was given.
//!
//! `recorded_instant_precision.rs` drives that rule over the Automated Reasoning policy, the
//! guardrail, the marketplace model endpoint, the Provisioned Throughput and the build
//! workflow. This suite drives it over the resource families BESIDE those, and over every
//! `date-time` member their responses carry — found by WALKING the response body rather than
//! named one by one, so a member no row of this suite names is covered as well.
//!
//! # What the tables below generalise over
//!
//! 1. The sub-second offset the stored record holds, spanning the span a millisecond
//!    truncation can move: none at all, a single nanosecond, one nanosecond short of a
//!    millisecond, exactly a millisecond, a millisecond and a half, an offset a wall clock
//!    hands over, and one nanosecond short of a whole second. Every offset is FIXED in the
//!    store, so no row depends on what the host clock happened to hand the create, and each
//!    row can therefore pin the whole instant a member must serve rather than its shape
//!    alone.
//! 2. The resource family: a custom prompt router, an application inference profile — a row a
//!    CALL created in a catalogue whose published rows carry the finer instants their own
//!    publication states (`date_time_fraction_wire_form.rs` pins those), which is why each
//!    listing below is filtered to the rows this service recorded — and the Automated
//!    Reasoning policy listing the recorded divergence was found on, whose summaries are
//!    walked here rather than read member by member.
//! 3. The view each instant is served through: the read of one resource and the listing it
//!    appears in, with two resources of every family stored, so a listing carries more than
//!    one row and a row reporting another resource's instant would be caught too.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, epoch_millis, label, Emulator, Reply};

/// The most fractional-second digits an instant this service recorded may be served with: a
/// control-plane record holds its instants at millisecond resolution.
const MILLISECOND_DIGITS: usize = 3;

/// Nanoseconds in one millisecond, the resolution a recorded instant is served at.
const NANOS_PER_MILLISECOND: u32 = 1_000_000;

/// The whole seconds every row places its stored instants at: a fixed second, so the rows
/// are independent of the host's clock.
const AT_SECONDS: u64 = 1_730_743_341;

/// One row of the offset table: a sub-second offset a clock can hand the service, and the
/// whole milliseconds the served instant must then name.
struct OffsetCase {
    /// What the row contributes: the sub-second offset it stands for.
    case: &'static str,
    /// The nanoseconds past the whole second the stored instant carries.
    nanos: u32,
    /// The whole milliseconds past that second the served instant must name.
    millis: u32,
}

const OFFSET_CASES: &[OffsetCase] = &[
    OffsetCase {
        case: "a whole second",
        nanos: 0,
        millis: 0,
    },
    OffsetCase {
        case: "a single nanosecond",
        nanos: 1,
        millis: 0,
    },
    OffsetCase {
        case: "one nanosecond short of a millisecond",
        nanos: 999_999,
        millis: 0,
    },
    OffsetCase {
        case: "exactly one millisecond",
        nanos: 1_000_000,
        millis: 1,
    },
    OffsetCase {
        case: "a millisecond and a half",
        nanos: 1_500_000,
        millis: 1,
    },
    OffsetCase {
        case: "a sub-second offset a wall clock hands over",
        nanos: 330_251_714,
        millis: 330,
    },
    OffsetCase {
        case: "one nanosecond short of a whole second",
        nanos: 999_999_999,
        millis: 999,
    },
];

impl OffsetCase {
    /// The instant a record of this row holds.
    fn stored(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::new(AT_SECONDS, self.nanos)
    }

    /// The instant every member reporting that record's own instant must serve, in whole
    /// milliseconds since the epoch.
    fn served_millis(&self) -> i64 {
        i64::try_from(AT_SECONDS).expect("the table's second fits a wire timestamp") * 1_000
            + i64::from(self.millis)
    }
}

// ---------------------------------------------------------------------------------------
// Reading the instants a response serves.
// ---------------------------------------------------------------------------------------

/// The fractional-second digits of an RFC 3339 instant, empty when it carries none.
fn fraction_of(instant: &str) -> &str {
    instant
        .strip_suffix('Z')
        .unwrap_or(instant)
        .split_once('.')
        .map_or("", |(_, fraction)| fraction)
}

/// Whether `text` is an instant a `date-time` member served: a UTC RFC 3339 instant the wire
/// codec reads back.
fn is_served_instant(text: &str) -> bool {
    text.contains('T')
        && text.ends_with('Z')
        && ::aws_smithy_types::DateTime::from_str(
            text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .is_ok()
}

/// Every instant-shaped string `value` carries, each with the JSON path it was found at, so
/// a member this suite never names is still checked and still named when it fails.
fn instants_in(path: &str, value: &Value, found: &mut Vec<(String, String)>) {
    match value {
        Value::String(text) => {
            if is_served_instant(text) {
                found.push((path.to_string(), text.clone()));
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                instants_in(&format!("{path}[{index}]"), item, found);
            }
        }
        Value::Object(members) => {
            for (name, member) in members {
                instants_in(&format!("{path}.{name}"), member, found);
            }
        }
        _ => {}
    }
}

/// Assert every instant `body` serves is a UTC instant of whole milliseconds written with at
/// most [`MILLISECOND_DIGITS`] fractional digits, and hand back how many were found so a
/// caller can refuse a view that served none.
fn assert_served_instants(case: &str, body: &Value) -> usize {
    let mut found: Vec<(String, String)> = Vec::new();
    instants_in("$", body, &mut found);
    for (path, text) in &found {
        let fraction = fraction_of(text);
        let digits_only = fraction.bytes().all(|byte| byte.is_ascii_digit());
        assert!(
            fraction.len() <= MILLISECOND_DIGITS && digits_only,
            "case {case} / {path}: expected at most {MILLISECOND_DIGITS} fractional-second \
             digits, got {fraction:?} in {text:?}"
        );
        let parsed = ::aws_smithy_types::DateTime::from_str(
            text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .unwrap_or_else(|error| {
            panic!(
                "case {case} / {path}: {text:?} does not parse as an RFC 3339 date-time: {error}"
            )
        });
        assert_eq!(
            parsed.subsec_nanos() % NANOS_PER_MILLISECOND,
            0,
            "case {case} / {path}: expected an instant of whole milliseconds, got {text:?}"
        );
    }
    found.len()
}

/// Assert `value` serves each member of `members` as the instant `expected_millis` names.
fn assert_reports_instant(case: &str, value: &Value, members: &[&str], expected_millis: i64) {
    for member in members {
        let text = value
            .get(*member)
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case}: the response must carry {member}, got {value:?}")
            })
            .to_string();
        let reported = epoch_millis(case, &text);
        assert_eq!(
            reported, expected_millis,
            "case {case} / {member}: expected the instant {expected_millis} ms after the epoch, \
             got {text:?} ({reported} ms)"
        );
    }
}

/// The row of `rows` whose `member` is `value`, panicking when the listing carries none.
fn row_where(case: &str, rows: &[Value], member: &str, value: &str) -> Value {
    rows.iter()
        .find(|row| row.get(member).and_then(Value::as_str) == Some(value))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case}: the listing must carry the row {value:?}, got {rows:?}")
        })
}

/// The rows a listing reported under `member`.
fn rows_of(case: &str, listing: &Reply, member: &str) -> Vec<Value> {
    assert_eq!(
        listing.status, 200,
        "case {case}: the listing must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    listing
        .get(member)
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: {member} must be a present array, got {:?}",
                listing.body
            )
        })
        .clone()
}

// ---------------------------------------------------------------------------------------
// A custom prompt router: createdAt and updatedAt.
// ---------------------------------------------------------------------------------------

/// Foundation-model ARNs `PromptRouterTargetModel$modelArn` admits
/// (`smithy_query(query="shape",shape="PromptRouterTargetModel")`).
const ROUTER_MODEL_ARNS: &[&str] = &[
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-pro-v1:0",
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0",
];

/// `PromptRouterType`'s value for a router a caller created, which `typeEquals` filters the
/// listing by (`smithy_query(query="operation",operation="ListPromptRouters")`).
const ROUTER_TYPE_CUSTOM: &str = "custom";

/// A `responseQualityDifference` the routing criteria accepts.
const ROUTER_QUALITY_DIFFERENCE: f64 = 5.0;

async fn create_prompt_router(emu: &Emulator, name: &str) -> String {
    let reply = emu
        .call(
            "POST",
            "/prompt-routers",
            Some(json!({
                "promptRouterName": name,
                "models": [{ "modelArn": ROUTER_MODEL_ARNS[0] }],
                "fallbackModel": { "modelArn": ROUTER_MODEL_ARNS[1] },
                "routingCriteria": { "responseQualityDifference": ROUTER_QUALITY_DIFFERENCE },
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: CreatePromptRouter must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.text("promptRouterArn")
}

/// Fix the two instants every stored prompt router holds at `at`.
fn fix_prompt_router_instants(emu: &Emulator, at: SystemTime) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    for record in store.prompt_routers.values_mut() {
        record.created_at = at;
        record.updated_at = at;
    }
}

#[tokio::test]
async fn a_prompt_router_serves_its_instants_at_whole_milliseconds() {
    let emu = emulator();
    let mut routers: Vec<String> = Vec::new();
    for name in ["served instant router", "served-instant-router-two"] {
        routers.push(create_prompt_router(&emu, name).await);
    }

    for row in OFFSET_CASES {
        fix_prompt_router_instants(&emu, row.stored());
        let expected = row.served_millis();

        // The listing is filtered to the routers a CALL created: the routers Amazon Bedrock
        // publishes are no record of this service and report the instants their own
        // publication states.
        let listing = emu
            .call(
                "GET",
                &format!("/prompt-routers?type={ROUTER_TYPE_CUSTOM}"),
                None,
            )
            .await;
        let rows = rows_of(row.case, &listing, "promptRouterSummaries");
        assert_eq!(
            rows.len(),
            routers.len(),
            "case {}: the listing must report every custom router of the region, got {rows:?}",
            row.case
        );
        assert!(
            assert_served_instants(&format!("{} / the listing", row.case), &listing.body) > 0,
            "case {}: the listing must serve the instants of its rows, got {:?}",
            row.case,
            listing.body
        );

        for arn in &routers {
            let case = format!("{} / {arn}", row.case);
            let summary = row_where(&case, &rows, "promptRouterArn", arn);
            assert_reports_instant(
                &format!("{case} / listed"),
                &summary,
                &["createdAt", "updatedAt"],
                expected,
            );

            let read = emu
                .call("GET", &format!("/prompt-routers/{}", label(arn)), None)
                .await;
            assert_eq!(
                read.status, 200,
                "case {case}: GetPromptRouter must answer 200, got {} {:?}",
                read.status, read.body
            );
            assert!(
                assert_served_instants(&format!("{case} / the read"), &read.body) > 0,
                "case {case}: the read must serve the router's instants, got {:?}",
                read.body
            );
            assert_reports_instant(
                &format!("{case} / read"),
                &read.body,
                &["createdAt", "updatedAt"],
                expected,
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// An application inference profile: createdAt and updatedAt of a row a CALL created.
// ---------------------------------------------------------------------------------------

/// `InferenceProfileType`'s value for a profile a caller created
/// (`smithy_query(query="shape",shape="InferenceProfileType")`), which `typeEquals` filters
/// the listing by.
const PROFILE_TYPE_APPLICATION: &str = "APPLICATION";

async fn create_inference_profile(emu: &Emulator, name: &str) -> String {
    let reply = emu
        .call(
            "POST",
            "/inference-profiles",
            Some(json!({
                "inferenceProfileName": name,
                "modelSource": { "copyFrom": ROUTER_MODEL_ARNS[0] },
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {name:?}: CreateInferenceProfile must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.text("inferenceProfileArn")
}

/// Fix the two instants every stored application inference profile holds at `at`.
fn fix_inference_profile_instants(emu: &Emulator, at: SystemTime) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    for record in store.inference_profiles.values_mut() {
        record.created_at = at;
        record.updated_at = at;
    }
}

#[tokio::test]
async fn an_application_inference_profile_serves_its_instants_at_whole_milliseconds() {
    let emu = emulator();
    let mut profiles: Vec<String> = Vec::new();
    for name in ["served instant profile", "served-instant-profile-two"] {
        profiles.push(create_inference_profile(&emu, name).await);
    }

    for row in OFFSET_CASES {
        fix_inference_profile_instants(&emu, row.stored());
        let expected = row.served_millis();

        // Filtered to the profiles a CALL created: the published cross-region rows of the
        // same catalogue carry the instants their own publication states, at the precision
        // those rows hold.
        let listing = emu
            .call(
                "GET",
                &format!("/inference-profiles?type={PROFILE_TYPE_APPLICATION}"),
                None,
            )
            .await;
        let rows = rows_of(row.case, &listing, "inferenceProfileSummaries");
        assert_eq!(
            rows.len(),
            profiles.len(),
            "case {}: the listing must report every application profile of the region, got \
             {rows:?}",
            row.case
        );
        assert!(
            assert_served_instants(&format!("{} / the listing", row.case), &listing.body) > 0,
            "case {}: the listing must serve the instants of its rows, got {:?}",
            row.case,
            listing.body
        );

        for arn in &profiles {
            let case = format!("{} / {arn}", row.case);
            let summary = row_where(&case, &rows, "inferenceProfileArn", arn);
            assert_reports_instant(
                &format!("{case} / listed"),
                &summary,
                &["createdAt", "updatedAt"],
                expected,
            );

            let read = emu
                .call("GET", &format!("/inference-profiles/{}", label(arn)), None)
                .await;
            assert_eq!(
                read.status, 200,
                "case {case}: GetInferenceProfile must answer 200, got {} {:?}",
                read.status, read.body
            );
            assert!(
                assert_served_instants(&format!("{case} / the read"), &read.body) > 0,
                "case {case}: the read must serve the profile's instants, got {:?}",
                read.body
            );
            assert_reports_instant(
                &format!("{case} / read"),
                &read.body,
                &["createdAt", "updatedAt"],
                expected,
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// The listing the recorded divergence was found on, driven over the same offsets: every
// instant of every summary, found by walking the body.
// ---------------------------------------------------------------------------------------

async fn create_policy(emu: &Emulator, name: &str) -> String {
    let reply = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({ "name": name })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.text("policyArn")
}

/// Fix every instant every stored Automated Reasoning policy holds — the draft's two and the
/// instant each version cut from it was taken at — at `at`.
fn fix_policy_instants(emu: &Emulator, at: SystemTime) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    for policy in store.automated_reasoning_policies.values_mut() {
        policy.created_at = at;
        policy.updated_at = at;
        for version in policy.versions.values_mut() {
            version.created_at = at;
        }
    }
}

#[tokio::test]
async fn every_instant_the_policy_listing_serves_is_whole_milliseconds() {
    let emu = emulator();
    let mut policies: Vec<String> = Vec::new();
    for name in ["served instant policy", "served-instant-policy-two"] {
        policies.push(create_policy(&emu, name).await);
    }

    for row in OFFSET_CASES {
        fix_policy_instants(&emu, row.stored());
        let expected = row.served_millis();

        let listing = emu.call("GET", "/automated-reasoning-policies", None).await;
        let rows = rows_of(row.case, &listing, "automatedReasoningPolicySummaries");
        assert_eq!(
            rows.len(),
            policies.len(),
            "case {}: the unfiltered listing must report the working draft of every policy of \
             the region, got {rows:?}",
            row.case
        );
        // Every instant the WHOLE body carries, walked rather than named: a summary carries
        // two, so the listing's rows carry one per policy per member.
        let found = assert_served_instants(&format!("{} / the listing", row.case), &listing.body);
        assert_eq!(
            found,
            2 * policies.len(),
            "case {}: every summary serves its two instants, got {found} in {:?}",
            row.case,
            listing.body
        );

        for policy_arn in &policies {
            let case = format!("{} / {policy_arn}", row.case);
            let summary = row_where(&case, &rows, "policyArn", policy_arn);
            assert_reports_instant(
                &format!("{case} / listed"),
                &summary,
                &["createdAt", "updatedAt"],
                expected,
            );
        }
    }
}
