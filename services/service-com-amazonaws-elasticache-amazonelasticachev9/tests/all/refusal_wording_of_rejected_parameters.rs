// SPDX-License-Identifier: CC0-1.0

//! The SENTENCES this service refuses a parameter it cannot take with — the half of a
//! refusal a client reads, beside the status and the `awsQuery` code it branches on.
//!
//! The rules under test, each over a SET of requests rather than one recorded one:
//!
//! 1. DURATION — a `Duration` filter value outside the set the reserved-node describes accept
//!    is refused HTTP 400 `InvalidParameterValue`, stating the parameter, the value it was
//!    given and the WHOLE accepted set — every spelling of every term — so a caller repairing
//!    its request from the sentence writes a value the service takes. Every spelling the
//!    sentence lists is then shown to select that term's offerings.
//! 2. TOO MANY FILTER VALUES — a status filter holding more values than its modelled
//!    `@length` maximum is refused as the bad parameter value it is, with the service's count
//!    sentence, and that refusal is answered BEFORE any refusal of a value inside the list:
//!    how many values a request sent does not depend on what any of them holds.
//! 3. PARAMETERS NOT SERVED TOGETHER — `DescribeServiceUpdates` serves `ServiceUpdateName` and
//!    `ServiceUpdateStatus` separately, so a request carrying both is refused as the
//!    incompatible pair it is — `InvalidParameterCombination` — ahead of anything about the
//!    values either one holds.
//! 4. SERVERLESS PLACEMENT SIZE — a `CreateServerlessCache` that names its own subnets must
//!    name as many as the service places a cache in, and a list of another size is refused for
//!    its SIZE, with the cardinality rule, before any identifier in it is read.
//! 5. A UNIT OUTSIDE ITS ENUM — a `CacheUsageLimits` data-storage unit outside the one unit
//!    this API measures storage in is refused as the bad parameter value it is, in the
//!    service's own prose rather than the framework's constraint report under a validation
//!    code no operation of this service models.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts,
//! and the subnets a row names are Amazon EC2's own — asked of the owner of subnets rather
//! than written down here. The expected sentences ARE written out: a test that built them
//! from the same constant the service reads would pass whatever that constant said.

use crate::harness::{assert_refusal, params, Emulator};

/// The awsQuery code ElastiCache names a parameter value it cannot take with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The awsQuery code it names an incompatible set of parameters with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// Every value `Duration` accepts, in the order the refusal lists them: each term in seconds,
/// in the two year spellings, and as a bare year count.
const ACCEPTED_DURATIONS: &str = "31536000, 1y, p1y, 1, 94608000, 3y, p3y, 3";

/// How this service words a `Duration` outside that set: two sentences of fixed text — the
/// second space after the first full stop included — around the value the request sent.
fn invalid_duration(value: &str) -> String {
    format!(
        "The parameter Duration has an invalid value: {value}.  Please use one of the following \
         values: {ACCEPTED_DURATIONS}"
    )
}

/// The two operations that publish the `Duration` filter: the offerings describe and the
/// describe of the reservations bought from them. The sentence belongs to the MEMBER, so both
/// answer it.
const DURATION_FILTERS: [&str; 2] = [
    "DescribeReservedCacheNodesOfferings",
    "DescribeReservedCacheNodes",
];

/// One accepted `Duration` spelling and the term in seconds it selects.
///
/// The spellings are the ones the refusal publishes ([`ACCEPTED_DURATIONS`]), which the
/// member's own documentation underwrites — "Duration filter value, specified in years or
/// seconds. Valid Values: 1 | 3 | 31536000 | 94608000"
/// (`smithy_query(query="doc", shape="DescribeReservedCacheNodesOfferingsMessage",
/// member="Duration")`) — plus one capitalisation of each lettered form, because a documented
/// value is not a different value for being written in another case.
const ACCEPTED_DURATION_FORMS: &[(&str, &str)] = &[
    ("31536000", "31536000"),
    ("1y", "31536000"),
    ("1Y", "31536000"),
    ("p1y", "31536000"),
    ("P1Y", "31536000"),
    ("1", "31536000"),
    ("94608000", "94608000"),
    ("3y", "94608000"),
    ("p3y", "94608000"),
    ("P3Y", "94608000"),
    ("3", "94608000"),
];

