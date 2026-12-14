// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION an instant this service recorded is reported at.
//!
//! # The rule under test
//!
//! An instant this service writes onto a record is reported at WHOLE MILLISECONDS: an
//! Amazon Bedrock control-plane record holds its instants at millisecond resolution, so
//! every `@timestampFormat("date-time")` member reporting one carries a UTC RFC 3339 instant
//! with at most three fractional-second digits — never the finer resolution of the clock the
//! instant was read from, which a strict RFC 3339 reader either refuses or silently shortens.
//! Because every such member projects its instant through the one seam
//! (`crate::state::date_time`), the rule holds for the create, the read and the listing of a
//! resource alike, and the three report one text for one instant.
//!
//! # What the tables below generalise over
//!
//! 1. The projection itself, over sub-second offsets spanning the span a millisecond
//!    truncation can move: none at all, a single nanosecond, one nanosecond short of a
//!    millisecond, exactly a millisecond, a millisecond and a half, the offset the recorded
//!    instance carried, and one nanosecond short of a whole second.
//! 2. The reported members end to end, over two resource families (an Automated Reasoning
//!    policy with a version cut from it, and a guardrail) and the three views of each — the
//!    write that minted it, the read of it, and the listing it appears in — so a member
//!    reporting `createdAt` and one reporting `updatedAt` are both covered wherever they are
//!    served.
//! 3. The TEXT a reported instant is served as, over the same sub-second offsets as (1) but
//!    driven through the HTTP response rather than the projection alone: a stored instant is
//!    fixed in the store and the listing's rows and the read of the same revision must each
//!    carry exactly the instant that offset's whole-millisecond truncation names. This is
//!    what a strict RFC 3339 reader sees, and (1) alone cannot show it because a row there
//!    never leaves the projection and the end-to-end rows of (2) read whatever offset the
//!    host clock happened to hand over.
//! 4. The SCOPE the rows reporting such an instant were selected by, over the whole
//!    unfiltered listing — every policy of the signing region, each holding its own instant —
//!    and over the pages that listing is walked in: one page carrying everything, and one row
//!    per page. The rows of (3) are selected by a `policyArn` filter, so no row there is
//!    served by the unfiltered branch the listing's own ordering and paging run over, which is
//!    the scope a client enumerating policies reads.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::ops::types::date_time_wire::date_time_text;
use bedrock::state::date_time;

use crate::support::{emulator, label, Emulator, Reply};

/// The most fractional-second digits a reported instant may carry: a `date-time` instant of
/// an Amazon Bedrock control-plane record is written at millisecond resolution.
const MILLISECOND_DIGITS: usize = 3;

/// Nanoseconds in one millisecond, the resolution a recorded instant is reported at.
const NANOS_PER_MILLISECOND: u32 = 1_000_000;

/// The fractional-second digits of an RFC 3339 instant, empty when it carries none.
fn fraction_of(instant: &str) -> &str {
    instant
        .strip_suffix('Z')
        .unwrap_or(instant)
        .split_once('.')
        .map_or("", |(_, fraction)| fraction)
}

/// Assert `text` is a UTC RFC 3339 instant whose fraction is millisecond-or-coarser, and
/// hand it back so a caller can compare two views of one instant.
fn assert_millisecond_instant(case: &str, text: &str) {
    assert!(
        text.ends_with('Z'),
        "case {case}: a date-time member reports a UTC instant, got {text:?}"
    );
    ::aws_smithy_types::DateTime::from_str(text, ::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case}: {text:?} does not parse as an RFC 3339 date-time: {error}")
        });
    let fraction = fraction_of(text);
    assert!(
        fraction.len() <= MILLISECOND_DIGITS && fraction.bytes().all(|byte| byte.is_ascii_digit()),
        "case {case}: expected at most {MILLISECOND_DIGITS} fractional-second digits, got \
         {fraction:?} in {text:?}"
    );
}

// ---------------------------------------------------------------------------------------
// 1. The projection a recorded instant is reported through.
// ---------------------------------------------------------------------------------------

