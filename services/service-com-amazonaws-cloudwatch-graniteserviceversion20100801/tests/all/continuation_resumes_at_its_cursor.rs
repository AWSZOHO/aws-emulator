// SPDX-License-Identifier: CC0-1.0

//! WHERE a continuation of a paginated listing of this service resumes: at the POSITION its cursor
//! names, whatever the selection has done since the page that minted it.
//!
//! THE RULE: a `NextToken` names a position an enumeration already REACHED — "The token returned by
//! a previous call to indicate that there is more data available."
//! (`DescribeAlarmsInput$NextToken`), "The token that marks the start of the next batch of returned
//! results." (`DescribeAlarmsOutput$NextToken`), "The token returned from a previous call to
//! indicate where to continue retrieving results." (`ListAlarmMuteRulesInput$NextToken`) — so the
//! page a continuation is served holds the items of the selection from that position ON, and never
//! an item an earlier page of the walk already delivered. A position at or past the end of the
//! selection as it NOW stands therefore holds nothing: the empty final page, carrying no token —
//! "If this field is absent, there are no more results to retrieve."
//! (`ListAlarmMuteRulesOutput$NextToken`) — which is what terminates a client's walk.
//!
//! What a client gets from it: a loop that pages while it is handed a token stops, and the items it
//! accumulates are each of the selection's exactly once.
//!
//! The rows span what the rule generalises over — WHAT the selection did between the token being
//! minted and the walk resuming (nothing, the items past the cursor removed, every item removed,
//! the item the cursor itself names removed, an item added before the cursor, an item added past
//! it, so the continuation spans several pages) — across both of this service's listings whose
//! page sizes and cursors are these: the alarm listing narrowed by a name prefix and the alarm mute
//! rule listing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The mute-rule request builder, its ARN and its listing reader already exist beside this suite,
// for the same resource: this suite writes and reads a rule through them rather than a second copy.
use crate::alarm_mute_rules::{listed_arns, put_request, rule_arn};
use crate::harness::{build_router, metric_alarm_request, ok, DEFAULT_REGION};

/// The prefix every item this suite writes is named under, so the alarm listing it walks holds
/// exactly what a row created.
const PREFIX: &str = "resumed-at-cursor-";

/// The items each row starts from, in the order a listing of them reports them. Named so they sort
/// in creation order, and one more than two pages of [`PAGE`] hold, so a cursor minted from the
/// first page names an item with items both before and after it.
const HELD: [&str; 4] = ["000", "001", "002", "003"];

/// The page size the walk asks for, which cuts [`HELD`] into pages.
const PAGE: i64 = 2;

/// The items the FIRST page of that walk delivers, and so the ones no continuation of it may hand
/// the client a second time.
const FIRST_PAGE: [&str; 2] = ["000", "001"];

/// One of this service's listings that serves a continuation of its own walk.
#[derive(Clone, Copy, Debug)]
enum Listing {
    /// `DescribeAlarms`, narrowed by [`PREFIX`].
    Alarms,
    /// `ListAlarmMuteRules`.
    MuteRules,
}

/// Both of them.
const LISTINGS: [Listing; 2] = [Listing::Alarms, Listing::MuteRules];