#[tokio::test]
async fn a_duration_outside_the_accepted_set_is_refused_with_that_whole_set() {
    let emulator = Emulator::new();

    // The axis: HOW the value misses the set — a year count no term is sold in, a second
    // count beside one that is, a term's seconds off by one, a year form of a term that does
    // not exist, a spelling the service does not take, prose, and nothing at all.
    let rejected = [
        ("a year count no term is sold in", "2"),
        ("a term of zero", "0"),
        ("one second past a term", "31536001"),
        ("one second short of a term", "94607999"),
        ("a year form of a term nobody sells", "2y"),
        ("a period form of a term nobody sells", "p2y"),
        ("a year form the service does not take", "1year"),
        ("a period form the service does not take", "p1years"),
        ("a term written in prose", "one year"),
        ("a negative term", "-1"),
        ("nothing at all", ""),
    ];

    for action in DURATION_FILTERS {
        for (misses, value) in rejected {
            let refused = emulator.call(action, &params(&[("Duration", value)])).await;
            assert_refusal(
                &format!("{action} with {misses}"),
                &refused,
                400,
                INVALID_PARAMETER_VALUE,
                &invalid_duration(value),
            );
        }
    }
}

#[tokio::test]
async fn every_duration_spelling_the_refusal_lists_selects_that_term() {
    let emulator = Emulator::new();

    for (sent, seconds) in ACCEPTED_DURATION_FORMS {
        for action in DURATION_FILTERS {
            let case = format!("{action} with Duration {sent}");
            let served = emulator.call(action, &params(&[("Duration", sent)])).await;
            assert_eq!(
                served.status, 200,
                "case {case}: a value the refusal lists as accepted must be served, got {} {}",
                served.status, served.body
            );
            // The offerings describe publishes a catalog, so the filter is shown to select the
            // term: every record it reports carries that term in seconds. The reservations
            // describe reports what this account bought, which is nothing here, so its answer
            // is the acceptance itself.
            let reported: Vec<&str> = served.all("Duration");
            assert!(
                reported.iter().all(|term| term == seconds),
                "case {case}: every record selected must carry the term {seconds}, got \
                 {reported:?}"
            );
            if action == DURATION_FILTERS[0] {
                assert!(
                    !reported.is_empty(),
                    "case {case}: the published catalog must hold offerings of that term, got {}",
                    served.body
                );
            }
        }
    }
}

/// How ElastiCache words a status filter holding more values than the model allows: the count
/// rule, naming neither the bound nor any status the request sent.
const TOO_MANY_SERVICE_UPDATE_STATUSES: &str = "Too many values provided for service update status.";
/// The same sentence at the sibling status filter of `DescribeUpdateActions`, INFERRED from the
/// one above rather than recorded — the two status filters are one pair and the service words
/// them alike — exactly as that filter's own enum sentence is. A recording of this member's
/// refusal corrects this row and the service's together.
const TOO_MANY_UPDATE_ACTION_STATUSES: &str = "Too many values provided for update action status.";

