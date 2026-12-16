// SPDX-License-Identifier: CC0-1.0

//! The instant an element of `ListConfigurations` reports, as a ROUND TRIP.
//!
//! RULE: every instant this service reports travels as a UTC RFC 3339 date-time whose
//! fractional-second group is exactly three digits — the millisecond the stored instant falls
//! in, the finer part dropped rather than rounded, closed by `Z` — so reading the reported
//! text back yields the stored instant truncated to its milliseconds and nothing else,
//! whatever sub-second part the record holds and whichever path reports it. The format is the
//! model's (`Configuration$CreationTime` and `ConfigurationRevision$CreationTime` both target
//! `com.amazonaws.kafka#__timestampIso8601`, which carries `@timestampFormat("date-time")`);
//! RFC 3339 leaves the fractional group's WIDTH to the writer, and this is the width this
//! service writes.
//!
//! The rule is an INVARIANT over the stored instant — a round trip composed with a truncation
//! — rather than a list of texts, so it is driven here over a bounded sweep of instants drawn
//! from a fixed seed instead of over a hand-written table: the suites beside this one pin
//! named instants (`tests/all/reported_instant_resolution.rs`) and the layout of the ones the
//! host clock hands out (`tests/all/listed_configuration_instant_form.rs`), while a sweep
//! reaches seconds and sub-second remainders no table names. Each case names the seed and the
//! instant it drew, so a failing case is reproduced by re-running the suite.
//!
//! The nesting is what makes the LISTING its own case: an element's own `creationTime` sits
//! inside a list element and its `latestRevision.creationTime` inside a structure inside one,
//! so a rendering attached to the top-level members alone leaves these two carrying whatever
//! width the host clock's resolution gives them. Each case draws a DIFFERENT instant for the
//! configuration and for its latest revision, so a member rendered from its neighbour's value
//! rather than from its own stored one fails here too.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde_json::Value;

use crate::kafka_harness::{Emulator, Reply};

/// How many fractional-second digits a reported date-time carries: the millisecond is the
/// finest resolution this surface publishes an instant at.
const FRACTIONAL_DIGITS: usize = 3;

/// How many nanoseconds one millisecond holds, which is what the truncation divides by.
const NANOS_PER_MILLISECOND: u32 = 1_000_000;

/// The seed the sweep draws from. FIXED, so every run of this suite drives the same instants
/// and a failing case is reproduced by re-running it; it is named in every assertion.
const SEED: u64 = 20_261_212;

/// How many instants the sweep draws. Bounded: the rule is settled by a handful of
/// remainders, and each case is one write and three reads.
const DRAWS: usize = 16;

/// The first second instants are drawn from — `2000-01-01T00:00:00Z` — and one past the last,
/// `2100-01-01T00:00:00Z`: a span wide enough that the drawn seconds land on different years,
/// months, days and hours, so the stem the fractional group is appended to varies too.
const FIRST_SECOND: u64 = 946_684_800;
const PAST_LAST_SECOND: u64 = 4_102_444_800;

/// One drawn case: the instant the configuration record holds and the one its LATEST revision
/// holds, which are drawn apart so the two reported members cannot be each other's.
struct Draw {
    /// What this case varies, named in every assertion it drives.
    case: String,
    /// The configuration's own stored creation instant.
    configuration: SystemTime,
    /// Its latest revision's stored creation instant.
    latest_revision: SystemTime,
}

/// The sweep, drawn from [`SEED`].
fn draws() -> Vec<Draw> {
    let mut rng = StdRng::seed_from_u64(SEED);
    (0..DRAWS)
        .map(|index| {
            let configuration = draw_instant(&mut rng);
            let latest_revision = draw_instant(&mut rng);
            Draw {
                case: format!(
                    "seed {SEED} draw {index}: a configuration stamped {} and a latest revision \
                     stamped {}",
                    epoch_text(configuration),
                    epoch_text(latest_revision)
                ),
                configuration,
                latest_revision,
            }
        })
        .collect()
}

