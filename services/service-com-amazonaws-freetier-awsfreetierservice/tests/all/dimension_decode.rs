// SPDX-License-Identifier: CC0-1.0

//! One decoding of a `GetFreeTierUsage` `Dimensions` comparison, seen from both
//! sides of the operation's two-phase split.
//!
//! RULE: a comparison is decoded once — `MatchOptions` names exactly one option,
//! and on a dimension whose value is a magnitude each of `Values` is the number
//! that value reads as, ignoring the whitespace around it — and that one decode
//! decides both whether the request is answered at all and which records it
//! selects: a comparison the decode cannot read is refused with the modelled
//! `ValidationException` (HTTP 400) at every level of the expression, never
//! answered with a page that silently dropped it.
//!
//! Grounding: `DimensionValues$MatchOptions` — "You can specify only one of
//! these values in the array" — and `DimensionValues$Values` — "the results all
//! match at least one of the specified values"
//! (`smithy_query(query="shape",shape="DimensionValues")`); `USAGE_PERCENTAGE`
//! is the one `Dimension` whose record value is a number
//! (`smithy_query(query="shape",shape="Dimension")`), so it is the one that
//! compares by magnitude.
//!
//! The rows differ along what the rule generalises over: the magnitude compared
//! against (zero, each magnitude a record actually holds, one above every
//! record, a bound no percentage reaches, a negative), the spelling that names
//! it (plain, padded with spaces on either side or both, scientific), the
//! match option, how many options the array holds, which of several values is
//! unreadable, and how deeply the comparison is nested. The harness is the one
//! `free_tier.rs` builds.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_freetier_awsfreetierservice::ops::types::MATCH_OPTION_VALUES;
use service_com_amazonaws_freetier_awsfreetierservice::state::{
    DimensionValue, MATCH_CONTAINS, MATCH_ENDS_WITH, MATCH_STARTS_WITH,
};

use crate::free_tier::{
    admitted_value, call, error_code, expected_for_dimension, harness, ok, reported_record, text,
    MAX_VALUE_LENGTH,
};

/// The `Dimension` whose record value is a magnitude, and the two match options
/// that compare magnitudes.
const USAGE_PERCENTAGE: &str = "USAGE_PERCENTAGE";
const EQUALS: &str = "EQUALS";
const GREATER_THAN_OR_EQUAL: &str = "GREATER_THAN_OR_EQUAL";

/// A `Dimension` whose record value is text, for the rows about the option
/// array rather than about magnitudes.
const SERVICE: &str = "SERVICE";

/// A second `Dimension` whose record value is text, so a row can compare one
/// dimension against several values at once.
const REGION: &str = "REGION";

/// A usage record's identity, for comparing sets of records.
fn record_key(record: &Value) -> String {
    format!(
        "{}|{}|{}",
        text(record, "service"),
        text(record, "usageType"),
        text(record, "region")
    )
}

/// Every usage record the account reports, unfiltered.
async fn all_records(router: &MultiServiceRouter) -> Vec<Value> {
    ok(router, "GetFreeTierUsage", &json!({"maxResults": 1000}))
        .await["freeTierUsages"]
        .as_array()
        .expect("freeTierUsages is a list")
        .clone()
}

/// The share of its limit a reported record has used, as a percentage — the
/// value `USAGE_PERCENTAGE` compares, asked of the crate's own statement of it
/// (`crate::state::UsageRecord::usage_percentage`, reached through
/// [`reported_record`]) so the expectation follows the rule the handler
/// evaluates rather than a copy of it.
fn percentage(record: &Value) -> f64 {
    reported_record(record).usage_percentage()
}

/// The records a magnitude comparison must select, asked of the crate's own
/// statement of how each match option compares
/// (`crate::state::DimensionValue::matches`) so this suite pins the handler
/// against the rule it evaluates rather than against a copy of it.
fn expected_for_magnitude(records: &[Value], option: &str, magnitude: f64) -> BTreeSet<String> {
    let probe = DimensionValue::Number(magnitude);
    records
        .iter()
        .filter(|record| DimensionValue::Number(percentage(record)).matches(&probe, option))
        .map(record_key)
        .collect()
}