/// One row of the projection table: a sub-second offset a clock can hand the service, and
/// what the millisecond truncation of it is.
struct OffsetCase {
    /// What the row contributes: the sub-second offset it stands for.
    case: &'static str,
    /// The nanoseconds past the whole second the recorded instant carries.
    nanos: u32,
    /// The whole milliseconds the reported instant must carry.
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

/// The whole seconds the rows are placed at: any instant after the epoch does, and a fixed
/// one keeps the table independent of the host's clock.
const AT_SECONDS: u64 = 1_730_743_341;

#[test]
fn a_recorded_instant_is_projected_at_whole_milliseconds() {
    for row in OFFSET_CASES {
        let case = row.case;
        let recorded = SystemTime::UNIX_EPOCH + Duration::new(AT_SECONDS, row.nanos);
        let reported = date_time(recorded);
        assert_eq!(
            reported.secs(),
            i64::try_from(AT_SECONDS).expect("the row's second fits a wire timestamp"),
            "case {case}: truncating to milliseconds must not move the whole second, got {}",
            reported.secs()
        );
        assert_eq!(
            reported.subsec_nanos(),
            row.millis * NANOS_PER_MILLISECOND,
            "case {case}: expected {} whole milliseconds past the second, got {} nanoseconds",
            row.millis,
            reported.subsec_nanos()
        );
        let text = date_time_text(&reported)
            .unwrap_or_else(|error| panic!("case {case}: the instant must render: {error}"));
        assert_millisecond_instant(case, &text);
    }
}

// ---------------------------------------------------------------------------------------
// 2. The members that report a recorded instant, end to end.
// ---------------------------------------------------------------------------------------

async fn create_policy(emu: &Emulator, name: &str) -> Reply {
    emu.call(
        "POST",
        "/automated-reasoning-policies",
        Some(json!({ "name": name })),
    )
    .await
}

async fn create_policy_version(emu: &Emulator, policy_arn: &str, definition_hash: &str) -> Reply {
    emu.call(
        "POST",
        &format!(
            "/automated-reasoning-policies/{}/versions",
            label(policy_arn)
        ),
        Some(json!({ "lastUpdatedDefinitionHash": definition_hash })),
    )
    .await
}

async fn get_policy(emu: &Emulator, policy_arn: &str) -> Reply {
    emu.call(
        "GET",
        &format!("/automated-reasoning-policies/{}", label(policy_arn)),
        None,
    )
    .await
}

async fn list_policies(emu: &Emulator) -> Reply {
    emu.call("GET", "/automated-reasoning-policies", None).await
}

/// The listing row whose `name` member carries `value`, panicking when the listing holds
/// none.
fn row_named(case: &str, listing: &Reply, member: &str, rows: &str, value: &str) -> Value {
    listing
        .get(rows)
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get(member).and_then(Value::as_str) == Some(value))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("case {case}: the listing must carry the row {value:?}, got {:?}", listing.body)
        })
}

/// The string member `name` of a listing row.
fn row_text(case: &str, row: &Value, name: &str) -> String {
    row.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: the row must carry {name}, got {row:?}"))
        .to_string()
}

