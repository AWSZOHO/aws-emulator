// SPDX-License-Identifier: CC0-1.0

//! A hosted zone whose lifecycle and records belong to ANOTHER Amazon Web Services service.
//!
//! RULE: a hosted zone another service created and manages — the marker every hosted-zone
//! read reports as `LinkedService` — is that service's to manage, so a caller's direct
//! `DeleteHostedZone` and its direct `ChangeResourceRecordSets` are both refused with the
//! `AccessDenied` code naming the zone's own resource path and the resource of the managing
//! service the zone belongs to, and a refused change leaves the zone's record sets exactly as
//! they were. The delete's own documentation states the rule ("If the hosted zone was created
//! by another service, such as Cloud Map, see Deleting Public Hosted Zones That Were Created
//! by Another Service … for information about how to delete it. (The process is the same for
//! public and private hosted zones that were created by another service.)"), and the refusal
//! comes BEFORE the zone's contents are looked at: what blocks the call is the ownership, not
//! the record count, so emptying the zone cannot make the delete succeed. A zone no other
//! service manages keeps the operations' own rules — deleted when it holds only its default
//! records, `HostedZoneNotEmpty` when it holds more, and every record change applied — and the
//! managing service ends the zone's lifecycle by RELEASING its marker, after which the same
//! delete is carried out.
//!
//! The rows differ along what the rule generalises over: whether a managing service is recorded
//! at all, WHICH service principal manages the zone, which resource of it the zone belongs to,
//! whether the zone holds records of the caller's beyond its defaults, and which spelling of the
//! zone id the request names.
//!
//! Every request goes through the real router, like the sibling suites, so what is asserted is
//! the restXml a Route 53 client reads.

use std::sync::Arc;

use service_com_amazonaws_route53_awsdnsv20130401::state::managed_zone;
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{
    call, change_batch_body, change_element, create_zone_body, RecordRow, Reply,
};

/// The service principal Cloud Map creates and manages a private DNS namespace's zone as,
/// which `HostedZone$LinkedService` reports for such a zone.
const CLOUD_MAP_PRINCIPAL: &str = "servicediscovery.amazonaws.com";

/// A service principal this service holds no published NAME for, so its refusal states the
/// principal itself — the one name for that service the zone carries.
const UNNAMED_PRINCIPAL: &str = "example-service.amazonaws.com";

/// One record set of the caller's inside `zone_name`, which is what makes a zone "not empty".
fn user_record(name: &'static str) -> RecordRow {
    RecordRow {
        name,
        rr_type: "A",
        ttl: 60,
        values: &["10.0.0.4"],
    }
}

/// One zone of the table: who manages it, what it holds, and the answer its delete gets.
struct Row {
    case: &'static str,
    /// The zone's name, which also keys its create.
    name: &'static str,
    /// The managing service's principal and the resource the zone belongs to, when another
    /// service manages the zone at all.
    managed_by: Option<(&'static str, &'static str)>,
    /// A record set of the caller's written into the zone before the delete, when the row is
    /// about a zone that holds more than its default records.
    record: Option<&'static str>,
    /// Whether the delete names the zone in its `/hostedzone/<id>` resource form rather than
    /// by the bare id.
    resource_form: bool,
    /// The status, wire error code and message the delete is answered with; `None` for the
    /// message of a success.
    expected: (u16, &'static str, Option<&'static str>),
}

