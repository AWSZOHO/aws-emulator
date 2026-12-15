// SPDX-License-Identifier: CC0-1.0

//! What a read of this control plane reports for a record whose stored instant is CHOSEN,
//! rather than whatever the host clock happened to hand the create.
//!
//! The suite `date_time_width_and_managed_summaries.rs` asserts the WIDTH of the instants a
//! create stamps, which a host clock supplies with a sub-millisecond tail of its own; it
//! therefore cannot tell a projection that truncates every instant to its milliseconds from
//! one that merely drops the tail this particular clock produced. These cases put the
//! instant into the store first, so each row names the hard part of the rendering outright.
//!
//! The rules under test, each asserted over a TABLE of stored records rather than one row:
//!
//! 1. A timestamp member of this service reports the STORED instant truncated to its
//!    milliseconds and rendered with exactly three fractional-second digits —
//!    `YYYY-MM-DDTHH:MM:SS.sssZ` — so an instant on the second closes `.000Z`, a finer one
//!    loses its sub-millisecond tail instead of being rounded up, and a millisecond ending
//!    in zeros keeps them. Every timestamp member of this model targets
//!    `com.amazonaws.vpclattice#Timestamp`, which carries `@timestampFormat("date-time")`
//!    and whose member docs read "…in ISO-8601 format"
//!    (`smithy_query(query="shape",shape="Timestamp")`); RFC 3339 leaves the fractional
//!    component's width to the writer, so the width is this service's own and holds for
//!    every member and every read that reports one — the single-resource reads and the
//!    summaries a listing carries.
//! 2. A listed service-network summary reports `managed` from the stored record, so a
//!    network the store holds as service-managed lists `true` and one the store holds as
//!    the account's own lists `false` — the member is projected, not a constant.
//!
//! Each row also gives `createdAt` and `lastUpdatedAt` DIFFERENT instants, so a member
//! reporting its sibling's field fails the row.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_vpclattice_mercurycontrolplane::state;

use crate::vpclattice_service_slice::{as_label, Lattice, REGION};

/// The whole second every stored instant here is built on: 2024-01-01T00:00:00Z, as seconds
/// since the Unix epoch. The date is arbitrary; naming it as a whole second keeps every
/// expectation below a plain string rather than anything a formatter produced.
const BASE_SECOND: u64 = 1_704_067_200;
/// The text of [`BASE_SECOND`], without a fractional component or the zone.
const BASE_SECOND_TEXT: &str = "2024-01-01T00:00:00";
/// How far past [`BASE_SECOND`] the `lastUpdatedAt` of every row sits: one hour, so the two
/// members can never be confused for one another.
const UPDATE_OFFSET_SECONDS: u64 = 3_600;
/// The text of [`BASE_SECOND`] plus [`UPDATE_OFFSET_SECONDS`].
const UPDATE_SECOND_TEXT: &str = "2024-01-01T01:00:00";

/// One stored record's instants: the sub-second part of each, and the three fractional
/// digits the read must report for it.
struct Row {
    case: &'static str,
    /// The nanoseconds past [`BASE_SECOND`] the record's `createdAt` holds.
    created_nanos: u32,
    /// The three digits `createdAt` must be reported with.
    created_millis: &'static str,
    /// The nanoseconds past the update second the record's `lastUpdatedAt` holds.
    updated_nanos: u32,
    /// The three digits `lastUpdatedAt` must be reported with.
    updated_millis: &'static str,
    /// What the store holds for `ServiceNetwork::managed`, which rule 2 reads back.
    managed: bool,
}