impl Listing {
    /// The operation one page of this listing is read through.
    fn operation(self) -> &'static str {
        match self {
            Self::Alarms => "DescribeAlarms",
            Self::MuteRules => "ListAlarmMuteRules",
        }
    }

    /// The name the item `suffix` names is written under.
    fn name(suffix: &str) -> String {
        format!("{PREFIX}{suffix}")
    }

    /// How this listing IDENTIFIES that item in an answer: the alarm listing reports an alarm's
    /// name, while `AlarmMuteRuleSummary` models no name member, only the ARN.
    fn identity(self, suffix: &str) -> String {
        match self {
            Self::Alarms => Self::name(suffix),
            Self::MuteRules => rule_arn(DEFAULT_REGION, &Self::name(suffix)),
        }
    }

    /// Write the item `suffix` names.
    async fn given(self, router: &MultiServiceRouter, suffix: &str) {
        let name = Self::name(suffix);
        match self {
            Self::Alarms => {
                ok(router, "PutMetricAlarm", &metric_alarm_request(&name)).await;
            }
            Self::MuteRules => {
                // A window that opens every minute and stays open an hour, so what the clock makes
                // of the rule cannot change while the suite runs.
                ok(
                    router,
                    "PutAlarmMuteRule",
                    &put_request(&name, "cron(* * * * *)", "PT1H"),
                )
                .await;
            }
        }
    }

    /// Remove it again.
    async fn removed(self, router: &MultiServiceRouter, suffix: &str) {
        let name = Self::name(suffix);
        match self {
            Self::Alarms => {
                ok(router, "DeleteAlarms", &json!({"AlarmNames": [name]})).await;
            }
            Self::MuteRules => {
                ok(
                    router,
                    "DeleteAlarmMuteRule",
                    &json!({"AlarmMuteRuleName": name}),
                )
                .await;
            }
        }
    }

    /// One page of this listing, as a request asks for it.
    fn request(self, page_size: i64, token: Option<&str>) -> Value {
        let mut request = match self {
            Self::Alarms => json!({"AlarmNamePrefix": PREFIX, "MaxRecords": page_size}),
            Self::MuteRules => json!({"MaxRecords": page_size}),
        };
        if let Some(token) = token {
            request["NextToken"] = json!(token);
        }
        request
    }

    /// The identities an answer of this listing delivered, in the order it delivered them.
    fn delivered(self, answered: &Value) -> Vec<String> {
        match self {
            Self::Alarms => answered
                .get("MetricAlarms")
                .and_then(Value::as_array)
                .map(|alarms| {
                    alarms
                        .iter()
                        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
                        .map(ToString::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            Self::MuteRules => listed_arns(answered),
        }
    }
}

/// The token an answer owes the page after it, if any.
fn next_token(answered: &Value) -> Option<String> {
    answered
        .get("NextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// One row: what the selection does after the cursor is minted, and which items the walk resuming
/// with that cursor must then deliver.
struct Row {
    /// What the row is, for the assertions to name.
    case: &'static str,
    /// The items written after the token was minted.
    added: &'static [&'static str],
    /// The items deleted after the token was minted.
    removed: &'static [&'static str],
    /// The items, in listing order, the continuation's walk must deliver — the selection from the
    /// cursor's position on, as it stands when the walk resumes.
    expected: &'static [&'static str],
}

/// Every row this rule is asserted over.
const ROWS: [Row; 6] = [
    Row {
        case: "the selection is untouched",
        added: &[],
        removed: &[],
        expected: &["002", "003"],
    },
    Row {
        case: "the items past the cursor are deleted, exhausting the walk",
        added: &[],
        removed: &["002", "003"],
        expected: &[],
    },
    Row {
        case: "every item is deleted",
        added: &[],
        removed: &["000", "001", "002", "003"],
        expected: &[],
    },
    Row {
        case: "the item the cursor itself names is deleted",
        added: &[],
        removed: &["002"],
        expected: &["003"],
    },
    Row {
        // `000a` sorts between `000` and `001`, so it lies BEFORE the cursor: a continuation
        // resumes at a position in the listing's order, not after a count of items.
        case: "an item sorting before the cursor is added",
        added: &["000a"],
        removed: &[],
        expected: &["002", "003"],
    },
    Row {
        case: "an item sorting past the cursor is added, so the walk takes two more pages",
        added: &["004"],
        removed: &[],
        expected: &["002", "003", "004"],
    },
];

#[tokio::test]
async fn a_continuation_delivers_the_selection_from_its_cursor_on() {
    for listing in LISTINGS {
        for row in &ROWS {
            let router = build_router();
            for suffix in HELD {
                listing.given(&router, suffix).await;
            }

            // The first page of the walk, and the cursor it owes the page after it.
            let first = ok(&router, listing.operation(), &listing.request(PAGE, None)).await;
            let case = format!("{listing:?} with {}", row.case);
            assert_eq!(
                listing.delivered(&first),
                FIRST_PAGE
                    .iter()
                    .map(|suffix| listing.identity(suffix))
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the first page to deliver {FIRST_PAGE:?}, got {first}"
            );
            let minted = next_token(&first).unwrap_or_else(|| {
                panic!("case {case:?}: a page of {PAGE} of {} items owes a token", HELD.len())
            });

            // What the row does to the selection while the client holds that cursor.
            for suffix in row.added {
                listing.given(&router, suffix).await;
            }
            for suffix in row.removed {
                listing.removed(&router, suffix).await;
            }

            // The client's walk, resumed with the cursor: it pages while it is handed a token.
            let mut collected: Vec<String> = Vec::new();
            let mut carried = Some(minted);
            let mut pages = 0_usize;
            while let Some(resume) = carried {
                let answered = ok(
                    &router,
                    listing.operation(),
                    &listing.request(PAGE, Some(&resume)),
                )
                .await;
                pages += 1;
                assert!(
                    pages <= HELD.len() + 2,
                    "case {case:?}: the walk must end rather than loop, it was served {pages} \
                     pages holding {collected:?}"
                );
                collected.extend(listing.delivered(&answered));
                carried = next_token(&answered);
            }

            let expected: Vec<String> = row
                .expected
                .iter()
                .map(|suffix| listing.identity(suffix))
                .collect();
            assert_eq!(
                collected, expected,
                "case {case:?}: expected the continuation to deliver {expected:?} over {pages} \
                 pages, got {collected:?}"
            );
            // The half of the rule the client feels: not one item of the page that minted the
            // cursor comes back.
            for suffix in FIRST_PAGE {
                let already_had = listing.identity(suffix);
                assert!(
                    !collected.contains(&already_had),
                    "case {case:?}: the continuation must not re-deliver {already_had:?}, \
                     got {collected:?}"
                );
            }

            // None of those readings changed the selection: a request carrying no continuation is
            // still answered every item the store now holds, in the listing's own order.
            let mut standing: Vec<&str> = HELD.to_vec();
            standing.extend(row.added);
            standing.retain(|suffix| !row.removed.contains(suffix));
            standing.sort_unstable();
            let whole = ok(&router, listing.operation(), &listing.request(100, None)).await;
            assert_eq!(
                listing.delivered(&whole),
                standing
                    .iter()
                    .map(|suffix| listing.identity(suffix))
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the selection to still hold {standing:?}, got {whole}"
            );
        }
    }
}