/// One instant of the span, at an arbitrary nanosecond of its second.
fn draw_instant(rng: &mut StdRng) -> SystemTime {
    let seconds = rng.random_range(FIRST_SECOND..PAST_LAST_SECOND);
    let nanos = rng.random_range(0..1_000_000_000u32);
    UNIX_EPOCH + std::time::Duration::new(seconds, nanos)
}

/// An instant as whole seconds and nanoseconds since the epoch, which is how a case names the
/// instant it drew without depending on the rendering under test.
fn epoch_text(instant: SystemTime) -> String {
    let (seconds, nanos) = epoch_parts(instant);
    format!("{seconds}s+{nanos}ns")
}

/// `instant` as whole seconds since the epoch and the nanoseconds of that second.
fn epoch_parts(instant: SystemTime) -> (i64, u32) {
    let since = instant
        .duration_since(UNIX_EPOCH)
        .expect("every drawn instant falls after the Unix epoch");
    let seconds = i64::try_from(since.as_secs()).expect("the drawn span fits an i64 of seconds");
    (seconds, since.subsec_nanos())
}

/// The instant `instant` TRUNCATED to its milliseconds, as the seconds and nanoseconds a
/// reader of the reported text must come back with.
fn truncated_to_milliseconds(instant: SystemTime) -> (i64, u32) {
    let (seconds, nanos) = epoch_parts(instant);
    (seconds, (nanos / NANOS_PER_MILLISECOND) * NANOS_PER_MILLISECOND)
}

/// A reply that must have succeeded, as its body.
fn ok(case: &str, what: &str, reply: Reply) -> Value {
    assert_eq!(
        reply.status, 200,
        "case {case}: expected {what} to return 200, got {} {}",
        reply.status, reply.body
    );
    reply.body
}

/// The member at `pointer` as the date-time string it must be.
fn instant_text(case: &str, what: &str, body: &Value, pointer: &str) -> String {
    let value = body.pointer(pointer).cloned().unwrap_or(Value::Null);
    value
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case}: expected a date-time string at {what}{pointer}, got {value}")
        })
        .to_string()
}

/// Assert the member at `pointer` reports `stored` under the rule: a UTC date-time carrying
/// exactly [`FRACTIONAL_DIGITS`] fractional digits, which READ BACK is that instant truncated
/// to its milliseconds. Hands back the text, so a second reader of the same record can be
/// held to the same characters.
fn assert_reports(
    case: &str,
    what: &str,
    body: &Value,
    pointer: &str,
    stored: SystemTime,
) -> String {
    let text = instant_text(case, what, body, pointer);
    let fraction = text
        .strip_suffix('Z')
        .and_then(|stem| stem.rsplit_once('.').map(|(_, fraction)| fraction))
        .unwrap_or_else(|| {
            panic!(
                "case {case}: {what}{pointer} must be a UTC date-time carrying a fractional \
                 second, got {text:?}"
            )
        });
    assert!(
        fraction.len() == FRACTIONAL_DIGITS && fraction.chars().all(|digit| digit.is_ascii_digit()),
        "case {case}: {what}{pointer} must carry exactly {FRACTIONAL_DIGITS} fractional digits, \
         got {text:?} ({} digits)",
        fraction.len()
    );
    let read = DateTime::from_str(&text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case}: {what}{pointer} must be an RFC 3339 date-time, got {text:?}: {error}")
    });
    assert_eq!(
        (read.secs(), read.subsec_nanos()),
        truncated_to_milliseconds(stored),
        "case {case}: {what}{pointer} must read back as the stored instant truncated to its \
         milliseconds, got {text:?}"
    );
    text
}

/// Write `configuration` as the stored creation instant of the configuration `arn` names and
/// of every revision it holds, then `latest_revision` as its LATEST revision's — the instants
/// the readers below must report, decided here rather than read off the host clock.
fn store_instants(
    emulator: &Emulator,
    arn: &str,
    configuration: SystemTime,
    latest_revision: SystemTime,
) {
    let state = service_com_amazonaws_kafka_kafka::state::service_state(&*emulator.engine)
        .expect("the kafka service state is mounted on the harness engine");
    let mut store = state.lock();
    let held = store
        .configurations
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the registry holds the configuration {arn}"));
    held.creation_time = configuration;
    for revision in &mut held.revisions {
        revision.creation_time = configuration;
    }
    held.revisions
        .last_mut()
        .expect("a configuration always holds at least revision 1")
        .creation_time = latest_revision;
}

