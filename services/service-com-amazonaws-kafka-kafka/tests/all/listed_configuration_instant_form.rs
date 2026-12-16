// SPDX-License-Identifier: CC0-1.0

//! The FORM every instant an element of `ListConfigurations` carries is rendered in.
//!
//! RULE: a configuration this service reports states each of its instants as a UTC RFC 3339
//! date-time whose fractional-second group is exactly three digits — the millisecond the
//! instant falls in, closed by `Z` — whatever sub-second remainder the clock that stamped the
//! record held, and one record reads the same in every response that reports it. The format
//! itself is the model's (`Configuration$CreationTime` and
//! `ConfigurationRevision$CreationTime` target `com.amazonaws.kafka#__timestampIso8601`,
//! which carries `@timestampFormat("date-time")`); RFC 3339 leaves the fractional group's
//! WIDTH to the writer, and this is the width this service writes.
//!
//! What makes the LISTING its own case is the nesting: an element's own `creationTime` sits
//! inside a list element and its `latestRevision.creationTime` inside a structure inside
//! one, so a renderer attached to the top-level members alone leaves these two reporting the
//! raw resolution of the host clock — six fractional digits on a clock that reads
//! microseconds, nine on one that reads nanoseconds.
//!
//! The instants here are the ones the CLOCK handed the create and the updates, as a caller's
//! own run gets them, so no row fixes an instant and nothing asserts WHICH instant was
//! stamped: the subject is the text's shape and its agreement between readers. The rows
//! differ along what the rule generalises over — the configuration's members (described or
//! not, how many Kafka versions it names, how large and what bytes its properties body
//! holds), how many revisions it holds (so the latest revision's instant is a later stamp
//! than the configuration's own), how many elements the listing reports, and how many pages
//! the caller takes it in.
//!
//! The last test states the same rule over the INSTANT itself, which the rows above cannot
//! vary because they take whatever the host clock hands them: its cases are drawn instants,
//! written into the stored records, and each one's required text is read off the calendar
//! library rather than written out by hand — so the second of the century an instant sits in
//! and the sub-second remainder it holds are both covered across their whole range.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::Value;

use crate::kafka_harness::{configuration_rows, pct, Emulator, Reply, REGION};
use crate::reported_instant_resolution::store_configuration_and_latest_revision_instants;

/// How many fractional-second digits a reported date-time carries: the millisecond is the
/// finest resolution this surface publishes an instant at.
const FRACTIONAL_DIGITS: usize = 3;

/// The date-time members an element of the listing carries, as the response spells them:
/// the configuration's own instant and the one nested in its latest revision.
const LISTED_INSTANTS: [&str; 2] = ["/creationTime", "/latestRevision/creationTime"];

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

/// Assert `text` is a UTC RFC 3339 date-time whose fractional-second group is exactly
/// [`FRACTIONAL_DIGITS`] digits, and that it still parses as a date-time.
fn assert_millisecond_form(case: &str, what: &str, text: &str) {
    let fraction = text
        .strip_suffix('Z')
        .and_then(|stem| stem.rsplit_once('.').map(|(_, fraction)| fraction))
        .unwrap_or_else(|| {
            panic!(
                "case {case}: {what} must be a UTC date-time carrying a fractional second, got \
                 {text:?}"
            )
        });
    assert!(
        fraction.len() == FRACTIONAL_DIGITS && fraction.chars().all(|digit| digit.is_ascii_digit()),
        "case {case}: {what} must carry exactly {FRACTIONAL_DIGITS} fractional digits, got \
         {text:?} ({} digits)",
        fraction.len()
    );
    assert!(
        DateTime::from_str(text, Format::DateTime).is_ok(),
        "case {case}: {what} must be an RFC 3339 date-time, got {text:?}"
    );
}

