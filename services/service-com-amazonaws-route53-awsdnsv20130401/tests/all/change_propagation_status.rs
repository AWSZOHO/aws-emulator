// SPDX-License-Identifier: CC0-1.0

//! What a submitted change's `Status` reports, and when it reports it.
//!
//! RULE: `ChangeInfo$Status` says WHERE a submitted change has got to — `GetChange`'s own
//! documentation: "PENDING indicates that the changes in this request have not propagated to
//! all Amazon Route 53 DNS servers managing the hosted zone. This is the initial status of
//! all change batch requests. INSYNC indicates that the changes have propagated to all Route
//! 53 DNS servers managing the hosted zone." So the answer to a SUBMISSION carries that
//! documented initial status, and a READ of the change reports where it has got to since:
//! every name server this service publishes for a zone answers a query out of the live store
//! an accepted change is applied to, so a change this ledger holds has reached every server
//! managing its zone and its first read — made with nothing in between and no wait — reports
//! `INSYNC`. Nothing lags behind that status: the records the change carried are already the
//! ones the zone answers with.
//!
//! The rows span what the rule generalises over rather than the one operation that exposed
//! it: every kind of write that mints a change (a zone create, public and private, a record
//! batch of one change and of several, with and without a `Comment`, a VPC association and
//! its disassociation, a zone delete, and the DNSSEC surface's own writes — a key-signing key
//! created, activated, deactivated and deleted, and the zone's signing turned on and off),
//! because the status belongs to the LEDGER and not to the operation that appended to it.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, create_zone_body, create_zone_ok, router, Reply};
use crate::record_set_validation::{change, submit, Rrset};
use crate::vpc_associations::{associate, vpc_block, HOME_REGION};

/// The two modelled `ChangeStatus` values
/// (`smithy_query(query="shape",shape="ChangeStatus")`).
const STATUS_PENDING: &str = "PENDING";
const STATUS_INSYNC: &str = "INSYNC";

/// VPCs the account holds under the plain harness
/// (`hosted_zone_records::FIXTURE_VPCS`), which is what a private zone names.
const FIRST_VPC: &str = "vpc-1a2b3c4d";
const SECOND_VPC: &str = "vpc-4c3b2a19";

/// Read one change back by its bare id.
async fn get_change(router: &MultiServiceRouter, bare: &str) -> Reply {
    call(router, "GET", &format!("/2013-04-01/change/{bare}"), "").await
}

/// The bare change id a reply's `ChangeInfo` carries, asserting its reported form.
fn bare_change_id(case: &str, reply: &Reply) -> String {
    let id = reply.first("ChangeInfo/Id").unwrap_or_else(|| {
        panic!(
            "case {case:?}: the answer must carry ChangeInfo/Id, got body {}",
            reply.body
        )
    });
    let bare = id.strip_prefix("/change/").unwrap_or_else(|| {
        panic!("case {case:?}: a change id is reported behind /change/, got {id:?}")
    });
    bare.to_string()
}

/// Assert `reply` is an ACCEPTED submission answered in the documented initial status, then
/// read that change back at once — with nothing in between and no wait — and assert the read
/// reports it propagated, twice over.
async fn accepted_and_propagated(
    router: &MultiServiceRouter,
    case: &str,
    expected_status: u16,
    reply: &Reply,
) {
    assert_eq!(
        reply.status, expected_status,
        "case {case:?}: expected HTTP {expected_status} (501 = still scaffolded), got {} with \
         body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.first("ChangeInfo/Status"),
        Some(STATUS_PENDING),
        "case {case:?}: an accepted change batch is answered in its documented initial \
         status, got body {}",
        reply.body
    );
    let bare = bare_change_id(case, reply);
    // THE read the rule is about: the first one a client can make, straight after the write.
    let first = get_change(router, &bare).await;
    assert_eq!(
        first.status, 200,
        "case {case:?}: expected 200 from GetChange, got {} with body {}",
        first.status, first.body
    );
    assert_eq!(
        first.first("ChangeInfo/Status"),
        Some(STATUS_INSYNC),
        "case {case:?}: the first read of a change this store has already applied must \
         report it propagated, got body {}",
        first.body
    );
    assert_eq!(
        first.first("ChangeInfo/Id"),
        reply.first("ChangeInfo/Id"),
        "case {case:?}: the read must report the change the write answered, got body {}",
        first.body
    );
    // Reading it again reports the same thing: the status is derived from the change, not
    // advanced by whoever read it.
    let again = get_change(router, &bare).await;
    assert_eq!(
        again.first("ChangeInfo/Status"),
        Some(STATUS_INSYNC),
        "case {case:?}: a second read reports the same status, got body {}",
        again.body
    );
}

