// SPDX-License-Identifier: CC0-1.0

//! The DELEGATION of a Lightsail DNS zone and the SCOPE it reports, driven over
//! the wire through the same front door a client uses.
//!
//! The rules under test, each asserted over a SET of zones rather than over one
//! call:
//!
//! * a DNS zone is a GLOBAL resource, so the scope it reports — and the scope of
//!   the operation record the delete of it mints — is `global`, whichever
//!   Region's endpoint served the call, which is what a client filtering its
//!   zones by scope matches on; and
//! * a zone is created WITH the records that make it a zone: one `NS` record per
//!   name server it is delegated to, one per published top-level domain, and the
//!   `SOA` record that names its primary name server and its caching intervals.
//!   A zone with no such record cannot be delegated to at all, and a client that
//!   reads them to point a registrar at the zone finds them there from the
//!   instant the create returns.
//! * the state of a Route 53 domain delegation to the zone is reported as an
//!   object with both of its halves present and EMPTY, because nothing has
//!   delegated a registered domain to a zone this call created.
//!
//! The rows differ along what the rules generalise over: how many labels the
//! zone name's public suffix carries, how long the name is, which characters are
//! in it, and the Region's endpoint the call is made at — none of which the
//! answer depends on, which is exactly what the rows prove.
//!
//! The HTTP harness is the one `instance_lifecycle.rs` already has.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::instance_lifecycle::Emulator;

/// The only Region Lightsail serves the domain API from, from the modelled
/// `InvalidInputException` documentation — so every call here is made at that
/// Region's endpoint.
const DOMAIN_REGION: &str = "us-east-1";

/// The scope a zone and every operation record about one report: a DNS zone is
/// not regional, which is why the modelled `Domain$arn` documentation shows
/// `global` where an instance ARN carries a Region.
const ZONE_SCOPE: &str = "global";

/// The top-level domains a zone's name servers are published under, one name
/// server each: Route 53 assigns four name servers to a hosted zone, one in each
/// of these.
const NAME_SERVER_TLDS: &[&str] = &["com", "net", "org", "co.uk"];

/// The zones every case here creates: a short two-label name, a long one, a name
/// under a two-part public suffix, and one carrying digits and hyphens.
///
/// Every one of them is a REGISTERED domain name — one label under its public
/// suffix — because that is the only name a zone is created under
/// (`domain_zone_registered_name.rs`).
const ZONES: &[&str] = &[
    "a.io",
    "delegated-zone-with-a-long-name.com",
    "delegated-example.co.uk",
    "zone-0123456789-with-hyphens.example",
];

/// Create `zone` and answer what `GetDomain` reports for it.
async fn created_zone(emulator: &Emulator, zone: &str) -> Value {
    emulator
        .ok_at(
            None,
            Some(DOMAIN_REGION),
            "CreateDomain",
            json!({"domainName": zone}),
        )
        .await;
    read_zone(emulator, zone).await
}

/// What `GetDomain` reports for `zone`.
async fn read_zone(emulator: &Emulator, zone: &str) -> Value {
    emulator
        .ok_at(
            None,
            Some(DOMAIN_REGION),
            "GetDomain",
            json!({"domainName": zone}),
        )
        .await["domain"]
        .clone()
}

/// The entries `zone` holds.
fn entries_of(case: &str, domain: &Value) -> Vec<Value> {
    domain["domainEntries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a domainEntries array, got {domain:?}"))
        .clone()
}