/// Every element `ListConfigurations` reports, across however many pages a `MaxResults` of
/// `page_size` splits the listing into — `None` names no page size at all.
async fn listed_configurations(
    emulator: &Emulator,
    case: &str,
    page_size: Option<i32>,
) -> Vec<Value> {
    let mut collected: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        pages += 1;
        assert!(
            pages <= 64,
            "case {case}: the listing did not end after {pages} pages"
        );
        let mut query: Vec<String> = Vec::new();
        if let Some(size) = page_size {
            query.push(format!("maxResults={size}"));
        }
        if let Some(value) = token.as_deref() {
            query.push(format!("nextToken={}", pct(value)));
        }
        let uri = if query.is_empty() {
            "/v1/configurations".to_string()
        } else {
            format!("/v1/configurations?{}", query.join("&"))
        };
        let body = ok(
            case,
            "ListConfigurations",
            emulator.call("GET", &uri, None).await,
        );
        let page = body
            .pointer("/configurations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: ListConfigurations reported no list: {body}"));
        collected.extend(page);
        token = body
            .pointer("/nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            return collected;
        }
    }
}

/// Create one row's configuration and the further revisions `extra_revisions` asks for,
/// handing back the minted ARN.
async fn given_configuration(emulator: &Emulator, case: &str, extra_revisions: usize) -> String {
    let row = configuration_rows()
        .into_iter()
        .find(|row| row.name == case)
        .unwrap_or_else(|| panic!("the shared configuration table holds the row {case:?}"));
    let arn = emulator.create_configuration_row_ok_in(REGION, &row).await;
    for revision in 0..extra_revisions {
        let properties = format!("num.partitions={}\n", revision + 2);
        let updated = emulator
            .update_configuration(&arn, None, properties.as_bytes())
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected UpdateConfiguration to return 200, got {} {}",
            updated.status, updated.body
        );
    }
    arn
}

/// The configuration ARN of every row of the shared table, each holding a different number
/// of revisions, so the listing reports elements whose latest revision was stamped by a
/// different call from the one that minted them.
async fn given_the_configuration_table(emulator: &Emulator) -> Vec<String> {
    let mut arns = Vec::new();
    for (index, row) in configuration_rows().iter().enumerate() {
        // 0, 1 and 2 updates across the table: a configuration on its first revision, one on
        // its second, one on its third.
        arns.push(given_configuration(emulator, &row.name, index % 3).await);
    }
    arns
}

/// RULE over the listing: every element reports both of its instants at millisecond
/// resolution, whichever row it is and however many pages the caller walks the listing in.
#[tokio::test(flavor = "current_thread")]
async fn every_listed_configuration_reports_its_instants_to_the_millisecond() {
    let emulator = Emulator::new();
    let arns = given_the_configuration_table(&emulator).await;

    for page_size in [None, Some(1), Some(2)] {
        let case = match page_size {
            None => "the whole listing in one page".to_string(),
            Some(size) => format!("the listing walked {size} element(s) at a time"),
        };
        let listed = listed_configurations(&emulator, &case, page_size).await;
        assert_eq!(
            listed.len(),
            arns.len(),
            "case {case}: expected the listing to report {} configurations, got {listed:?}",
            arns.len()
        );
        for arn in &arns {
            let entry = listed
                .iter()
                .find(|entry| entry.pointer("/arn").and_then(Value::as_str) == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!("case {case}: {arn} is missing from the listing: {listed:?}")
                });
            for pointer in LISTED_INSTANTS {
                let text = instant_text(&case, "ListConfigurations", entry, pointer);
                assert_millisecond_form(&case, &format!("the listed {arn}{pointer}"), &text);
            }
        }
    }
}