/// The form pairs carrying `values` in the list member `member`.
fn list_filter(member: &str, values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            (
                format!("{member}.member.{}", index + 1),
                (*value).to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn more_status_filters_than_the_model_allows_are_refused_for_the_count() {
    let emulator = Emulator::new();

    // `ServiceUpdateStatusList` is `@length(min: 0, max: 3)` over `available | cancelled |
    // expired` (`smithy_query(query="shape",
    // shape="ServiceUpdateStatusList,ServiceUpdateStatus")`). The axis: how far past the
    // maximum the list is, whether its values repeat, and whether one of them is outside the
    // enum — and where in the list that one sits, because the fault is the COUNT and not the
    // value.
    let over_the_bound: &[(&str, &[&str])] = &[
        (
            "one past the maximum, every value inside the enum",
            &["available", "cancelled", "expired", "available"],
        ),
        (
            "one past the maximum, the same value four times",
            &["available", "available", "available", "available"],
        ),
        (
            "twice the maximum",
            &[
                "available",
                "cancelled",
                "expired",
                "available",
                "cancelled",
                "expired",
            ],
        ),
        (
            "one past the maximum with a value outside the enum FIRST",
            &["notarealstatus", "available", "cancelled", "expired"],
        ),
        (
            "one past the maximum with a value outside the enum LAST",
            &["available", "cancelled", "expired", "notarealstatus"],
        ),
        (
            "one past the maximum with nothing at all in the last position",
            &["available", "cancelled", "expired", ""],
        ),
    ];
    for (case, statuses) in over_the_bound {
        let refused = emulator
            .call(
                "DescribeServiceUpdates",
                &list_filter("ServiceUpdateStatus", statuses),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            INVALID_PARAMETER_VALUE,
            TOO_MANY_SERVICE_UPDATE_STATUSES,
        );
    }

    // At the maximum and under it the filter is served, so the rule above is about the count
    // rather than about filtering on statuses at all.
    let within: &[(&str, &[&str])] = &[
        ("no status filter at all", &[]),
        ("one status", &["available"]),
        ("two statuses", &["available", "expired"]),
        (
            "the maximum the model allows",
            &["available", "cancelled", "expired"],
        ),
    ];
    for (case, statuses) in within {
        let served = emulator
            .call(
                "DescribeServiceUpdates",
                &list_filter("ServiceUpdateStatus", statuses),
            )
            .await;
        assert_eq!(
            served.status, 200,
            "case {case}: a filter within the modelled maximum must be served, got {} {}",
            served.status, served.body
        );
    }

    // And a value outside the enum within the bound is still judged as the value it is: the
    // count refusal replaces the per-value one only where the count is the fault.
    let value_fault = emulator
        .call(
            "DescribeServiceUpdates",
            &list_filter("ServiceUpdateStatus", &["available", "notarealstatus"]),
        )
        .await;
    assert_refusal(
        "a value outside the enum within the modelled maximum",
        &value_fault,
        400,
        INVALID_PARAMETER_VALUE,
        "The input service update status notarealstatus is not valid.",
    );
}

#[tokio::test]
async fn the_sibling_status_filter_answers_the_same_count_rule() {
    let emulator = Emulator::new();

    // `UpdateActionStatusList` is `@length(min: 0, max: 9)`
    // (`smithy_query(query="shape", shape="UpdateActionStatusList")`), and the filter is only
    // served together with the update it narrows — so every row names one.
    let nine = [
        "not-applied",
        "waiting-to-start",
        "in-progress",
        "stopping",
        "stopped",
        "complete",
        "scheduling",
        "scheduled",
        "not-applicable",
    ];
    let mut ten: Vec<&str> = nine.to_vec();
    ten.push("not-applied");

    let mut over = params(&[("ServiceUpdateName", "an-update-this-row-does-not-read")]);
    over.extend(list_filter("UpdateActionStatus", &ten));
    let refused = emulator.call("DescribeUpdateActions", &over).await;
    assert_refusal(
        "one past the maximum of the update action status filter",
        &refused,
        400,
        INVALID_PARAMETER_VALUE,
        TOO_MANY_UPDATE_ACTION_STATUSES,
    );

    let mut at_the_bound = params(&[("ServiceUpdateName", "an-update-this-row-does-not-read")]);
    at_the_bound.extend(list_filter("UpdateActionStatus", &nine));
    let served = emulator.call("DescribeUpdateActions", &at_the_bound).await;
    assert_eq!(
        served.status, 200,
        "case the maximum the model allows: must be served, got {} {}",
        served.status, served.body
    );
}

#[tokio::test]
async fn the_service_update_name_and_the_status_filter_are_not_served_together() {
    let emulator = Emulator::new();

    // The pair is refused for being a pair: the axis is what travels with it — statuses inside
    // the enum, outside it, more of them than the model allows, and a name no update carries.
    let rows: &[(&str, &str, &[&str])] = &[
        ("a name and one status", "some-update", &["available"]),
        (
            "a name and the maximum number of statuses",
            "some-update",
            &["available", "cancelled", "expired"],
        ),
        (
            "a name and more statuses than the model allows",
            "some-update",
            &["available", "cancelled", "expired", "available"],
        ),
        (
            "a name and a status outside the enum",
            "some-update",
            &["notarealstatus"],
        ),
    ];
    for (case, name, statuses) in rows {
        let mut pairs = params(&[("ServiceUpdateName", name)]);
        pairs.extend(list_filter("ServiceUpdateStatus", statuses));
        let refused = emulator.call("DescribeServiceUpdates", &pairs).await;
        assert_refusal(
            case,
            &refused,
            400,
            INVALID_PARAMETER_COMBINATION,
            "Service update name and service update status cannot both be provided.",
        );
    }
}

/// How ElastiCache words a serverless placement of the wrong size: the cardinality rule with
/// its bounds, and nothing of the identifiers the request sent.
const SERVERLESS_SUBNET_COUNT: &str = "Serverless Cache should have total subnetIds between 2 and 3.";

#[tokio::test]
async fn a_serverless_placement_of_the_wrong_size_is_refused_for_its_size() {
    let emulator = Emulator::new();
    // The subnets the ACCOUNT has, as EC2 — the owner of subnets — reports them.
    let held: Vec<String> = emulator
        .account_subnets()
        .await
        .into_iter()
        .map(|subnet| subnet.id)
        .collect();
    assert!(
        held.len() >= 3,
        "the account must hold three subnets for these rows, got {held:?}"
    );
    // Subnet-SHAPED identifiers the account holds no subnet for, so a row past the maximum is
    // shown to be refused for its SIZE before any identifier is resolved.
    let unheld = [
        "subnet-0123456789abcdef0".to_string(),
        "subnet-00000000deadbeef".to_string(),
    ];

    // The axis: how many identifiers the request names, and whether they are ids the account
    // holds — neither of which changes the answer below the minimum or above the maximum.
    let refused_rows: Vec<(&str, Vec<String>)> = vec![
        ("one subnet the account holds", vec![held[0].clone()]),
        ("one subnet the account does not hold", vec![unheld[0].clone()]),
        (
            "one past the maximum, every id held",
            vec![
                held[0].clone(),
                held[1].clone(),
                held[2].clone(),
                held[0].clone(),
            ],
        ),
        (
            "one past the maximum, ids the account does not hold",
            vec![
                held[0].clone(),
                held[1].clone(),
                unheld[0].clone(),
                unheld[1].clone(),
            ],
        ),
    ];
    for (index, (case, subnets)) in refused_rows.iter().enumerate() {
        let name = format!("placement-size-{index}");
        let mut pairs = params(&[("ServerlessCacheName", &name), ("Engine", "valkey")]);
        pairs.extend(list_subnets(subnets));
        let refused = emulator.call("CreateServerlessCache", &pairs).await;
        assert_refusal(
            case,
            &refused,
            400,
            INVALID_PARAMETER_VALUE,
            SERVERLESS_SUBNET_COUNT,
        );
        // A refused create materialises nothing: the name it asked for holds no cache.
        let described = emulator
            .call(
                "DescribeServerlessCaches",
                &params(&[("ServerlessCacheName", &name)]),
            )
            .await;
        assert_eq!(
            described.error_code(),
            "ServerlessCacheNotFoundFault",
            "case {case:?}: a refused create must store no cache, got {}",
            described.body
        );
    }

    // Within the span the placement is accepted and the cache is placed in exactly the subnets
    // it named, read back through the describe.
    for (index, count) in [2usize, 3].into_iter().enumerate() {
        let name = format!("placement-accepted-{index}");
        let accepted: Vec<String> = held.iter().take(count).cloned().collect();
        let mut pairs = params(&[("ServerlessCacheName", &name), ("Engine", "valkey")]);
        pairs.extend(list_subnets(&accepted));
        let created = emulator.call("CreateServerlessCache", &pairs).await;
        assert_eq!(
            created.status, 200,
            "case {count} subnets: a placement within the span must be served, got {} {}",
            created.status, created.body
        );
        let described = emulator
            .call(
                "DescribeServerlessCaches",
                &params(&[("ServerlessCacheName", &name)]),
            )
            .await;
        assert_eq!(
            described.all("SubnetId"),
            accepted.iter().map(String::as_str).collect::<Vec<&str>>(),
            "case {count} subnets: the stored cache must hold the subnets it was given, got {}",
            described.body
        );
    }

    // And a request that names NO subnets leaves the placement to the service, which selects
    // its own — so the rule is about a list the request sent, not about the member being sent
    // at all.
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", "placement-selected"),
                ("Engine", "valkey"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case no subnets at all: the service must select the placement, got {} {}",
        created.status, created.body
    );
    let selected = created.all("SubnetId").len();
    assert!(
        (2..=3).contains(&selected),
        "case no subnets at all: the service must place the cache in two or three subnets, got \
         {} in {}",
        selected,
        created.body
    );
}

/// `ids` as the indexed `SubnetIds` form pairs of a `CreateServerlessCache` request.
fn list_subnets(ids: &[String]) -> Vec<(String, String)> {
    ids.iter()
        .enumerate()
        .map(|(index, id)| (format!("SubnetIds.SubnetId.{}", index + 1), id.clone()))
        .collect()
}

#[tokio::test]
async fn a_data_storage_unit_outside_the_enum_is_refused_as_a_bad_parameter_value() {
    let emulator = Emulator::new();

    // `DataStorageUnit` holds `GB` alone (`smithy_query(query="shape",
    // shape="DataStorageUnit")`), and the member is `@required`, so the unit is read while the
    // request is validated. The axis: how the value misses the enum.
    let rows = [
        ("another unit of storage", "TB"),
        ("a smaller unit of storage", "MB"),
        ("the one unit in the wrong case", "gb"),
        ("a word no vocabulary holds", "gigabytes"),
        ("nothing at all", ""),
    ];
    for (misses, unit) in rows {
        let refused = emulator
            .call(
                "CreateServerlessCache",
                &params(&[
                    ("ServerlessCacheName", "storage-unit"),
                    ("Engine", "valkey"),
                    ("CacheUsageLimits.DataStorage.Unit", unit),
                    ("CacheUsageLimits.DataStorage.Maximum", "10"),
                ]),
            )
            .await;
        assert_refusal(
            &format!("a data storage unit that is {misses}"),
            &refused,
            400,
            INVALID_PARAMETER_VALUE,
            "Invalid value for DataStorage unit. Must be GB.",
        );
    }

    // The one unit the enum holds is served, and the limit it measures is reported back.
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", "storage-unit-served"),
                ("Engine", "valkey"),
                ("CacheUsageLimits.DataStorage.Unit", "GB"),
                ("CacheUsageLimits.DataStorage.Maximum", "10"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case the unit the enum holds: must be served, got {} {}",
        created.status, created.body
    );
    assert_eq!(
        created.text("DataStorage/Unit"),
        Some("GB"),
        "case the unit the enum holds: the stored limit must report it, got {}",
        created.body
    );
}