/// RULE: a zone is created with its delegation — one `NS` record per name server
/// it is delegated to, one per published top-level domain, then the `SOA` record
/// that names its primary name server — every one of them at the zone apex, none
/// of them an alias, each under an id the service minted.
#[tokio::test]
async fn a_created_zone_publishes_its_name_servers_and_start_of_authority() {
    let emulator = Emulator::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut delegations: BTreeSet<String> = BTreeSet::new();

    for zone in ZONES {
        let case = *zone;
        let domain = created_zone(&emulator, zone).await;
        let entries = entries_of(case, &domain);
        let types: Vec<&str> = entries
            .iter()
            .map(|entry| entry["type"].as_str().unwrap_or("<no type>"))
            .collect();
        assert_eq!(
            types,
            vec!["NS", "NS", "NS", "NS", "SOA"],
            "case {case}: expected one NS record per name server and then the SOA, \
             got {entries:?}"
        );
        for entry in &entries {
            assert_eq!(
                entry["name"].as_str(),
                Some(case),
                "case {case}: a delegation record sits at the zone apex, got {entry:?}"
            );
            assert_eq!(
                entry["isAlias"].as_bool(),
                Some(false),
                "case {case}: a delegation record points at a name server, not at another \
                 Amazon Web Services resource, got {entry:?}"
            );
            let id = entry["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected an entry id, got {entry:?}"));
            assert!(
                ids.insert(id.to_string()),
                "case {case}: expected a fresh entry id, got the already-used {id:?}"
            );
        }

        // Each name server is a fully qualified host of one published top-level
        // domain, and the SOA names the first of them with the caching intervals
        // a resolver reads the zone by.
        let name_servers: Vec<&str> = entries
            .iter()
            .take(NAME_SERVER_TLDS.len())
            .map(|entry| entry["target"].as_str().unwrap_or_default())
            .collect();
        for (server, tld) in name_servers.iter().zip(NAME_SERVER_TLDS) {
            assert!(
                server.starts_with("ns-") && server.ends_with(&format!(".{tld}.")),
                "case {case}: expected a name server published in the {tld} zone, got {server:?}"
            );
        }
        assert_eq!(
            entries[NAME_SERVER_TLDS.len()]["target"].as_str(),
            Some(
                format!(
                    "{} awsdns-hostmaster.amazon.com. 1 7200 900 1209600 86400",
                    name_servers[0]
                )
                .as_str()
            ),
            "case {case}: expected the SOA to name the primary name server and the zone's \
             caching intervals, got {entries:?}"
        );
        assert!(
            delegations.insert(name_servers.join(",")),
            "case {case}: expected this zone to be delegated independently of the others, \
             got {name_servers:?}"
        );

        // Reading changes nothing a later caller sees: the delegation is the
        // zone's own from the instant it was created.
        let again = read_zone(&emulator, zone).await;
        assert_eq!(
            again, domain,
            "case {case}: expected the second read to report the same zone, got {again:?}"
        );
    }
}

/// RULE: a zone is a GLOBAL resource — the scope it reports is `global`, not the
/// Region whose endpoint serves the domain API — and the state of a Route 53
/// delegation to it is reported as an object whose two halves are both present
/// and empty, because nothing has delegated a registered domain to it.
#[tokio::test]
async fn a_zone_reports_the_global_scope_and_an_empty_delegation_state() {
    let emulator = Emulator::new();

    for zone in ZONES {
        let case = *zone;
        let domain = created_zone(&emulator, zone).await;
        assert_eq!(
            domain["location"]["regionName"].as_str(),
            Some(ZONE_SCOPE),
            "case {case}: expected the zone's global scope, got {:?}",
            domain["location"]
        );
        assert_eq!(
            domain["location"]["availabilityZone"].as_str(),
            Some("all"),
            "case {case}: no one Availability Zone holds a DNS zone, got {:?}",
            domain["location"]
        );
        assert_eq!(
            domain["registeredDomainDelegationInfo"],
            json!({"nameServersUpdateState": {}, "r53HostedZoneDeletionState": {}}),
            "case {case}: nothing has delegated a registered domain here, so both halves of \
             the delegation state are reported empty, got {domain:?}"
        );

        // The listing reports the same record, so a client filtering its zones
        // by scope reads the same value there.
        let listed = emulator
            .ok_at(None, Some(DOMAIN_REGION), "GetDomains", json!({}))
            .await["domains"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected a domains array"))
            .iter()
            .find(|entry| entry["name"].as_str() == Some(case))
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: expected the zone to be listed"));
        assert_eq!(
            listed, domain,
            "case {case}: expected the listing to report the zone the read reports, \
             got {listed:?}"
        );
    }
}

/// RULE: the operation record a delete of a zone mints carries the ZONE's scope,
/// which is the global one — the record is about the zone, not about the
/// endpoint the call reached.
#[tokio::test]
async fn the_delete_of_a_zone_logs_against_the_global_scope() {
    let emulator = Emulator::new();

    for zone in ZONES {
        let case = *zone;
        created_zone(&emulator, zone).await;
        let deleted = emulator
            .ok_at(
                None,
                Some(DOMAIN_REGION),
                "DeleteDomain",
                json!({"domainName": zone}),
            )
            .await;
        let operation = deleted["operation"].clone();
        assert_eq!(
            operation["operationType"].as_str(),
            Some("DeleteDomain"),
            "case {case}: expected the DeleteDomain operation, got {operation:?}"
        );
        assert_eq!(
            operation["location"]["regionName"].as_str(),
            Some(ZONE_SCOPE),
            "case {case}: expected the zone's global scope on the log entry, got {operation:?}"
        );
        assert_eq!(
            operation["location"]["availabilityZone"].as_str(),
            Some("all"),
            "case {case}: no one Availability Zone holds a DNS zone, got {operation:?}"
        );
    }
}