/// RULE across readers: one stored record reads the SAME text wherever it is reported, so a
/// caller diffing a listed configuration against a described one sees no difference — which
/// a reader rendering its own width would produce for the very same record.
#[tokio::test(flavor = "current_thread")]
async fn a_listed_configuration_reports_the_instants_its_readers_report() {
    let emulator = Emulator::new();
    let arns = given_the_configuration_table(&emulator).await;
    let listed = listed_configurations(&emulator, "the listing", None).await;

    for arn in &arns {
        let case = arn.as_str();
        let entry = listed
            .iter()
            .find(|entry| entry.pointer("/arn").and_then(Value::as_str) == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {case}: {arn} is missing from the listing: {listed:?}"));

        let described = ok(
            case,
            "DescribeConfiguration",
            emulator.describe_configuration(arn).await,
        );
        for pointer in LISTED_INSTANTS {
            let listed_text = instant_text(case, "ListConfigurations", entry, pointer);
            let described_text = instant_text(case, "DescribeConfiguration", &described, pointer);
            let what = format!("DescribeConfiguration{pointer}");
            assert_millisecond_form(case, &what, &described_text);
            assert_eq!(
                listed_text, described_text,
                "case {case}: the listed {pointer} must read as the described one, got \
                 {listed_text:?} and {described_text:?}"
            );
        }

        // The revision the element names as the latest is a record of its own, reported by
        // its own reader: the two must agree on the instant as well as on the number.
        let revision = entry
            .pointer("/latestRevision/revision")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case}: the listed element names no latest revision"));
        let read = ok(
            case,
            "DescribeConfigurationRevision",
            emulator.describe_configuration_revision(arn, revision).await,
        );
        let revision_text =
            instant_text(case, "DescribeConfigurationRevision", &read, "/creationTime");
        assert_millisecond_form(
            case,
            "DescribeConfigurationRevision/creationTime",
            &revision_text,
        );
        assert_eq!(
            revision_text,
            instant_text(
                case,
                "ListConfigurations",
                entry,
                "/latestRevision/creationTime"
            ),
            "case {case}: revision {revision} must read the same instant in the listing and in \
             its own reader"
        );
    }
}

/// How many drawn instants the invariant below is checked over: bounded, so the suite stays
/// one unit of work rather than a search.
const DRAWN_CASES: usize = 24;

/// The seed the drawn instants come from — fixed, so a failing case is reproducible, and
/// named in every assertion it drives. `TestRng::from_seed` takes 32 bytes.
const DRAWN_SEED: &str = "kafka-listed-configuration-insta";

/// The last second of 2099, in seconds since the Unix epoch: the end of the span instants are
/// drawn from, so a case's calendar conversion is exercised across a century of leap years
/// rather than on the one or two calendar instants a hand-written row names.
const LAST_DRAWN_SECOND: i64 = 4_102_444_799;

/// One drawn case: where the configuration's own record sits in time, where its LATEST
/// revision's does, and how many revisions past the create it holds.
///
/// The two instants are drawn independently, so the two date-time members of one listed
/// element name different milliseconds and a member rendered from its neighbour's value is
/// caught.
#[derive(Debug, Clone, Copy)]
struct DrawnInstants {
    /// Whole seconds since the Unix epoch, and the sub-second remainder in nanoseconds.
    configuration: (i64, u32),
    latest_revision: (i64, u32),
    extra_revisions: usize,
}

/// The stored instant one drawn pair names.
fn drawn_instant((seconds, nanos): (i64, u32)) -> SystemTime {
    UNIX_EPOCH + Duration::new(seconds.unsigned_abs(), nanos)
}

/// The drawn cases: an instant anywhere in the span [`LAST_DRAWN_SECOND`] closes, with any
/// sub-second remainder a nanosecond-resolution clock can hold.
fn drawn_instants() -> Vec<DrawnInstants> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "seed {DRAWN_SEED:?}: the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own; what the configuration contributes is
            // that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );

    let strategy = (
        0i64..=LAST_DRAWN_SECOND,
        0u32..1_000_000_000,
        0i64..=LAST_DRAWN_SECOND,
        0u32..1_000_000_000,
        0usize..=2,
    );
    (0..DRAWN_CASES)
        .map(|case| {
            let (seconds, nanos, revision_seconds, revision_nanos, extra_revisions) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAWN_SEED:?}: case {case} could not be generated: {error}")
                })
                .current();
            DrawnInstants {
                configuration: (seconds, nanos),
                latest_revision: (revision_seconds, revision_nanos),
                extra_revisions,
            }
        })
        .collect()
}