/// The records a filter selects, by identity.
async fn selected(router: &MultiServiceRouter, filter: &Value) -> BTreeSet<String> {
    ok(
        router,
        "GetFreeTierUsage",
        &json!({"maxResults": 1000, "filter": filter}),
    )
    .await["freeTierUsages"]
        .as_array()
        .expect("freeTierUsages is a list")
        .iter()
        .map(record_key)
        .collect()
}

/// One `Dimensions` comparison as a filter expression.
fn comparison(key: &str, options: &[&str], values: &[String]) -> Value {
    json!({"Dimensions": {"Key": key, "Values": values, "MatchOptions": options}})
}

/// Assert that one filter is refused with the modelled `ValidationException`
/// (HTTP 400) rather than answered.
async fn refuses(router: &MultiServiceRouter, case: &str, filter: &Value) {
    let (status, payload) = call(
        router,
        "GetFreeTierUsage",
        &json!({"maxResults": 1000, "filter": filter}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?} ({filter}): expected HTTP 400, got {status} with {payload}"
    );
    assert_eq!(
        error_code(&payload),
        "ValidationException",
        "case {case:?} ({filter}): expected a ValidationException, got {payload}"
    );
}

// The modelled bounds of one filter value — `Value` is 1..20 characters and
// matches a pattern that admits the space but no other whitespace and no
// leading `+` (`smithy_query(query="shape",shape="Value")`) — are the test
// tree's one statement of them (`crate::free_tier::MAX_VALUE_LENGTH`). Every
// probe below stays inside them, so each row is a value the service accepts and
// then has to read.

/// Spellings that all name `magnitude`: the shortest form that round-trips, the
/// same padded with spaces before, after and on both sides, and the scientific
/// form — keeping only those a `Value` can hold at all.
fn spellings(magnitude: f64) -> Vec<String> {
    let plain = format!("{magnitude}");
    let scientific = format!("{magnitude:e}");
    let candidates = [
        plain.clone(),
        format!(" {plain}"),
        format!("{plain} "),
        format!("  {plain} "),
        scientific.clone(),
        format!(" {scientific} "),
    ];
    let spellings: Vec<String> = candidates
        .into_iter()
        .filter(|spelling| (1..=MAX_VALUE_LENGTH).contains(&spelling.len()))
        .collect();
    assert!(
        spellings.len() > 1,
        "case {magnitude}: the probe must have several spellings inside the modelled length, \
         got {spellings:?}"
    );
    for spelling in &spellings {
        let read = spelling.trim().parse::<f64>().unwrap_or_else(|error| {
            panic!("case {spelling:?}: the probe must name a magnitude: {error}")
        });
        assert!(
            read.to_bits() == magnitude.to_bits(),
            "case {spelling:?}: the probe must name {magnitude}, got {read}"
        );
    }
    spellings
}

/// RULE, from the evaluating side: every spelling of one magnitude selects
/// exactly the records the comparison holds for, because the magnitude a value
/// names is read once and the records are then compared against that number.
#[tokio::test]
async fn one_magnitude_selects_the_same_records_however_it_is_spelled() {
    let (router, _engine) = harness();
    let records = all_records(&router).await;
    assert!(
        records.len() > 1,
        "case setup: the account must hold several usage records, got {}",
        records.len()
    );

    // The magnitudes to compare against: zero, every magnitude a record
    // actually holds, one just above the largest, the percentage bound no
    // record reaches, and a negative.
    let mut magnitudes: Vec<f64> = vec![0.0, 100.0, -12.5];
    magnitudes.extend(records.iter().map(percentage));
    let highest = magnitudes
        .iter()
        .copied()
        .fold(f64::MIN, |highest, magnitude| highest.max(magnitude));
    magnitudes.push(highest + 1.0);

    for magnitude in magnitudes {
        for option in [EQUALS, GREATER_THAN_OR_EQUAL] {
            // The rule's own expectation, over the records the service reports:
            // a record matches when its percentage compares to the magnitude
            // under this option.
            let expected = expected_for_magnitude(&records, option, magnitude);

            for spelling in spellings(magnitude) {
                let case = format!("{USAGE_PERCENTAGE} {option} {spelling:?}");
                let filter = comparison(
                    USAGE_PERCENTAGE,
                    &[option],
                    std::slice::from_ref(&spelling),
                );
                let got = selected(&router, &filter).await;
                assert_eq!(
                    got, expected,
                    "case {case:?}: expected {expected:?}, got {got:?}"
                );

                // The same magnitude beside a magnitude no record reaches: a
                // record matches at least one of `Values`, and under either
                // option nothing matches the unreachable one, so the selection
                // is unchanged.
                let widened = comparison(
                    USAGE_PERCENTAGE,
                    &[option],
                    &[spelling, format!("{}", highest + 1_000.0)],
                );
                let got = selected(&router, &widened).await;
                assert_eq!(
                    got, expected,
                    "case {case:?} beside an unreachable magnitude: expected {expected:?}, \
                     got {got:?}"
                );
            }
        }
    }
}