#[tokio::test]
async fn an_automated_reasoning_policy_reports_its_instants_at_millisecond_resolution() {
    let emu = emulator();
    // Rows differ in the name the policy is created under, so each one is a separate record
    // minted at its own instant.
    for name in ["instant probe one", "instant-probe-two", "instant_probe_3"] {
        let created = create_policy(&emu, name).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
            created.status, created.body
        );
        let policy_arn = created.text("policyArn");
        let definition_hash = created.text("definitionHash");

        let read = get_policy(&emu, &policy_arn).await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: GetAutomatedReasoningPolicy must answer 200, got {} {:?}",
            read.status, read.body
        );
        let listing = list_policies(&emu).await;
        assert_eq!(
            listing.status, 200,
            "case {name:?}: ListAutomatedReasoningPolicies must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        let summary = row_named(
            name,
            &listing,
            "policyArn",
            "automatedReasoningPolicySummaries",
            &policy_arn,
        );

        for member in ["createdAt", "updatedAt"] {
            let written = created.text(member);
            let reported = read.text(member);
            let listed = row_text(name, &summary, member);
            for (view, text) in [
                ("CreateAutomatedReasoningPolicy", &written),
                ("GetAutomatedReasoningPolicy", &reported),
                ("ListAutomatedReasoningPolicies", &listed),
            ] {
                assert_millisecond_instant(&format!("{name:?} / {view} / {member}"), text);
            }
            assert!(
                written == reported && reported == listed,
                "case {name:?} / {member}: the write, the read and the listing report one \
                 instant, got {written:?}, {reported:?} and {listed:?}"
            );
        }

        // A numbered version is a second record of the same family, cut at its own instant
        // and reported by the same listing.
        let version = create_policy_version(&emu, &policy_arn, &definition_hash).await;
        assert_eq!(
            version.status, 200,
            "case {name:?}: CreateAutomatedReasoningPolicyVersion must answer 200, got {} {:?}",
            version.status, version.body
        );
        assert_millisecond_instant(
            &format!("{name:?} / CreateAutomatedReasoningPolicyVersion / createdAt"),
            &version.text("createdAt"),
        );
        let versioned = format!("{policy_arn}:{}", version.text("version"));
        let version_listing = emu
            .call(
                "GET",
                &format!("/automated-reasoning-policies?policyArn={}", label(&versioned)),
                None,
            )
            .await;
        assert_eq!(
            version_listing.status, 200,
            "case {name:?}: the filtered listing must answer 200, got {} {:?}",
            version_listing.status, version_listing.body
        );
        let version_summary = row_named(
            name,
            &version_listing,
            "policyArn",
            "automatedReasoningPolicySummaries",
            &versioned,
        );
        for member in ["createdAt", "updatedAt"] {
            let listed = row_text(name, &version_summary, member);
            assert_millisecond_instant(
                &format!("{name:?} / ListAutomatedReasoningPolicies version / {member}"),
                &listed,
            );
        }
        assert_eq!(
            row_text(name, &version_summary, "createdAt"),
            version.text("createdAt"),
            "case {name:?}: the listing reports the instant the version was cut at"
        );
    }
}