/// The text the rule requires for one stored instant, read off the calendar library this
/// crate already depends on rather than off the renderer under test: UTC, the `Z`
/// designator, and the fractional group truncated to the millisecond the instant falls in.
fn required_text(case: &str, (seconds, nanos): (i64, u32)) -> String {
    chrono::DateTime::from_timestamp(seconds, nanos)
        .unwrap_or_else(|| panic!("case {case}: {seconds}.{nanos:09} is a representable instant"))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// One drawn case once its instants are stored: what the listing must report for it.
struct Stored {
    case: String,
    arn: String,
    drawn: DrawnInstants,
    configuration_text: String,
    latest_revision_text: String,
}

/// RULE over the INSTANT: whatever second of the century a configuration's record sits in and
/// whatever sub-second remainder it holds, the listing reports each of the element's two
/// date-time members as the UTC millisecond that record's own instant falls in — truncated,
/// so the last nanosecond before a second stays in the second it was stamped in.
#[tokio::test(flavor = "current_thread")]
async fn a_drawn_instant_is_listed_as_the_millisecond_it_falls_in() {
    let emulator = Emulator::new();
    let mut stored: Vec<Stored> = Vec::new();

    for (index, drawn) in drawn_instants().into_iter().enumerate() {
        let case = format!("seed {DRAWN_SEED:?} / case {index}: {drawn:?}");
        let arn = emulator
            .create_configuration_ok(
                &format!("drawn-instant-{index}"),
                None,
                b"auto.create.topics.enable=true\n",
            )
            .await;
        for revision in 0..drawn.extra_revisions {
            let properties = format!("num.partitions={}\n", revision + 2);
            let updated = emulator
                .update_configuration(&arn, None, properties.as_bytes())
                .await;
            assert_eq!(
                updated.status, 200,
                "case {case}: expected UpdateConfiguration to return 200, got {} {}",
                updated.status, updated.body
            );
        }
        store_configuration_and_latest_revision_instants(
            &emulator,
            &arn,
            drawn_instant(drawn.configuration),
            drawn_instant(drawn.latest_revision),
        );
        stored.push(Stored {
            configuration_text: required_text(&case, drawn.configuration),
            latest_revision_text: required_text(&case, drawn.latest_revision),
            case,
            arn,
            drawn,
        });
    }

    for page_size in [None, Some(5)] {
        let page_case = match page_size {
            None => "the whole listing in one page".to_string(),
            Some(size) => format!("the listing walked {size} element(s) at a time"),
        };
        let listed = listed_configurations(&emulator, &page_case, page_size).await;
        assert_eq!(
            listed.len(),
            stored.len(),
            "case {page_case}: expected the listing to report {} configurations, got {listed:?}",
            stored.len()
        );
        for row in &stored {
            let case = format!("{page_case} / {}", row.case);
            let entry = listed
                .iter()
                .find(|entry| {
                    entry.pointer("/arn").and_then(Value::as_str) == Some(row.arn.as_str())
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: {} is missing from the listing: {listed:?}",
                        row.arn
                    )
                });
            for (pointer, want, (seconds, nanos)) in [
                (
                    "/creationTime",
                    &row.configuration_text,
                    row.drawn.configuration,
                ),
                (
                    "/latestRevision/creationTime",
                    &row.latest_revision_text,
                    row.drawn.latest_revision,
                ),
            ] {
                let text = instant_text(&case, "ListConfigurations", entry, pointer);
                assert_millisecond_form(&case, &format!("the listed {pointer}"), &text);
                assert_eq!(
                    text.as_str(),
                    want.as_str(),
                    "case {case}: the listed {pointer} must report {want:?}, got {text:?}"
                );
                // The same requirement stated as arithmetic rather than as calendar text: the
                // instant the reported text parses back to is the stored one truncated to
                // whole milliseconds, so a rendering that ROUNDED the last nanosecond before
                // a second into the next one fails here.
                let parsed = DateTime::from_str(&text, Format::DateTime).unwrap_or_else(|error| {
                    panic!(
                        "case {case}: {pointer} must be an RFC 3339 date-time, got {text:?} \
                         ({error})"
                    )
                });
                let reported_millis = parsed.to_millis().unwrap_or_else(|error| {
                    panic!(
                        "case {case}: {pointer} must name an instant in milliseconds, got \
                         {text:?} ({error})"
                    )
                });
                assert_eq!(
                    reported_millis,
                    seconds * 1_000 + i64::from(nanos / 1_000_000),
                    "case {case}: {pointer} must name the millisecond {seconds}.{nanos:09} falls \
                     in, got {text:?}"
                );
            }
        }
    }
}