/// The refusal a zone another service manages answers a direct delete with, and the operation's
/// own rules for every zone it does not.
#[tokio::test]
async fn a_zone_another_service_manages_is_deleted_only_through_that_service() {
    let rows = [
        Row {
            case: "a zone Cloud Map manages for a namespace, holding only its defaults",
            name: "managed-empty.example.com",
            managed_by: Some((
                CLOUD_MAP_PRINCIPAL,
                "arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-managedempty",
            )),
            record: None,
            resource_form: false,
            expected: (
                400,
                "AccessDenied",
                Some(
                    "can only be managed through AWS Cloud Map \
                     (arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-managedempty)",
                ),
            ),
        },
        Row {
            case: "a zone Cloud Map manages that also holds records of the caller's: the \
                   ownership answers first",
            name: "managed-records.example.com",
            managed_by: Some((
                CLOUD_MAP_PRINCIPAL,
                "arn:aws:servicediscovery:eu-west-1:000000000000:namespace/ns-managedrecords",
            )),
            record: Some("app.managed-records.example.com"),
            resource_form: false,
            expected: (
                400,
                "AccessDenied",
                Some(
                    "can only be managed through AWS Cloud Map \
                     (arn:aws:servicediscovery:eu-west-1:000000000000:namespace/ns-managedrecords)",
                ),
            ),
        },
        Row {
            case: "a zone Cloud Map manages, named in its resource form",
            name: "managed-resource-form.example.com",
            managed_by: Some((
                CLOUD_MAP_PRINCIPAL,
                "arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-resourceform",
            )),
            record: None,
            resource_form: true,
            expected: (
                400,
                "AccessDenied",
                Some(
                    "can only be managed through AWS Cloud Map \
                     (arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-resourceform)",
                ),
            ),
        },
        Row {
            case: "a zone another service manages, whose principal this service names by \
                   nothing else",
            name: "managed-elsewhere.example.com",
            managed_by: Some((
                UNNAMED_PRINCIPAL,
                "arn:aws:example-service:us-east-1:000000000000:thing/t-1",
            )),
            record: None,
            resource_form: false,
            expected: (
                400,
                "AccessDenied",
                Some(
                    "can only be managed through example-service.amazonaws.com \
                     (arn:aws:example-service:us-east-1:000000000000:thing/t-1)",
                ),
            ),
        },
        Row {
            case: "a zone its client created, holding records of its own",
            name: "client-records.example.com",
            managed_by: None,
            record: Some("app.client-records.example.com"),
            resource_form: false,
            expected: (
                400,
                "HostedZoneNotEmpty",
                Some(
                    "The specified hosted zone contains resource record sets other than the \
                     default SOA and NS records and so cannot be deleted. Delete all \
                     non-default records and try again.",
                ),
            ),
        },
        Row {
            case: "a zone its client created, holding only its defaults",
            name: "client-empty.example.com",
            managed_by: None,
            record: None,
            resource_form: false,
            expected: (200, "", None),
        },
    ];

    let (router, engine) = router_with_engine();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let zone_id = create_zone(&router, row.name, &format!("managed-{index}")).await;
        // The caller's own record goes in BEFORE the managing service takes the zone: once a
        // zone is managed, a caller's record change into it is refused
        // (`a_record_change_in_a_zone_another_service_manages_is_refused`), so a managed zone
        // holding records of the caller's is one that held them when it was taken over.
        if let Some(record) = row.record {
            write_record(&router, &zone_id, record).await;
        }
        if let Some((principal, resource)) = row.managed_by {
            assert!(
                managed_zone::link_zone_to_service(&*engine, &zone_id, principal, resource),
                "case {case:?}: the managing service must take the zone it created"
            );
        }

        let named = match row.resource_form {
            true => format!("/hostedzone/{zone_id}"),
            false => zone_id.clone(),
        };
        let reply = delete_zone(&router, &named).await;
        let (status, code, message) = row.expected;
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected HTTP {status}, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            code,
            "case {case:?}: expected the {code:?} code, got body {}",
            reply.body
        );
        if let Some(message) = message {
            let stated = reply.first("Error/Message").unwrap_or_default();
            // The refusal names the zone Route 53 holds, in its resource path, whichever
            // spelling the request arrived in — then the rest of the sentence.
            let expected = match code {
                "AccessDenied" => format!("The resource hostedzone/{zone_id} {message}"),
                _ => message.to_string(),
            };
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the message {expected:?}, got {stated:?} in body {}",
                reply.body
            );
        }

        // A refused delete deleted nothing, and a served one left no zone behind: the read
        // that follows is what says which.
        let read = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone_id}"),
            "",
        )
        .await;
        let expected_read = match status {
            200 => 404,
            _ => 200,
        };
        assert_eq!(
            read.status, expected_read,
            "case {case:?}: expected GetHostedZone to answer {expected_read} after the delete, \
             got {} with body {}",
            read.status, read.body
        );
    }
}