#[tokio::test]
async fn a_guardrail_reports_its_instants_at_millisecond_resolution() {
    let emu = emulator();
    // A SECOND resource family served by the same projection, so the rule is not read off
    // one resource's handlers: rows differ in the guardrail's name.
    for name in ["instant-probe-a", "instant-probe-b"] {
        let created = emu
            .create(json!({
                "name": name,
                "blockedInputMessaging": "blocked in",
                "blockedOutputsMessaging": "blocked out",
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "case {name:?}: CreateGuardrail must answer 202, got {} {:?}",
            created.status, created.body
        );
        let guardrail_id = created.text("guardrailId");
        assert_millisecond_instant(
            &format!("{name:?} / CreateGuardrail / createdAt"),
            &created.text("createdAt"),
        );

        let read = emu.get(&guardrail_id, None).await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: GetGuardrail must answer 200, got {} {:?}",
            read.status, read.body
        );
        let listing = emu.list("").await;
        assert_eq!(
            listing.status, 200,
            "case {name:?}: ListGuardrails must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        let summary = row_named(name, &listing, "id", "guardrails", &guardrail_id);
        for member in ["createdAt", "updatedAt"] {
            let reported = read.text(member);
            let listed = row_text(name, &summary, member);
            for (view, text) in [("GetGuardrail", &reported), ("ListGuardrails", &listed)] {
                assert_millisecond_instant(&format!("{name:?} / {view} / {member}"), text);
            }
            assert_eq!(
                reported, listed,
                "case {name:?} / {member}: the read and the listing report one instant"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// 3. The TEXT a reported instant is served as, end to end.
// ---------------------------------------------------------------------------------------

/// The RFC 3339 text an instant of [`AT_SECONDS`] plus `millis` whole milliseconds must be
/// served as.
///
/// The calendar half is rendered by the crate that owns calendars, from the WHOLE second
/// alone; the fraction is this table's own, so a row pins the digits between the second and
/// the `Z` independently of whatever renders them. A `date-time` fraction carries no
/// trailing zero and a whole second carries no fraction at all — the form
/// `aws_smithy_types` writes for every instant it states in full.
fn expected_text(millis: u32) -> String {
    instant_text(AT_SECONDS, millis)
}

/// The RFC 3339 text an instant of `seconds` whole seconds plus `millis` whole milliseconds
/// must be served as, written the same way [`expected_text`] writes the table's own second.
fn instant_text(seconds: u64, millis: u32) -> String {
    let whole = ::aws_smithy_types::DateTime::from_secs(
        i64::try_from(seconds).expect("the table's second fits a wire timestamp"),
    )
    .fmt(::aws_smithy_types::date_time::Format::DateTime)
    .expect("a whole second renders");
    let seconds = whole.strip_suffix('Z').unwrap_or(&whole).to_string();
    let digits = format!("{millis:03}");
    let digits = digits.trim_end_matches('0');
    if digits.is_empty() {
        format!("{seconds}Z")
    } else {
        format!("{seconds}.{digits}Z")
    }
}

/// Fix every instant the stored policy `policy_arn` holds — the draft's two, and the instant
/// each version cut from it was taken at — at `at`.
///
/// The record is reached through the very store the handlers read
/// (`bedrock::state::service_state` over the harness's shared engine), so what a row fixes
/// is what the next request finds: that is what lets a row name the sub-second offset the
/// response must report, instead of taking whichever one the host clock happened to hand the
/// create.
fn record_instants_at(emu: &Emulator, policy_arn: &str, at: SystemTime) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let policy = store
        .automated_reasoning_policy_mut(policy_arn)
        .unwrap_or_else(|| panic!("the store must hold the policy {policy_arn}"));
    policy.created_at = at;
    policy.updated_at = at;
    for version in policy.versions.values_mut() {
        version.created_at = at;
    }
}

#[tokio::test]
async fn a_listed_summary_serves_a_recorded_instant_at_whole_milliseconds() {
    let emu = emulator();
    let created = create_policy(&emu, "served instant probe").await;
    assert_eq!(
        created.status, 200,
        "CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    let policy_arn = created.text("policyArn");
    let cut = create_policy_version(&emu, &policy_arn, &created.text("definitionHash")).await;
    assert_eq!(
        cut.status, 200,
        "CreateAutomatedReasoningPolicyVersion must answer 200, got {} {:?}",
        cut.status, cut.body
    );
    let versioned = format!("{policy_arn}:{}", cut.text("version"));

    // Rows differ in the sub-second offset the store holds, spanning the span a millisecond
    // truncation can move: the same table the projection is driven over, taken through the
    // HTTP response this time.
    for row in OFFSET_CASES {
        let case = row.case;
        record_instants_at(
            &emu,
            &policy_arn,
            SystemTime::UNIX_EPOCH + Duration::new(AT_SECONDS, row.nanos),
        );
        let expected = expected_text(row.millis);

        // The unversioned filter lists the policy's draft AND the version cut from it, so one
        // listing carries both rows the summary projection serves.
        let listing = emu
            .call(
                "GET",
                &format!(
                    "/automated-reasoning-policies?policyArn={}",
                    label(&policy_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            listing.status, 200,
            "case {case}: ListAutomatedReasoningPolicies must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        for (revision, arn) in [("draft", &policy_arn), ("version", &versioned)] {
            let summary = row_named(
                case,
                &listing,
                "policyArn",
                "automatedReasoningPolicySummaries",
                arn,
            );
            for member in ["createdAt", "updatedAt"] {
                let text = row_text(case, &summary, member);
                let view = format!("{case} / listed {revision} / {member}");
                assert_millisecond_instant(&view, &text);
                assert_eq!(
                    text, expected,
                    "case {view}: expected {expected:?}, got {text:?}"
                );
            }
        }

        // The read of the same revision serves the one text its listing row does.
        let read = get_policy(&emu, &policy_arn).await;
        assert_eq!(
            read.status, 200,
            "case {case}: GetAutomatedReasoningPolicy must answer 200, got {} {:?}",
            read.status, read.body
        );
        for member in ["createdAt", "updatedAt"] {
            let text = read.text(member);
            let view = format!("{case} / GetAutomatedReasoningPolicy / {member}");
            assert_millisecond_instant(&view, &text);
            assert_eq!(
                text, expected,
                "case {view}: expected {expected:?}, got {text:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// 4. The UNFILTERED listing: every policy of the region, over the pages it is walked in.
// ---------------------------------------------------------------------------------------

/// The policies the unfiltered listing is driven over: names differing in spelling, each a
/// record of its own, so the listing carries several rows and each one reports its OWN
/// recorded instant.
const LISTED_POLICY_NAMES: &[&str] = &[
    "unfiltered instant probe",
    "unfiltered-instant-probe-two",
    "unfiltered_instant_probe_3",
];

/// The page sizes the listing is walked with: the whole listing at once (`maxResults`
/// absent, so the member's own modelled default of 25 rows, past this table's row count) and
/// one row per page, which is the smallest `maxResults` the member admits
/// (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicies")`: `range
/// 1..1000`).
const PAGE_SIZES: &[Option<usize>] = &[None, Some(1)];

/// The row of `rows` whose `policyArn` is `policy_arn`, panicking when the walk collected
/// none.
fn collected_row<'a>(case: &str, rows: &'a [Value], policy_arn: &str) -> &'a Value {
    rows.iter()
        .find(|row| row.get("policyArn").and_then(Value::as_str) == Some(policy_arn))
        .unwrap_or_else(|| {
            panic!("case {case}: the listing must carry the row {policy_arn:?}, got {rows:?}")
        })
}

/// Every row of the unfiltered listing, collected page by page: `page_size` is the
/// `maxResults` each request carries, and the walk resumes at the `nextToken` the previous
/// page issued until a page issues none.
async fn walk_unfiltered_listing(
    case: &str,
    emu: &Emulator,
    page_size: Option<usize>,
) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    // The walk is bounded by the rows there are to collect: one page per row at the smallest
    // page size, plus the request that finds the listing exhausted.
    for _ in 0..=LISTED_POLICY_NAMES.len() {
        let mut query: Vec<String> = Vec::new();
        if let Some(size) = page_size {
            query.push(format!("maxResults={size}"));
        }
        if let Some(token) = token.as_deref() {
            query.push(format!("nextToken={}", label(token)));
        }
        let path = if query.is_empty() {
            "/automated-reasoning-policies".to_string()
        } else {
            format!("/automated-reasoning-policies?{}", query.join("&"))
        };
        let page = emu.call("GET", &path, None).await;
        assert_eq!(
            page.status, 200,
            "case {case}: ListAutomatedReasoningPolicies must answer 200, got {} {:?}",
            page.status, page.body
        );
        let served = page
            .get("automatedReasoningPolicySummaries")
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the listing reports its summaries as a list, got {:?}",
                    page.body
                )
            })
            .clone();
        rows.extend(served);
        token = page
            .get("nextToken")
            .as_str()
            .map(::std::string::ToString::to_string);
        if token.is_none() {
            return rows;
        }
    }
    panic!("case {case}: the paged walk must reach the end of the listing, got {rows:?}")
}

#[tokio::test]
async fn the_unfiltered_listing_serves_every_recorded_instant_at_whole_milliseconds() {
    let emu = emulator();
    let mut policies: Vec<String> = Vec::new();
    for name in LISTED_POLICY_NAMES {
        let created = create_policy(&emu, name).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
            created.status, created.body
        );
        policies.push(created.text("policyArn"));
    }

    // Rows differ in the sub-second offset every stored instant holds, spanning the span a
    // millisecond truncation can move; each policy is fixed at its OWN whole second, so a
    // row that reported another policy's instant would be caught too.
    for row in OFFSET_CASES {
        for (index, policy_arn) in policies.iter().enumerate() {
            record_instants_at(
                &emu,
                policy_arn,
                SystemTime::UNIX_EPOCH
                    + Duration::new(
                        AT_SECONDS + u64::try_from(index).expect("a row index fits a second"),
                        row.nanos,
                    ),
            );
        }

        for page_size in PAGE_SIZES {
            let case = match page_size {
                Some(size) => format!("{} / maxResults={size}", row.case),
                None => format!("{} / the whole listing", row.case),
            };
            let rows = walk_unfiltered_listing(&case, &emu, *page_size).await;
            assert_eq!(
                rows.len(),
                policies.len(),
                "case {case}: the unfiltered listing reports the working draft of every policy \
                 of the region, got {rows:?}"
            );
            for (index, policy_arn) in policies.iter().enumerate() {
                let summary = collected_row(&case, &rows, policy_arn);
                let expected = instant_text(
                    AT_SECONDS + u64::try_from(index).expect("a row index fits a second"),
                    row.millis,
                );
                for member in ["createdAt", "updatedAt"] {
                    let text = row_text(&case, summary, member);
                    let view = format!("{case} / {policy_arn} / {member}");
                    assert_millisecond_instant(&view, &text);
                    assert_eq!(
                        text, expected,
                        "case {view}: expected {expected:?}, got {text:?}"
                    );
                }
            }
        }
    }
}