/// The rows: the sub-second parts a rendering at millisecond precision has to decide
/// between — none at all, a tail finer than a millisecond, the last nanosecond of the
/// second, and milliseconds whose digits include zeros.
const ROWS: &[Row] = &[
    Row {
        case: "an instant on the second",
        created_nanos: 0,
        created_millis: "000",
        updated_nanos: 0,
        updated_millis: "000",
        managed: false,
    },
    Row {
        case: "a tail finer than a millisecond",
        created_nanos: 1,
        created_millis: "000",
        updated_nanos: 999_999,
        updated_millis: "000",
        managed: true,
    },
    Row {
        case: "a microsecond tail past a millisecond",
        created_nanos: 123_456_789,
        created_millis: "123",
        updated_nanos: 1_000,
        updated_millis: "000",
        managed: false,
    },
    Row {
        case: "the last nanosecond of the second",
        created_nanos: 999_999_999,
        created_millis: "999",
        updated_nanos: 500_000_000,
        updated_millis: "500",
        managed: true,
    },
    Row {
        case: "milliseconds carrying zeros",
        created_nanos: 100_000_000,
        created_millis: "100",
        updated_nanos: 7_000_000,
        updated_millis: "007",
        managed: false,
    },
];

impl Row {
    /// The instant this row's record is stored with for `createdAt`.
    fn created_at(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::new(BASE_SECOND, self.created_nanos)
    }

    /// The instant this row's record is stored with for `lastUpdatedAt`.
    fn last_updated_at(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH
            + Duration::new(BASE_SECOND + UPDATE_OFFSET_SECONDS, self.updated_nanos)
    }

    /// The text `createdAt` must be reported as.
    fn created_text(&self) -> String {
        format!("{BASE_SECOND_TEXT}.{}Z", self.created_millis)
    }

    /// The text `lastUpdatedAt` must be reported as.
    fn updated_text(&self) -> String {
        format!("{UPDATE_SECOND_TEXT}.{}Z", self.updated_millis)
    }
}

/// Assert that `member` of `object` is reported as `expected`.
fn assert_reported(
    case: &str,
    read: &str,
    member: &str,
    expected: &str,
    object: &serde_json::Value,
) {
    let actual = object[member].as_str();
    assert_eq!(
        actual,
        Some(expected),
        "case {case:?} on {read}: expected {member} as {expected:?}, got {actual:?} in {object}"
    );
}

/// Rules 1 and 2 over the service-network reads: a record per row goes into the store, and
/// `GetServiceNetwork` (by the bare id and by the ARN) and `ListServiceNetworks` each report
/// that record's instants at millisecond width and the listing reports its stored `managed`.
#[tokio::test]
async fn service_network_reads_report_a_stored_instant_at_millisecond_width() {
    let (lattice, engine) = Lattice::with_engine();
    let store =
        state::service_state(&*engine).expect("the shared engine holds this service's store");

    // (row, id, arn) — seeded the way `CreateServiceNetwork` persists a network, with the
    // instants and the `managed` flag this row names instead of the ones a create stamps.
    let mut seeded: Vec<(&Row, String, String)> = Vec::new();
    {
        let mut held = store.lock();
        for row in ROWS {
            let id = state::mint_id(state::PREFIX_SERVICE_NETWORK);
            let arn = state::arn_for(REGION, state::KIND_SERVICE_NETWORK, &id);
            let sequence = held.next_sequence();
            let name = format!("width-{sequence}");
            held.name_index.insert(
                state::name_key(state::KIND_SERVICE_NETWORK, &name),
                id.clone(),
            );
            held.service_networks.insert(
                id.clone(),
                state::ServiceNetwork {
                    id: id.clone(),
                    arn: arn.clone(),
                    name,
                    auth_type: "NONE".to_string(),
                    sharing_enabled: state::DEFAULT_SHARING_ENABLED,
                    tags: HashMap::new(),
                    created_at: row.created_at(),
                    last_updated_at: row.last_updated_at(),
                    managed: row.managed,
                    sequence,
                },
            );
            seeded.push((row, id, arn));
        }
    }

    for (row, id, arn) in &seeded {
        for (read, identifier) in [("the bare id", id.clone()), ("the ARN", as_label(arn))] {
            let answer = lattice.get_service_network(&identifier).await;
            assert_eq!(
                answer.status,
                200,
                "case {:?} on {read}: expected 200, got {} / {}",
                row.case,
                answer.status,
                answer.body
            );
            assert_reported(row.case, read, "createdAt", &row.created_text(), &answer.body);
            assert_reported(
                row.case,
                read,
                "lastUpdatedAt",
                &row.updated_text(),
                &answer.body,
            );
        }
    }

    let listed = lattice.call("GET", "/servicenetworks", None).await;
    assert_eq!(
        listed.status, 200,
        "ListServiceNetworks expected 200, got {} / {}",
        listed.status, listed.body
    );
    let items = listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("the required member items is missing from {}", listed.body));
    for (row, id, _) in &seeded {
        let item = items
            .iter()
            .find(|item| item["id"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the seeded network {id} must be listed, got {}",
                    row.case, listed.body
                )
            });
        assert_reported(
            row.case,
            "the listed summary",
            "createdAt",
            &row.created_text(),
            item,
        );
        assert_reported(
            row.case,
            "the listed summary",
            "lastUpdatedAt",
            &row.updated_text(),
            item,
        );
        assert_eq!(
            item["managed"].as_bool(),
            Some(row.managed),
            "case {:?}: the summary must report the stored managed flag {}, got {item}",
            row.case,
            row.managed
        );
    }
}

