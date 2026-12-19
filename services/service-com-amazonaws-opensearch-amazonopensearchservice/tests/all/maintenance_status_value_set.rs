// SPDX-License-Identifier: CC0-1.0

//! The value set the `Status` of a maintenance listing is held to, driven over the real wire
//! path: a `restJson1` HTTP request through the multi-service router into the mounted
//! service, so what is asserted is what a client sees.
//!
//! RULE: the value set an enumerated member of this maintenance surface is held to is the set
//! the SERVICE publishes — every value the model declares AND the terminal status this
//! service answers a finished action with — so a client that reads an action's status off
//! `GetDomainMaintenanceStatus` can narrow `ListDomainMaintenances` by exactly that value and
//! is answered the actions carrying it, while a value outside the published set is refused as
//! a malformed request. What that refusal LISTS is the published TYPE's own values, which is
//! what the recorded refusal of this member carries — a narrower set than the one a request
//! may name, and the one difference between this member and the sibling `Action`
//! ([`super::action_type_value_set_order`]), whose recorded clause lists the service's whole
//! set.
//!
//! The rows span what the rule generalises over: every status the service publishes (the five
//! the model declares and the terminal one it does not), near misses of each kind (a value the
//! model does not carry and the service does not answer, a published value in lower case, a
//! near miss of the terminal status, the empty value), and — end to end — the status a started
//! action actually reaches, read off the status API and then used as the filter.
//!
//! The harness is this crate's own ([`super::domain_lifecycle`], [`super::domain_maintenance`],
//! [`super::domain_nodes`]); this suite adds no second copy of it.

use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::MAINTENANCE_STATUS_VALUES;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    MAINTAINABLE_DATA_NODES, MAINTENANCE_STATUS_SUCCESS, NODE_TYPE_DATA,
    PUBLISHED_MAINTENANCE_STATUSES,
};

use super::domain_lifecycle::{error_code, string_member, Emulator};
use super::domain_maintenance::{list, start, status, MAINTENANCE_TYPES};

/// The domain every case here lists the maintenance actions of: enough data nodes for one of
/// them to be taken out of service, which is what makes an action startable at all.
const DOMAIN: &str = "status-value-set";

/// RULE: every status this service publishes is a status a listing may be narrowed by, and a
/// value outside that set is refused as a malformed request with the sentence this service
/// states an enumerated value set with.
#[tokio::test]
async fn the_published_status_set_is_what_a_listing_filter_is_held_to() {
    let emulator = Emulator::new();
    super::domain_maintenance::create(
        &emulator,
        DOMAIN,
        super::domain_maintenance::every_role(MAINTAINABLE_DATA_NODES),
    )
    .await;

    // Every published status is a filter: the request is answered with the listing it
    // narrows, whether or not this domain holds an action in that status.
    for published in PUBLISHED_MAINTENANCE_STATUSES {
        let answer = list(&emulator, DOMAIN, &format!("?status={published}")).await;
        assert_eq!(
            answer.status, 200,
            "case status={published}: a status this service publishes is a filter, got {} with \
             {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.body["DomainMaintenances"].is_array(),
            "case status={published}: expected a listing, got {:?}",
            answer.body
        );
    }

    // (case, the value a request names) — each outside the published set, so each is a
    // malformed request rather than a filter.
    for (case, named) in [
        ("a status no service of this API answers", "SUCCEEDED"),
        ("a near miss of the terminal status", "SUCCESSFUL"),
        ("a published status in lower case", "completed"),
        ("a near miss of a modelled status", "IN-PROGRESS"),
        ("the empty value", ""),
    ] {
        let answer = list(&emulator, DOMAIN, &format!("?status={named}")).await;
        assert_eq!(
            (answer.status, error_code(&answer).as_str()),
            (400, "ValidationException"),
            "case {case} (status={named:?}): expected the boundary's refusal, got {} with {:?}",
            answer.status,
            answer.body
        );
        let message = string_member(&answer.body, "message", case);
        assert!(
            message.contains(&format!("Value '{named}' at 'status'")),
            "case {case} (status={named:?}): the refusal names the member and the value, got \
             {message:?}"
        );
        // The clause lists the published TYPE's own values, which is what the recorded
        // refusal of this member lists — the terminal status a request may ALSO name is not
        // one of them. Read out of the bracketed set the clause states, so the value the
        // message echoes is never mistaken for one of the listed values.
        let listed: Vec<&str> = message
            .rsplit_once('[')
            .map(|(_, set)| set.trim_end_matches(']').split(", ").collect())
            .unwrap_or_default();
        for declared in MAINTENANCE_STATUS_VALUES {
            assert!(
                listed.contains(declared),
                "case {case} (status={named:?}): the refusal lists {declared}, got {listed:?}"
            );
        }
        assert!(
            !listed.contains(&MAINTENANCE_STATUS_SUCCESS),
            "case {case} (status={named:?}): the listed set is the published type's, got \
             {listed:?}"
        );
    }
}

/// RULE, end to end: the status a polling client reads for an action it started is a status it
/// can narrow the listing by, and that listing then carries the same action under the same
/// status — over every `MaintenanceType` the model publishes.
#[tokio::test]
async fn the_status_a_read_reports_is_a_status_the_listing_can_be_narrowed_by() {
    let emulator = Emulator::new();
    let domain = "status-filter-round-trip";
    super::domain_maintenance::create(
        &emulator,
        domain,
        super::domain_maintenance::every_role(MAINTAINABLE_DATA_NODES),
    )
    .await;
    let node_id = super::domain_maintenance::node_of(&emulator, domain, NODE_TYPE_DATA).await;

    for action in MAINTENANCE_TYPES {
        let started = start(&emulator, domain, action, Some(&node_id)).await;
        assert_eq!(
            started.status, 200,
            "case StartDomainMaintenance({action}): expected 200, got {} with {:?}",
            started.status, started.body
        );
        let maintenance_id = string_member(&started.body, "MaintenanceId", action);

        // The CLOCK walks the action to its terminal status; a client only reads.
        super::domain_maintenance::polled_to_terminal(&emulator, domain, &maintenance_id, action)
            .await;
        let read = status(&emulator, domain, &maintenance_id).await;
        let reported = string_member(&read.body, "Status", action);
        assert_eq!(
            reported, MAINTENANCE_STATUS_SUCCESS,
            "case {action}: expected the terminal status this service reports a finished action \
             with, got {reported:?}"
        );

        // That very value, used as the filter a client narrows the listing by.
        let listed = list(&emulator, domain, &format!("?status={reported}")).await;
        assert_eq!(
            listed.status, 200,
            "case status={reported} ({action}): expected the listing, got {} with {:?}",
            listed.status, listed.body
        );
        let rows = listed.body["DomainMaintenances"]
            .as_array()
            .unwrap_or_else(|| panic!("case {action}: expected a list, got {:?}", listed.body))
            .clone();
        let found = rows
            .iter()
            .find(|row| row["MaintenanceId"].as_str() == Some(maintenance_id.as_str()))
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case status={reported} ({action}): expected the finished action to be \
                     listed under the status the read reported, got {rows:?}"
                )
            });
        for member in ["Action", "NodeId", "Status", "CreatedAt", "UpdatedAt"] {
            assert_eq!(
                found[member], read.body[member],
                "case status={reported} ({action}): the listing's {member} must be the one the \
                 status read reports ({:?}), got {:?}",
                read.body[member], found[member]
            );
        }
    }
}