#[tokio::test]
async fn every_write_that_mints_a_change_has_it_propagated_by_its_first_read() {
    let router = router();

    // A public zone create: the change the delegation of a new zone is published by.
    let public = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body("ledger-public.example.com", "ledger-public", ""),
    )
    .await;
    accepted_and_propagated(&router, "a public zone create", 201, &public).await;
    let public_zone = public
        .first("HostedZone/Id")
        .unwrap_or_default()
        .trim_start_matches("/hostedzone/")
        .to_string();

    // A private zone create, which carries a VPC association beside the zone.
    let private_config = format!(
        "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>{}",
        vpc_block(Some(FIRST_VPC), Some(HOME_REGION))
    );
    let private = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body("ledger-private.example.com", "ledger-private", &private_config),
    )
    .await;
    accepted_and_propagated(&router, "a private zone create", 201, &private).await;
    let private_zone = private
        .first("HostedZone/Id")
        .unwrap_or_default()
        .trim_start_matches("/hostedzone/")
        .to_string();

    // A record batch of ONE change.
    let one = submit(
        &router,
        &public_zone,
        &change(
            "CREATE",
            &Rrset::new("one.ledger-public.example.com", "TXT")
                .ttl(60)
                .values(&["\"one\""]),
        ),
    )
    .await;
    accepted_and_propagated(&router, "a batch of one change", 200, &one).await;

    // A record batch of SEVERAL changes, carrying a Comment.
    let many: String = ["a", "b", "c"]
        .into_iter()
        .map(|label| {
            change(
                "CREATE",
                &Rrset::new(
                    &format!("{label}.ledger-public.example.com"),
                    "TXT",
                )
                .ttl(300)
                .values(&[&format!("\"{label}\"")]),
            )
        })
        .collect();
    let batch = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{public_zone}/rrset"),
        &crate::hosted_zone_records::change_batch_body(&many, Some("three at once")),
    )
    .await;
    accepted_and_propagated(&router, "a batch of several changes", 200, &batch).await;

    // A VPC association and its disassociation, which the private zone's delegation carries.
    let associated = associate(
        &router,
        &private_zone,
        &vpc_block(Some(SECOND_VPC), Some(HOME_REGION)),
        None,
    )
    .await;
    accepted_and_propagated(&router, "a VPC association", 200, &associated).await;
    let disassociated = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{private_zone}/disassociatevpc"),
        &format!(
            "<DisassociateVPCFromHostedZoneRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{}\
             </DisassociateVPCFromHostedZoneRequest>",
            vpc_block(Some(SECOND_VPC), Some(HOME_REGION))
        ),
    )
    .await;
    accepted_and_propagated(&router, "a VPC disassociation", 200, &disassociated).await;

    // A zone delete, over a zone holding nothing but its own apex records.
    let empty = create_zone_ok(&router, "ledger-gone.example.com", "ledger-gone").await;
    let deleted = call(
        &router,
        "DELETE",
        &format!("/2013-04-01/hostedzone/{empty}"),
        "",
    )
    .await;
    accepted_and_propagated(&router, "a zone delete", 200, &deleted).await;
}