/// Rule 1 beyond the service-network slice: the same width holds for another resource's
/// reads, which is what makes it the SERVICE's rendering rather than one handler's. A
/// service record carrying the same chosen instants is read back through `GetService` and
/// `ListServices`.
#[tokio::test]
async fn a_service_read_reports_a_stored_instant_at_the_same_width() {
    let (lattice, engine) = Lattice::with_engine();
    let store =
        state::service_state(&*engine).expect("the shared engine holds this service's store");

    let mut seeded: Vec<(&Row, String)> = Vec::new();
    {
        let mut held = store.lock();
        for row in ROWS {
            let id = state::mint_id(state::PREFIX_SERVICE);
            let sequence = held.next_sequence();
            let name = format!("width-svc-{sequence}");
            held.name_index
                .insert(state::name_key(state::KIND_SERVICE, &name), id.clone());
            held.services.insert(
                id.clone(),
                state::LatticeService {
                    arn: state::arn_for(REGION, state::KIND_SERVICE, &id),
                    id: id.clone(),
                    name,
                    custom_domain_name: None,
                    certificate_arn: None,
                    auth_type: "NONE".to_string(),
                    idle_timeout_seconds: state::DEFAULT_IDLE_TIMEOUT_SECONDS,
                    max_request_duration_seconds: state::DEFAULT_MAX_REQUEST_DURATION_SECONDS,
                    dns_hosted_zone_id: state::mint_hosted_zone_id(),
                    tags: HashMap::new(),
                    created_at: row.created_at(),
                    last_updated_at: row.last_updated_at(),
                    // Stored as already due its terminal status: this suite is about the
                    // instants a read reports, not about the transition.
                    active_at: row.created_at(),
                    sequence,
                },
            );
            seeded.push((row, id));
        }
    }

    for (row, id) in &seeded {
        let answer = lattice.get_service(id).await;
        assert_eq!(
            answer.status,
            200,
            "case {:?}: expected 200, got {} / {}",
            row.case,
            answer.status,
            answer.body
        );
        assert_reported(
            row.case,
            "GetService",
            "createdAt",
            &row.created_text(),
            &answer.body,
        );
        assert_reported(
            row.case,
            "GetService",
            "lastUpdatedAt",
            &row.updated_text(),
            &answer.body,
        );
    }

    let listed = lattice.call("GET", "/services", None).await;
    assert_eq!(
        listed.status, 200,
        "ListServices expected 200, got {} / {}",
        listed.status, listed.body
    );
    let items = listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("the required member items is missing from {}", listed.body));
    for (row, id) in &seeded {
        let item = items
            .iter()
            .find(|item| item["id"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the seeded service {id} must be listed, got {}",
                    row.case, listed.body
                )
            });
        assert_reported(
            row.case,
            "the listed summary",
            "createdAt",
            &row.created_text(),
            item,
        );
        assert_reported(
            row.case,
            "the listed summary",
            "lastUpdatedAt",
            &row.updated_text(),
            item,
        );
    }
}
