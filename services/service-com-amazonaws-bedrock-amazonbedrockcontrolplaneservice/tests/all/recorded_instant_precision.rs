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
//!    host clock happened to hand over. Each offset is served over every form the listing's
//!    `policyArn` filter admits — none at all, the policy's unversioned ARN and a versioned
//!    one — so the summary projection is read over the whole of that filter's rule.
//! 4. The SCOPE the rows reporting such an instant were selected by, over the whole
//!    unfiltered listing — every policy of the signing region, each holding its own instant —
//!    and over the pages that listing is walked in: one page carrying everything, and one row
//!    per page. (3) drives one policy at a time, so a listing carrying SEVERAL rows, and the
//!    ordering and paging the unfiltered branch runs over them, is only covered here — which
//!    is the scope a client enumerating policies reads.
//! 5. The MEMBERS the rule reaches, over whole response bodies rather than over a list of
//!    member names: every string a response carries that is an RFC 3339 UTC instant, at any
//!    depth, across further resource families (a marketplace model endpoint, a Provisioned
//!    Throughput and an Automated Reasoning policy build workflow) and the write, the read and
//!    the listing of each. The rows of (1) to (4) name the members they read, so a member they
//!    do not name — a nested one, or one a response grows later — is only covered here.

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

/// One row of the filter table: a form the listing's `policyArn` filter admits, and the
/// revisions a listing taking it reports.
struct FilterCase<'a> {
    /// What the row contributes: the filter form it stands for.
    case: &'static str,
    /// The `policyArn` the request carries, absent on the row driving the unfiltered branch.
    policy_arn: Option<&'a str>,
    /// The revisions the listing must report, each as what it is and its own ARN.
    revisions: &'a [(&'static str, &'a str)],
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

        // Every form the listing's `policyArn` filter admits, so the rule is read over the
        // whole of that filter's rule rather than over one of its branches: no filter at all
        // (the working draft of every policy of the region), the policy's unversioned ARN
        // (its draft AND the version cut from it, so one listing carries both rows the
        // summary projection serves), and a versioned ARN (that one version).
        let filters = [
            FilterCase {
                case: "no policyArn filter",
                policy_arn: None,
                revisions: &[("draft", policy_arn.as_str())],
            },
            FilterCase {
                case: "the unversioned policyArn",
                policy_arn: Some(policy_arn.as_str()),
                revisions: &[("draft", policy_arn.as_str()), ("version", &versioned)],
            },
            FilterCase {
                case: "a versioned policyArn",
                policy_arn: Some(versioned.as_str()),
                revisions: &[("version", &versioned)],
            },
        ];
        for filter in filters {
            let filter_case = filter.case;
            let path = match filter.policy_arn {
                Some(arn) => {
                    format!("/automated-reasoning-policies?policyArn={}", label(arn))
                }
                None => "/automated-reasoning-policies".to_string(),
            };
            let listing = emu.call("GET", &path, None).await;
            assert_eq!(
                listing.status, 200,
                "case {case} / {filter_case}: ListAutomatedReasoningPolicies must answer 200, \
                 got {} {:?}",
                listing.status, listing.body
            );
            for (revision, arn) in filter.revisions {
                let summary = row_named(
                    case,
                    &listing,
                    "policyArn",
                    "automatedReasoningPolicySummaries",
                    arn,
                );
                for member in ["createdAt", "updatedAt"] {
                    let text = row_text(case, &summary, member);
                    let view = format!("{case} / {filter_case} / listed {revision} / {member}");
                    assert_millisecond_instant(&view, &text);
                    assert_eq!(
                        text, expected,
                        "case {view}: expected {expected:?}, got {text:?}"
                    );
                }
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

// ---------------------------------------------------------------------------------------
// 5. Every instant a response carries, over further resource families.
// ---------------------------------------------------------------------------------------

/// A marketplace model source `modelSourceIdentifier` admits
/// (`smithy_query(query="shape",shape="ModelSourceIdentifier")`: pattern
/// `arn:aws:sagemaker:.*:hub-content/SageMakerPublicHub/Model/.*`).
const MARKETPLACE_MODEL_SOURCE: &str = "arn:aws:sagemaker:us-west-2:aws:hub-content/SageMakerPublicHub/Model/huggingface-llm-mistral-7b-instruct/1.0.0";

/// An execution role `SageMakerEndpoint$executionRole` admits (pattern
/// `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`).
const MARKETPLACE_EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/bedrock-marketplace-endpoint";

/// The model ids the account's catalog offers WITH Provisioned Throughput: rows of
/// `bedrock::state::FOUNDATION_MODELS` whose `inferenceTypesSupported` carries `PROVISIONED`.
///
/// Amazon Bedrock publishes a model's throughput offerings under SEPARATE ids — the base id
/// in "base model IDs (on-demand throughput)" and the version-and-context qualified id of the
/// same model in the provisioned-throughput table beside it — so reserved capacity is bought
/// over the QUALIFIED id and a base id published on demand only backs no purchase at all. The
/// rows differ in how far the published id is qualified (one qualifier and two) and in who
/// publishes the model, which is what the purchase below is driven over; the catalogue row of
/// each is read back in [`assert_offers_provisioned_throughput`], so an id the catalogue stops
/// offering reserved capacity over fails as the premise it is.
const PROVISIONABLE_MODELS: &[&str] = &[
    "amazon.titan-embed-image-v1:0",
    "meta.llama3-1-70b-instruct-v1:0:128k",
];

/// Assert `model_id` is a row this service's published catalogue offers with Provisioned
/// Throughput, so a purchase over it is answered about the account's model units rather than
/// refused as a model no reserved capacity is offered over.
fn assert_offers_provisioned_throughput(case: &str, model_id: &str) {
    let Some(model) = bedrock::state::FOUNDATION_MODELS
        .iter()
        .find(|model| model.model_id == model_id)
    else {
        panic!("case {case}: the published catalogue carries no model {model_id:?}");
    };
    assert!(
        bedrock::state::supports_provisioned_throughput(model),
        "case {case}: a Provisioned Throughput is bought over an id the catalogue offers \
         reserved capacity under, and {model_id:?} is published as {:?}",
        model.inference_types_supported
    );
}

/// A commitment term `CommitmentDuration` admits
/// (`smithy_query(query="shape",shape="CommitmentDuration")`: `[OneMonth, SixMonths]`). A
/// purchase with no commitment draws on a quota granted at zero, so a row that must be
/// admitted carries one.
const COMMITMENT: &str = "OneMonth";

/// A build workflow type `AutomatedReasoningPolicyBuildWorkflowType` admits
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowType")`).
const BUILD_WORKFLOW_TYPE: &str = "INGEST_CONTENT";

/// A document content type `AutomatedReasoningPolicyBuildWorkflowDocument` admits
/// (`documentContentType`: `[pdf, txt]`).
const BUILD_DOCUMENT_CONTENT_TYPE: &str = "txt";

/// One source document's bytes, base64 as a `Blob` member travels on the restJson1 wire.
const BUILD_DOCUMENT_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// Whether `text` is a UTC RFC 3339 instant: a `…T…Z` value the very codec the wire reads
/// with parses. An id, an ARN, a status or a hash is not, so the walk below passes over it.
fn is_instant_shaped(text: &str) -> bool {
    text.ends_with('Z')
        && text.contains('T')
        && ::aws_smithy_types::DateTime::from_str(
            text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .is_ok()
}

/// Every instant `body` carries at any depth, each paired with the JSON path it sits at.
///
/// Read off the BODY rather than off a list of member names, so a member no row above names —
/// one nested inside another structure, or one a response grows later — is held to the same
/// rule as `createdAt` is.
fn instants_of(path: &str, body: &Value, found: &mut Vec<(String, String)>) {
    match body {
        Value::Object(members) => {
            for (name, value) in members {
                instants_of(&format!("{path}.{name}"), value, found);
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                instants_of(&format!("{path}[{index}]"), value, found);
            }
        }
        Value::String(text) if is_instant_shaped(text) => {
            found.push((path.to_string(), text.clone()));
        }
        _ => {}
    }
}

/// Assert every instant `reply` carries is millisecond-or-coarser, and that it carries at
/// least `least` of them, so a row cannot pass on a response that reports no instant at all.
///
/// The instants a row reaching this is driven over are the ones the service read off the HOST
/// clock while serving the create, so a member reporting the resolution that clock hands over
/// rather than the record's own carries more than three fractional digits here.
fn assert_reply_instants(case: &str, reply: &Reply, least: usize) {
    let mut found: Vec<(String, String)> = Vec::new();
    instants_of("$", &reply.body, &mut found);
    assert!(
        found.len() >= least,
        "case {case}: expected at least {least} reported instant(s), got {found:?} from {:?}",
        reply.body
    );
    for (path, text) in &found {
        assert_millisecond_instant(&format!("{case} / {path}"), text);
    }
}

/// The nested string member `path` of a reply body, panicking when the response omits it.
fn nested_text(case: &str, reply: &Reply, path: &[&str]) -> String {
    let mut value = &reply.body;
    for name in path {
        value = value.get(name).unwrap_or_else(|| {
            panic!(
                "case {case}: the response must carry {}, got {:?}",
                path.join("."),
                reply.body
            )
        });
    }
    value
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: {} must be a string, got {value:?}",
                path.join(".")
            )
        })
        .to_string()
}