/// A zone another service manages holds THAT service's records, so a caller's direct record
/// change into it is refused with the same `AccessDenied` sentence its delete earns — and the
/// zone keeps exactly the record sets it held. The same change in a zone no other service
/// manages is applied.
///
/// The rows differ along what the rule generalises over: whether a managing service is
/// recorded at all, which change ACTION the batch carries, whether the record set it names is
/// one the zone already holds, and how many changes the batch carries.
#[tokio::test]
async fn a_record_change_in_a_zone_another_service_manages_is_refused() {
    /// One change batch: the actions it carries, over which record names, and whether a zone
    /// that nobody else manages applies it.
    struct Change {
        case: &'static str,
        /// `(action, record name)` per change in the batch.
        changes: &'static [(&'static str, &'static str)],
    }

    // Every name below lies inside `zone`, and `held` is written into the zone first — so a
    // DELETE names a record set that is really there and an UPSERT has one to replace.
    const ZONE: &str = "recordgate.example.com";
    const HELD: &str = "held.recordgate.example.com";
    let batches = [
        Change {
            case: "a CREATE of a record set the zone does not hold",
            changes: &[("CREATE", "new.recordgate.example.com")],
        },
        Change {
            case: "an UPSERT of the record set the zone holds",
            changes: &[("UPSERT", HELD)],
        },
        Change {
            case: "a DELETE of the record set the zone holds",
            changes: &[("DELETE", HELD)],
        },
        Change {
            case: "a batch of two changes at once",
            changes: &[
                ("CREATE", "first.recordgate.example.com"),
                ("CREATE", "second.recordgate.example.com"),
            ],
        },
    ];

    /// One owner of the zone a row's change is submitted against.
    struct Owner {
        case: &'static str,
        /// The principal managing the zone and the resource it belongs to; `None` for a zone
        /// its client created for itself.
        managed_by: Option<(&'static str, &'static str)>,
        /// The name the refusal states the managing service by.
        service_name: &'static str,
    }

    let owners = [
        Owner {
            case: "a zone its client created",
            managed_by: None,
            service_name: "",
        },
        Owner {
            case: "a zone Cloud Map manages",
            managed_by: Some((
                CLOUD_MAP_PRINCIPAL,
                "arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-recordgate",
            )),
            service_name: "AWS Cloud Map",
        },
        Owner {
            case: "a zone another service manages",
            managed_by: Some((
                UNNAMED_PRINCIPAL,
                "arn:aws:example-service:us-east-1:000000000000:thing/t-7",
            )),
            service_name: UNNAMED_PRINCIPAL,
        },
    ];

    let (router, engine) = router_with_engine();
    for (owner_index, owner) in owners.iter().enumerate() {
        for (index, batch) in batches.iter().enumerate() {
            let case = format!("{}: {}", owner.case, batch.case);
            let zone_id = create_zone(
                &router,
                ZONE,
                &format!("record-gate-{owner_index}-{index}"),
            )
            .await;
            write_record(&router, &zone_id, HELD).await;
            let before = record_names(&router, &zone_id).await;
            if let Some((principal, resource)) = owner.managed_by {
                assert!(
                    managed_zone::link_zone_to_service(&*engine, &zone_id, principal, resource),
                    "case {case:?}: the managing service must take the zone it created"
                );
            }

            let changes: String = batch
                .changes
                .iter()
                .map(|(action, name)| change_element(action, &user_record(name)))
                .collect();
            let reply = call(
                &router,
                "POST",
                &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
                &change_batch_body(&changes, None),
            )
            .await;

            let Some((_, resource)) = owner.managed_by else {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: expected the change to be applied, got {} with body {}",
                    reply.status, reply.body
                );
                empty_and_delete_zone(&router, &zone_id, HELD, batch.changes).await;
                continue;
            };
            assert_eq!(
                (reply.status, reply.error_code()),
                (400, "AccessDenied"),
                "case {case:?}: expected the ownership refusal, got body {}",
                reply.body
            );
            let stated = reply.first("Error/Message").unwrap_or_default();
            let expected = format!(
                "The resource hostedzone/{zone_id} can only be managed through \
                 {} ({resource})",
                owner.service_name
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the message {expected:?}, got {stated:?} in body {}",
                reply.body
            );
            // A refused batch changed nothing: the zone keeps exactly what it held.
            let after = record_names(&router, &zone_id).await;
            assert_eq!(
                after, before,
                "case {case:?}: expected the refused change to leave the zone's record sets \
                 alone, got {after:?}"
            );

            // The zone goes away with its row, so the next row's create may reuse the name:
            // the managing service releases it and the delete then goes through.
            managed_zone::release_zone_from_service(&*engine, &zone_id, CLOUD_MAP_PRINCIPAL);
            managed_zone::release_zone_from_service(&*engine, &zone_id, UNNAMED_PRINCIPAL);
            empty_and_delete_zone(&router, &zone_id, HELD, batch.changes).await;
        }
    }
}