/// The element `ListConfigurations` reports for `arn`.
async fn listed_element(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let body = ok(
        case,
        "ListConfigurations",
        emulator.call("GET", "/v1/configurations", None).await,
    );
    body.pointer("/configurations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: ListConfigurations reported no list: {body}"))
        .iter()
        .find(|entry| entry.pointer("/arn").and_then(Value::as_str) == Some(arn))
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: {arn} is missing from the listing: {body}"))
}

/// RULE over the listing: for every drawn instant, the element's own `creationTime` and the
/// one nested in its `latestRevision` read back as that stored instant truncated to its
/// milliseconds — and the by-ARN readers of the same two records report the very same
/// characters, so a caller diffing a listed configuration against a described one sees no
/// difference.
#[tokio::test(flavor = "current_thread")]
async fn every_drawn_instant_round_trips_through_the_configuration_listing() {
    let emulator = Emulator::new();
    let arn = emulator
        .create_configuration_ok(
            "listed-instant-round-trip",
            Some("the instant an element of the listing reports"),
            b"auto.create.topics.enable=true\n",
        )
        .await;
    // A second revision, so the revision a listed element names as the latest is not the one
    // the create minted and can carry an instant of its own.
    let updated = emulator
        .update_configuration(&arn, None, b"auto.create.topics.enable=false\n")
        .await;
    assert_eq!(
        updated.status, 200,
        "expected UpdateConfiguration to return 200, got {} {}",
        updated.status, updated.body
    );

    for draw in draws() {
        let case = draw.case.as_str();
        store_instants(&emulator, &arn, draw.configuration, draw.latest_revision);

        let entry = listed_element(&emulator, case, &arn).await;
        let listed_configuration_text = assert_reports(
            case,
            "ListConfigurations",
            &entry,
            "/creationTime",
            draw.configuration,
        );
        let listed_revision_text = assert_reports(
            case,
            "ListConfigurations",
            &entry,
            "/latestRevision/creationTime",
            draw.latest_revision,
        );
        // Two records stamped at different milliseconds are two different texts: a member
        // rendered from its neighbour's value would make them one.
        if truncated_to_milliseconds(draw.configuration)
            != truncated_to_milliseconds(draw.latest_revision)
        {
            assert_ne!(
                listed_configuration_text, listed_revision_text,
                "case {case}: the element's own instant and its latest revision's were stamped \
                 at different milliseconds, so they cannot report one text"
            );
        }

        // The by-ARN reader of the configuration renders the same two stored records.
        let described = ok(
            case,
            "DescribeConfiguration",
            emulator.describe_configuration(&arn).await,
        );
        assert_eq!(
            assert_reports(
                case,
                "DescribeConfiguration",
                &described,
                "/creationTime",
                draw.configuration
            ),
            listed_configuration_text,
            "case {case}: the listed creationTime must read as the described one"
        );
        assert_eq!(
            assert_reports(
                case,
                "DescribeConfiguration",
                &described,
                "/latestRevision/creationTime",
                draw.latest_revision
            ),
            listed_revision_text,
            "case {case}: the listed latestRevision.creationTime must read as the described one"
        );

        // The revision the element names as the latest is a record with a reader of its own,
        // which must report the same instant as the structure nested in the element.
        let revision = entry
            .pointer("/latestRevision/revision")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case}: the listed element names no latest revision"));
        let read = ok(
            case,
            "DescribeConfigurationRevision",
            emulator.describe_configuration_revision(&arn, revision).await,
        );
        assert_eq!(
            assert_reports(
                case,
                "DescribeConfigurationRevision",
                &read,
                "/creationTime",
                draw.latest_revision
            ),
            listed_revision_text,
            "case {case}: revision {revision} must report one text in the listing and in its own \
             reader"
        );
    }
}