#[tokio::test]
async fn a_marketplace_model_endpoint_reports_every_instant_at_whole_milliseconds() {
    let emu = emulator();
    // Rows differ in the endpoint's name and instance count, so each is a record of its own,
    // written at its own instant.
    for (name, instances) in [("instant-probe-endpoint", 1), ("instant-probe-endpoint-2", 2)] {
        let created = emu
            .call(
                "POST",
                "/marketplace-model/endpoints",
                Some(json!({
                    "endpointName": name,
                    "modelSourceIdentifier": MARKETPLACE_MODEL_SOURCE,
                    "endpointConfig": {
                        "sageMaker": {
                            "initialInstanceCount": instances,
                            "instanceType": "ml.g5.2xlarge",
                            "executionRole": MARKETPLACE_EXECUTION_ROLE,
                        }
                    },
                    "acceptEula": true,
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreateMarketplaceModelEndpoint must answer 200, got {} {:?}",
            created.status, created.body
        );
        // `createdAt` and `updatedAt` sit INSIDE the `marketplaceModelEndpoint` member, so the
        // walk reaching them is the point of this row.
        assert_reply_instants(&format!("{name:?} / CreateMarketplaceModelEndpoint"), &created, 2);
        let endpoint_arn = nested_text(name, &created, &["marketplaceModelEndpoint", "endpointArn"]);

        let read = emu
            .call(
                "GET",
                &format!("/marketplace-model/endpoints/{}", label(&endpoint_arn)),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: GetMarketplaceModelEndpoint must answer 200, got {} {:?}",
            read.status, read.body
        );
        assert_reply_instants(&format!("{name:?} / GetMarketplaceModelEndpoint"), &read, 2);

        let listing = emu.call("GET", "/marketplace-model/endpoints", None).await;
        assert_eq!(
            listing.status, 200,
            "case {name:?}: ListMarketplaceModelEndpoints must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        assert_reply_instants(&format!("{name:?} / ListMarketplaceModelEndpoints"), &listing, 2);
    }
}

#[tokio::test]
async fn a_provisioned_throughput_reports_every_instant_at_whole_milliseconds() {
    let emu = emulator();
    // Rows differ in the Provisioned Throughput's name and in the published model id it is
    // bought over, so each is a record of its own, written at its own instant.
    for (name, model_id) in [
        ("instant-probe-throughput", PROVISIONABLE_MODELS[0]),
        ("instant_probe_throughput_2", PROVISIONABLE_MODELS[1]),
    ] {
        assert_offers_provisioned_throughput(name, model_id);
        let created = emu
            .call(
                "POST",
                "/provisioned-model-throughput",
                Some(json!({
                    "provisionedModelName": name,
                    "modelId": model_id,
                    "modelUnits": 1,
                    "commitmentDuration": COMMITMENT,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {name:?}: CreateProvisionedModelThroughput must answer 201, got {} {:?}",
            created.status, created.body
        );
        let provisioned_arn = created.text("provisionedModelArn");

        let read = emu
            .call(
                "GET",
                &format!(
                    "/provisioned-model-throughput/{}",
                    label(&provisioned_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: GetProvisionedModelThroughput must answer 200, got {} {:?}",
            read.status, read.body
        );
        // `creationTime` and `lastModifiedTime` are both `@required` on this read.
        assert_reply_instants(&format!("{name:?} / GetProvisionedModelThroughput"), &read, 2);

        let listing = emu.call("GET", "/provisioned-model-throughputs", None).await;
        assert_eq!(
            listing.status, 200,
            "case {name:?}: ListProvisionedModelThroughputs must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        assert_reply_instants(
            &format!("{name:?} / ListProvisionedModelThroughputs"),
            &listing,
            2,
        );
    }
}

#[tokio::test]
async fn a_build_workflow_reports_every_instant_at_whole_milliseconds() {
    let emu = emulator();
    // Rows differ in the document the build was started over, so each workflow is a record of
    // its own, written at its own instant.
    for document in ["instant-probe-document", "instant probe document two"] {
        let created = create_policy(&emu, &format!("policy for {document}")).await;
        assert_eq!(
            created.status, 200,
            "case {document:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
            created.status, created.body
        );
        let policy_arn = created.text("policyArn");

        let started = emu
            .call(
                "POST",
                &format!(
                    "/automated-reasoning-policies/{}/build-workflows/{BUILD_WORKFLOW_TYPE}/start",
                    label(&policy_arn)
                ),
                Some(json!({
                    "workflowContent": {
                        "documents": [{
                            "document": BUILD_DOCUMENT_BLOB,
                            "documentContentType": BUILD_DOCUMENT_CONTENT_TYPE,
                            "documentName": document,
                        }]
                    }
                })),
            )
            .await;
        assert_eq!(
            started.status, 200,
            "case {document:?}: StartAutomatedReasoningPolicyBuildWorkflow must answer 200, got \
             {} {:?}",
            started.status, started.body
        );
        let build_workflow_id = started.text("buildWorkflowId");

        let read = emu
            .call(
                "GET",
                &format!(
                    "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}",
                    label(&policy_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {document:?}: GetAutomatedReasoningPolicyBuildWorkflow must answer 200, got {} \
             {:?}",
            read.status, read.body
        );
        assert_reply_instants(
            &format!("{document:?} / GetAutomatedReasoningPolicyBuildWorkflow"),
            &read,
            2,
        );

        let listing = emu
            .call(
                "GET",
                &format!(
                    "/automated-reasoning-policies/{}/build-workflows",
                    label(&policy_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            listing.status, 200,
            "case {document:?}: ListAutomatedReasoningPolicyBuildWorkflows must answer 200, got \
             {} {:?}",
            listing.status, listing.body
        );
        assert_reply_instants(
            &format!("{document:?} / ListAutomatedReasoningPolicyBuildWorkflows"),
            &listing,
            2,
        );
    }
}