/// RULE, from the checking side: a comparison the decode cannot read is
/// refused, at every level of the expression — the option array has to hold
/// exactly one option, and every value of a magnitude comparison has to name a
/// magnitude.
#[tokio::test]
async fn a_comparison_the_decode_cannot_read_is_refused_at_every_level() {
    let (router, _engine) = harness();

    // Rows differ in what the decode cannot read: how many options the array
    // holds (none, two, three — on a text dimension and on the numeric one),
    // and which of the values does not name a magnitude (the only one, the
    // first of several, the last of several, and forms that look numeric).
    let mut rows: Vec<(String, Value)> = Vec::new();
    for key in [SERVICE, USAGE_PERCENTAGE] {
        let values = if key == USAGE_PERCENTAGE {
            vec!["50".to_string()]
        } else {
            vec!["AWSLambda".to_string()]
        };
        for options in [
            vec![],
            vec![EQUALS, EQUALS],
            vec![EQUALS, GREATER_THAN_OR_EQUAL],
            vec![EQUALS, GREATER_THAN_OR_EQUAL, "CONTAINS"],
        ] {
            rows.push((
                format!("{key} with {} match options", options.len()),
                comparison(key, &options, &values),
            ));
        }
    }
    for values in [
        vec!["half"],
        vec![" "],
        vec!["."],
        vec!["1,5"],
        vec!["0x32"],
        vec!["50 50"],
        vec!["fifty", "50"],
        vec!["50", "fifty"],
        vec!["0", "25", "nearly all"],
    ] {
        let owned: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
        for value in &owned {
            assert!(
                (1..=MAX_VALUE_LENGTH).contains(&value.len()),
                "case {value:?}: the probe must be a value the model admits, got {} characters",
                value.len()
            );
        }
        rows.push((
            format!("{USAGE_PERCENTAGE} compared against {values:?}"),
            comparison(USAGE_PERCENTAGE, &[EQUALS], &owned),
        ));
    }

    let readable = comparison(SERVICE, &[EQUALS], &["AWSLambda".to_string()]);
    for (case, filter) in rows {
        refuses(&router, &case, &filter).await;

        // The same comparison one level down: the decode is the same decode
        // wherever the comparison sits, so each nesting is refused too.
        for (place, nested) in [
            (
                "inside And",
                json!({"And": [readable.clone(), filter.clone()]}),
            ),
            ("inside Or", json!({"Or": [filter.clone()]})),
            ("inside Not", json!({"Not": filter.clone()})),
            (
                "inside Not of Or",
                json!({"Not": {"Or": [filter.clone()]}}),
            ),
        ] {
            refuses(&router, &format!("{case} {place}"), &nested).await;
        }
    }
}