#[tokio::test]
async fn every_dnssec_write_that_mints_a_change_reports_it_the_same_way() {
    // The other half of the ledger's writers: the DNSSEC surface, whose operations mint a
    // change of the same ledger. They need Key Management Service mounted beside this
    // service (a key-signing key's private half is KMS's own), so they take the sibling
    // suite's assembly rather than a second copy of it.
    let router = crate::key_signing_keys::emulator();
    let zone = create_zone_ok(&router, "ledger-dnssec.example.com", "ledger-dnssec").await;
    let kms_arn = crate::key_signing_keys::create_signing_kms_key(&router, "the ledger's key").await;
    const KEY: &str = "ledgerkey";

    let created =
        crate::key_signing_keys::create_ksk(&router, &zone, KEY, "INACTIVE", &kms_arn).await;
    accepted_and_propagated(&router, "a key-signing key create", 201, &created).await;

    let activated = crate::key_signing_key_deletion::activate_ksk(&router, &zone, KEY).await;
    accepted_and_propagated(&router, "a key-signing key activation", 200, &activated).await;

    let enabled = crate::dnssec_status::enable_dnssec(&router, &zone).await;
    accepted_and_propagated(&router, "a DNSSEC enable", 200, &enabled).await;

    let disabled = crate::dnssec_status::disable_dnssec(&router, &zone).await;
    accepted_and_propagated(&router, "a DNSSEC disable", 200, &disabled).await;

    let deactivated = crate::key_signing_key_deletion::deactivate_ksk(&router, &zone, KEY).await;
    accepted_and_propagated(&router, "a key-signing key deactivation", 200, &deactivated).await;

    let deleted = call(
        &router,
        "DELETE",
        &format!("/2013-04-01/keysigningkey/{zone}/{KEY}"),
        "",
    )
    .await;
    accepted_and_propagated(&router, "a key-signing key delete", 200, &deleted).await;
}

#[tokio::test]
async fn a_change_reported_propagated_is_one_the_zone_already_answers_with() {
    // WHY the first read reports `INSYNC`: the records the batch carried are already the
    // ones every reader of the zone answers from — the listing, and the simulated query the
    // zone's own name servers answer. A status is only as true as the state behind it, so
    // the two are read at the same instant.
    let router = router();
    let zone = create_zone_ok(&router, "served.example.com", "ledger-served").await;
    let name = "host.served.example.com";
    let submitted = submit(
        &router,
        &zone,
        &change(
            "CREATE",
            &Rrset::new(name, "A").ttl(60).values(&["192.0.2.44"]),
        ),
    )
    .await;
    let bare = bare_change_id("the batch the zone must already answer", &submitted);

    let read = get_change(&router, &bare).await;
    assert_eq!(
        read.first("ChangeInfo/Status"),
        Some(STATUS_INSYNC),
        "the change must be reported propagated on its first read, got body {}",
        read.body
    );

    let answered = call(
        &router,
        "GET",
        &format!(
            "/2013-04-01/testdnsanswer?hostedzoneid={zone}&recordname={name}&recordtype=A"
        ),
        "",
    )
    .await;
    assert_eq!(
        (
            answered.status,
            answered.first("ResponseCode"),
            answered.all("RecordData/RecordDataEntry"),
        ),
        (200, Some("NOERROR"), vec!["192.0.2.44"]),
        "the name servers of the zone must answer the record the propagated change wrote, \
         got body {}",
        answered.body
    );

    let listed = call(
        &router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone}/rrset"),
        "",
    )
    .await;
    assert!(
        listed.all("ResourceRecordSet/Name").contains(&"host.served.example.com."),
        "the zone's own listing must report the record the propagated change wrote, got \
         body {}",
        listed.body
    );
}

#[tokio::test]
async fn a_change_the_ledger_never_held_is_still_not_found() {
    // The control that `INSYNC` is a fact about a change this store HOLDS rather than an
    // answer the reader always gives: an id the ledger never minted is refused.
    let router = router();
    let missing = get_change(&router, "C00000000000000").await;
    assert_eq!(
        (missing.status, missing.error_code()),
        (404, "NoSuchChange"),
        "a change no submission minted is not found, got {} with body {}",
        missing.status,
        missing.body
    );
}