/// The names of the record sets the zone holds, which is what a refused change must leave
/// untouched.
async fn record_names(router: &MultiServiceRouter, zone_id: &str) -> Vec<String> {
    let reply = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "listing {zone_id}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
    let mut names: Vec<String> = reply
        .all("ResourceRecordSet/Name")
        .into_iter()
        .map(str::to_string)
        .collect();
    names.sort();
    names
}

/// Remove every record set of the caller's the row may have left and then the zone itself, so
/// the next row creates its zone under the same name.
///
/// Each record set is removed on its own, since a row's batch may have left any subset of them
/// behind and a change batch is all-or-nothing.
async fn empty_and_delete_zone(
    router: &MultiServiceRouter,
    zone_id: &str,
    held: &'static str,
    changed: &[(&'static str, &'static str)],
) {
    for name in std::iter::once(held).chain(changed.iter().map(|(_, name)| *name)) {
        call(
            router,
            "POST",
            &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
            &change_batch_body(&change_element("DELETE", &user_record(name)), None),
        )
        .await;
    }
    let reply = delete_zone(router, zone_id).await;
    assert_eq!(
        reply.status, 200,
        "emptying {zone_id}: expected its delete to answer 200, got {} with body {}",
        reply.status, reply.body
    );
}

/// The managing service ENDS the zone's lifecycle by releasing its own marker, and only its
/// own: a release by any other principal leaves the zone managed and the delete refused.
#[tokio::test]
async fn only_the_managing_service_releases_the_zone_it_manages() {
    let (router, engine) = router_with_engine();
    let resource = "arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-release";

    // (case, the principal that tries to release the zone, whether it may, the delete's answer)
    let rows = [
        ("another service", UNNAMED_PRINCIPAL, false, 400u16, "AccessDenied"),
        ("the managing service", CLOUD_MAP_PRINCIPAL, true, 200, ""),
    ];
    let zone_id = create_zone(&router, "release.example.com", "release-0").await;
    assert!(
        managed_zone::link_zone_to_service(&*engine, &zone_id, CLOUD_MAP_PRINCIPAL, resource),
        "the managing service must take the zone it created"
    );

    for (case, principal, may_release, status, code) in rows {
        let released = managed_zone::release_zone_from_service(&*engine, &zone_id, principal);
        assert_eq!(
            released, may_release,
            "case {case:?}: expected the release to answer {may_release}, got {released}"
        );
        let reply = delete_zone(&router, &zone_id).await;
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected HTTP {status} from the delete, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            code,
            "case {case:?}: expected the {code:?} code from the delete, got body {}",
            reply.body
        );
    }

    // An id this service holds no zone under is released by nobody, and nothing is written.
    assert!(
        !managed_zone::release_zone_from_service(&*engine, "Z00000000000000", CLOUD_MAP_PRINCIPAL),
        "an id this service holds no zone under must release nothing"
    );
}

/// A router with just this service mounted, plus the engine it shares — the managing service's
/// marker is written onto the zone through that engine, exactly as another service writes it.
fn router_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Create one zone through this service's own API and answer its BARE id, so every id a row
/// names is one Route 53 minted.
async fn create_zone(router: &MultiServiceRouter, name: &str, caller_reference: &str) -> String {
    let reply = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(name, caller_reference, ""),
    )
    .await;
    assert_eq!(
        reply.status, 201,
        "creating {name}: expected 201, got {} with body {}",
        reply.status, reply.body
    );
    reply
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("creating {name}: expected HostedZone/Id, got {}", reply.body))
        .trim_start_matches("/hostedzone/")
        .to_string()
}

/// Write one record set of the caller's into the zone, so the zone holds more than its defaults.
async fn write_record(router: &MultiServiceRouter, zone_id: &str, record_name: &'static str) {
    let reply = call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&change_element("CREATE", &user_record(record_name)), None),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "writing a record into {zone_id}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
}

/// Delete the zone `named` names, with `named` percent-encoded as one path label — so a zone
/// named in its `/hostedzone/<id>` resource form reaches the same route the bare id does.
async fn delete_zone(router: &MultiServiceRouter, named: &str) -> Reply {
    let uri = format!("/2013-04-01/hostedzone/{}", named.replace('/', "%2F"));
    call(router, "DELETE", &uri, "").await
}