/// Spellings the float syntax reads but that name no magnitude: the non-finite
/// words `nan`, `inf` and `infinity`, in any case and with an optional sign
/// (`f64`'s `FromStr` grammar), and the exponents past the largest magnitude a
/// double holds (about `1.8e308`), which read as infinity rather than as the
/// number written. Each row also stays inside the modelled `Value` bounds —
/// 1..20 characters, and a pattern that admits letters, the space, `-` and `.`
/// but no leading `+` (`smithy_query(query="shape",shape="Value")`) — so each
/// is a value the service accepts and then has to read.
fn spellings_naming_no_magnitude() -> Vec<String> {
    let rows: Vec<String> = [
        "NaN",
        "nan",
        "NAN",
        "naN",
        "-NaN",
        "-nan",
        " NaN ",
        "inf",
        "Inf",
        "INF",
        "-inf",
        "infinity",
        "Infinity",
        "INFINITY",
        "-infinity",
        " -inf ",
        "1e400",
        "1E400",
        "-1e400",
        "1e309",
    ]
    .iter()
    .map(|spelling| (*spelling).to_string())
    .collect();
    for row in &rows {
        assert!(
            (1..=MAX_VALUE_LENGTH).contains(&row.len()),
            "case {row:?}: the probe must be a value the model admits, got {} characters",
            row.len()
        );
        let read = row.trim().parse::<f64>().unwrap_or_else(|error| {
            panic!("case {row:?}: the probe must be one the float syntax reads at all: {error}")
        });
        assert!(
            !read.is_finite(),
            "case {row:?}: the probe must name no finite magnitude, got {read}"
        );
    }
    rows
}

/// RULE, from the checking side, over the values the float syntax reads yet
/// that name no magnitude: a comparison on the numeric dimension is refused
/// unless every one of `Values` names a magnitude, i.e. one finite number, so a
/// non-finite spelling is refused exactly as `"half"` is — never accepted and
/// then answered with a page whose contents the spelling alone decides (empty
/// under either option, or every record under `GREATER_THAN_OR_EQUAL`).
#[tokio::test]
async fn a_value_naming_no_finite_magnitude_is_refused_like_any_unreadable_value() {
    let (router, _engine) = harness();
    let records = all_records(&router).await;
    assert!(
        !records.is_empty(),
        "case setup: the account must hold usage records, so an accepted comparison would have \
         rows to select"
    );

    let readable = comparison(SERVICE, &[EQUALS], &["AWSLambda".to_string()]);
    for spelling in spellings_naming_no_magnitude() {
        for option in [EQUALS, GREATER_THAN_OR_EQUAL] {
            let case = format!("{USAGE_PERCENTAGE} {option} {spelling:?}");
            let filter = comparison(
                USAGE_PERCENTAGE,
                &[option],
                std::slice::from_ref(&spelling),
            );
            refuses(&router, &case, &filter).await;

            // Beside values that DO name magnitudes, in each position: one
            // value the decode cannot read makes the whole comparison
            // unevaluable, wherever in the array it sits.
            for beside in [
                vec![spelling.clone(), "50".to_string()],
                vec!["50".to_string(), spelling.clone()],
                vec!["0".to_string(), spelling.clone(), "100".to_string()],
            ] {
                refuses(
                    &router,
                    &format!("{case} beside {beside:?}"),
                    &comparison(USAGE_PERCENTAGE, &[option], &beside),
                )
                .await;
            }

            // The same comparison nested: the decode is the same decode
            // wherever the comparison sits, including under a negation, where
            // an accepted non-finite value would otherwise select every record.
            for (place, nested) in [
                (
                    "inside And",
                    json!({"And": [readable.clone(), filter.clone()]}),
                ),
                ("inside Or", json!({"Or": [filter.clone()]})),
                ("inside Not", json!({"Not": filter.clone()})),
            ] {
                refuses(&router, &format!("{case} {place}"), &nested).await;
            }
        }
    }
}

/// RULE, at the boundary of the refusal above: a value that names a FINITE
/// magnitude is still read and still selects by comparison, however extreme the
/// magnitude is — so the refusal is the rule's own edge (the largest and
/// smallest magnitudes a double holds, and an exponent that underflows to zero)
/// and not a refusal of large numbers.
#[tokio::test]
async fn a_finite_magnitude_is_still_read_however_extreme() {
    let (router, _engine) = harness();
    let records = all_records(&router).await;

    // Rows at the edge of the double range, each the finite neighbour of a row
    // the refusal above covers: the largest and smallest magnitudes that fit in
    // 20 characters, an exponent small enough to underflow to zero, and a
    // plain magnitude for contrast.
    for spelling in ["1e308", "-1e308", "1e-400", "0", "50"] {
        let magnitude = spelling
            .trim()
            .parse::<f64>()
            .expect("the probe names a number");
        assert!(
            magnitude.is_finite(),
            "case {spelling:?}: the probe must name a finite magnitude, got {magnitude}"
        );
        for option in [EQUALS, GREATER_THAN_OR_EQUAL] {
            let expected = expected_for_magnitude(&records, option, magnitude);
            let filter = comparison(USAGE_PERCENTAGE, &[option], &[spelling.to_string()]);
            let got = selected(&router, &filter).await;
            assert_eq!(
                got, expected,
                "case {USAGE_PERCENTAGE} {option} {spelling:?}: expected {expected:?}, got {got:?}"
            );
        }
    }
}

/// RULE, at its edge: reading a value as a magnitude is what ignores the
/// whitespace around it, so a text dimension compares the value exactly as
/// written — the padding that makes no difference to a magnitude makes all the
/// difference to text.
#[tokio::test]
async fn whitespace_is_ignored_only_where_a_value_names_a_magnitude() {
    let (router, _engine) = harness();
    let records = all_records(&router).await;
    let services: BTreeSet<String> = records.iter().map(|record| text(record, "service")).collect();
    let service = services
        .first()
        .expect("the account holds at least one usage record")
        .clone();

    let exact = comparison(SERVICE, &[EQUALS], std::slice::from_ref(&service));
    let got = selected(&router, &exact).await;
    assert!(
        !got.is_empty(),
        "case {service:?} exactly: the probe must select the records of that service, got {got:?}"
    );

    for padded in [
        format!(" {service}"),
        format!("{service} "),
        format!(" {service} "),
    ] {
        assert!(
            padded.len() <= MAX_VALUE_LENGTH,
            "case {padded:?}: the probe must be a value the model admits, got {} characters",
            padded.len()
        );
        let filter = comparison(SERVICE, &[EQUALS], std::slice::from_ref(&padded));
        let got = selected(&router, &filter).await;
        assert!(
            got.is_empty(),
            "case {padded:?}: a text dimension compares the value as written, so no record \
             matches, got {got:?}"
        );
    }
}

/// The first `count` characters of `value`, its last `count`, and `count` of
/// its characters from the second one on — a whole value, a prefix, a suffix
/// and an inner run, each cut from a value the service itself reported.
fn prefix(value: &str, count: usize) -> String {
    value.chars().take(count).collect()
}

/// See [`prefix`].
fn suffix(value: &str, count: usize) -> String {
    let kept = value.chars().count().saturating_sub(count);
    value.chars().skip(kept).collect()
}

/// See [`prefix`].
fn inner(value: &str, count: usize) -> String {
    value.chars().skip(1).take(count).collect()
}

/// RULE: which match option compares how — and what "equal" means for the one
/// dimension whose value is a magnitude — is ONE statement of the crate's
/// (`crate::state::DimensionValue::matches`, over the value
/// `crate::state::dimension_probe` reads for each of `Values`), and
/// `GetFreeTierUsage` selects by exactly that statement, whichever half of the
/// comparison a dimension falls on.
///
/// The rows differ along what the statement generalises over: the kind of value
/// the dimension takes (text and magnitude), the option (every one the model
/// declares, each on a dimension it applies to), the form of the probe (the
/// whole value, a prefix, a suffix, an inner run, a value nothing holds, and a
/// magnitude spelled plainly, padded and in scientific form) and how many values
/// one comparison carries. Both sides of each row are the crate's: the
/// expectation asks `crate::free_tier::expected_for_dimension`, which evaluates
/// that one statement, and the selection is what the operation answers over the
/// wire — so a row pins the handler against the rule it evaluates rather than
/// against a copy of it. A padded magnitude is among the rows because reading a
/// value as a magnitude ignores the whitespace around it wherever that reading
/// happens.
#[tokio::test]
async fn every_match_option_selects_by_the_one_comparison_the_crate_states() {
    let (router, _engine) = harness();
    let records = all_records(&router).await;
    assert!(
        records.len() > 1,
        "case setup: the account must hold several usage records for a comparison to narrow, \
         got {}",
        records.len()
    );

    let first = &records[0];
    let service = text(first, "service");
    let region = text(first, "region");
    let other_region = records
        .iter()
        .map(|record| text(record, "region"))
        .find(|candidate| *candidate != region)
        .unwrap_or_else(|| region.clone());
    let magnitude = percentage(first);
    let plain = format!("{magnitude}");
    let scientific = format!("{magnitude:e}");

    // (the case, the dimension, the option, the values compared against)
    let rows: Vec<(&str, &str, &str, Vec<String>)> = vec![
        ("the whole text value", SERVICE, EQUALS, vec![service.clone()]),
        (
            "a prefix of a text value",
            SERVICE,
            MATCH_STARTS_WITH,
            vec![prefix(&service, 3)],
        ),
        (
            "a suffix of a text value",
            SERVICE,
            MATCH_ENDS_WITH,
            vec![suffix(&service, 3)],
        ),
        (
            "an inner run of a text value",
            SERVICE,
            MATCH_CONTAINS,
            vec![inner(&service, 3)],
        ),
        (
            "a text value nothing holds",
            SERVICE,
            EQUALS,
            vec!["NoSuchService".to_string()],
        ),
        (
            "a padded text value",
            SERVICE,
            EQUALS,
            vec![format!(" {service}")],
        ),
        (
            "two text values at once",
            REGION,
            EQUALS,
            vec![region.clone(), other_region.clone()],
        ),
        (
            "a magnitude every record reaches",
            USAGE_PERCENTAGE,
            GREATER_THAN_OR_EQUAL,
            vec!["0".to_string()],
        ),
        (
            "the same magnitude padded",
            USAGE_PERCENTAGE,
            GREATER_THAN_OR_EQUAL,
            vec![" 0 ".to_string()],
        ),
        (
            "a magnitude no record reaches",
            USAGE_PERCENTAGE,
            GREATER_THAN_OR_EQUAL,
            vec!["1e9".to_string()],
        ),
        (
            "a record's own percentage",
            USAGE_PERCENTAGE,
            EQUALS,
            vec![plain.clone()],
        ),
        (
            "that percentage padded",
            USAGE_PERCENTAGE,
            EQUALS,
            vec![format!(" {plain} ")],
        ),
        (
            "that percentage in scientific form",
            USAGE_PERCENTAGE,
            EQUALS,
            vec![scientific.clone()],
        ),
        (
            "a percentage beside one nothing holds",
            USAGE_PERCENTAGE,
            EQUALS,
            vec![plain.clone(), "-1".to_string()],
        ),
    ];

    let mut options: BTreeSet<&str> = BTreeSet::new();
    let mut selecting = 0_usize;
    let mut empty = 0_usize;
    for (case, key, option, values) in rows {
        // Every probe stays inside the modelled bounds of one `Value`
        // (`crate::free_tier::admitted_value`), so each row is a value the
        // service accepts and then has to compare.
        for value in &values {
            assert!(
                admitted_value(value),
                "case {case:?}: the probe must be a value the model admits, got {value:?}"
            );
        }
        let probes: Vec<&str> = values.iter().map(String::as_str).collect();
        let expected = expected_for_dimension(&records, key, option, &probes);
        let got = selected(&router, &comparison(key, &[option], &values)).await;
        assert_eq!(
            got, expected,
            "case {case:?} ({key} {option} {values:?}): expected {expected:?}, got {got:?}"
        );

        options.insert(option);
        if got.is_empty() {
            empty += 1;
        } else {
            selecting += 1;
        }
    }

    // The rows span the class the statement generalises over: every modelled
    // `MatchOption` (`shared_types::MATCH_OPTION_VALUES`), and both outcomes a
    // comparison can have, so no row agrees only by selecting nothing.
    let declared: BTreeSet<&str> = MATCH_OPTION_VALUES.iter().copied().collect();
    assert_eq!(
        options, declared,
        "case setup: the rows must compare under every modelled MatchOption, got {options:?} of \
         {declared:?}"
    );
    assert!(
        selecting > 0 && empty > 0,
        "case setup: the rows must cover both outcomes, got {selecting} selecting and {empty} \
         selecting nothing"
    );
}
