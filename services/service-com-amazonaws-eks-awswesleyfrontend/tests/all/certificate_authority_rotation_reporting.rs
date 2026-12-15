// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHAT A ROTATION REPORTS: the `params` the certificate
//! authority mutations put on the `Update` they answer with, and the two
//! `CertificateAuthority` members a rotation client reads to decide its next
//! step — `scheduledEvents` and `rollbackAvailable`. Driven over the wire through
//! the same `MultiServiceRouter` the production binary mounts.
//!
//! The RULES under test:
//!
//! * A certificate-authority update's `params` are the `UpdateParamType`-keyed
//!   facts that change establishes, every value read from the cluster's own
//!   certificate-authority records rather than echoed from the request: an APPEND
//!   reports the certificate authority signing for the cluster
//!   (`ActiveCertificateAuthority`, which an append does not change) and every
//!   certificate authority the cluster trusts afterwards, the appended one
//!   included (`TrustedCertificateAuthorities`, their ids in one
//!   comma-and-space-joined string); a change that acts on ONE named certificate
//!   authority reports that authority (`CertificateAuthorityId`) together with the
//!   signing status it holds or moves to (`SigningStatus`). The params are stored
//!   on the update, so `DescribeUpdate` replays the same list.
//! * `scheduledEvents` is reported only for a certificate authority Amazon EKS may
//!   still activate automatically — one awaiting its activation, which has never
//!   been activated and is neither signing nor being promoted. A certificate
//!   authority that has been activated has no auto-activation scheduled and the
//!   member is absent.
//! * `rollbackAvailable` is true exactly while the cluster trusts a second
//!   certificate authority to move its signing between — the dual trust period an
//!   append opens and a deletion closes — and false for a cluster that trusts one.
//!
//! Each suite asserts its rule over a TABLE whose rows differ along what the rule
//! generalises over (the state the cluster's trust bundle is in when the change is
//! made, which certificate authority the change names, the signing and
//! distribution status the read finds it in, and the path by which the bundle
//! returns to a single certificate authority). Every assertion names its case and
//! prints the actual value.
//!
//! The wire harness is this test target's one copy in `tests/all/wire.rs`, the
//! cluster and certificate-authority helpers are `certificate_authority`'s, the
//! activation call is the activation suite's and the deletion call the deletion
//! suite's: no suite grows a second client. A row that has to read a certificate
//! authority WHILE its promotion is in flight holds that update's due instant past
//! the settlement window through the harness's own `hold_cluster_update`, so it
//! drives the clock instead of racing it.

use std::time::SystemTime;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    CA_FINAL_AUTO_ACTIVATION_LEAD, CA_FIRST_AUTO_ACTIVATION_LEAD, OWED_MOVE_SETTLEMENT_WINDOW,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::{
    append_authority, create_cluster, describe_authority, describe_cluster, describe_update, epoch,
    same_instant, str_member, REGION,
};
use crate::certificate_authority_activation::activate_authority;
use crate::certificate_authority_deletion::delete_authority;
use crate::wire::{emulator_with_engine, hold_cluster_update, read_until, Answer};

/// An instant past the window every move this service's clock owes falls due
/// inside, so a row that has to read a transient status holds the due instant
/// there instead of racing it.
fn past_the_window() -> SystemTime {
    SystemTime::now() + 2 * OWED_MOVE_SETTLEMENT_WINDOW
}

/// A cluster the clock has already handed its `ACTIVE` status to, answering the id
/// of the certificate authority Amazon EKS provisioned with it — the cluster's
/// first signer.
async fn active_cluster(router: &MultiServiceRouter, case: &str, cluster: &str) -> String {
    let created = create_cluster(router, REGION, cluster).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateCluster, got {created:?}"
    );
    let active = read_until(
        case,
        "the cluster to reach ACTIVE",
        || describe_cluster(router, REGION, cluster),
        |answer| answer.body["cluster"]["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
    signer_member(case, &active)
}

/// The id of the certificate authority a `DescribeCluster` answer reports as the
/// cluster's signer (`Cluster$certificateAuthority.active`), which is how a caller
/// learns which CA signs without knowing an id in advance.
fn signer_member(case: &str, described: &Answer) -> String {
    str_member(
        case,
        "cluster.certificateAuthority.active.id",
        &described.body["cluster"]["certificateAuthority"]["active"]["id"],
    )
}

/// The same fact, read fresh.
async fn signer_of(router: &MultiServiceRouter, case: &str, cluster: &str) -> String {
    let described = describe_cluster(router, REGION, cluster).await;
    signer_member(case, &described)
}

/// Wait for the clock to hand `cluster` back to `ACTIVE`, which is what lets it
/// take the next change: looked for by LOOKING AGAIN, never by waiting a span out.
async fn cluster_settled(router: &MultiServiceRouter, case: &str, cluster: &str) {
    read_until(
        case,
        "the cluster to be ACTIVE again",
        || describe_cluster(router, REGION, cluster),
        |answer| answer.body["cluster"]["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
}

/// Append a successor certificate authority to `cluster` and wait until its trust
/// distribution is `COMPLETE` and the cluster has been handed back, which is the
/// state the model requires before an activation. Answers the append's own
/// `Answer` and the appended CA's id.
async fn append_distributed_successor(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    token: Option<&str>,
) -> (Answer, String) {
    let appended = append_authority(router, REGION, cluster, token).await;
    assert_eq!(
        appended.status, 200,
        "case {case:?}: expected 200 from CreateCertificateAuthority, got {appended:?}"
    );
    let id = str_member(
        case,
        "certificateAuthority.id",
        &appended.body["certificateAuthority"]["id"],
    );
    read_until(
        case,
        "the appended authority's trust distribution to reach COMPLETE",
        || describe_authority(router, REGION, cluster, &id),
        |answer| {
            answer.body["certificateAuthority"]["distributionStatus"]
                == serde_json::json!("COMPLETE")
        },
    )
    .await;
    cluster_settled(router, case, cluster).await;
    (appended, id)
}

/// Promote `authority` and wait until the clock has made it the cluster's signer.
async fn activate_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    authority: &str,
) {
    let activated = activate_authority(router, REGION, cluster, authority, None).await;
    assert_eq!(
        activated.status, 200,
        "case {case:?}: expected 200 from ActivateCertificateAuthority, got {activated:?}"
    );
    read_until(
        case,
        "the promoted authority to be IN_USE",
        || describe_authority(router, REGION, cluster, authority),
        |answer| answer.body["certificateAuthority"]["signingStatus"] == serde_json::json!("IN_USE"),
    )
    .await;
    cluster_settled(router, case, cluster).await;
}

/// Delete `authority` and wait until the removal has taken it out of the cluster's
/// trust bundle, answering the deletion's own `Answer`.
async fn delete_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    authority: &str,
) -> Answer {
    let deleted = delete_authority(router, REGION, cluster, authority, None).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected 200 from DeleteCertificateAuthority, got {deleted:?}"
    );
    read_until(
        case,
        "the deleted authority to leave the trust bundle",
        || describe_authority(router, REGION, cluster, authority),
        |answer| answer.status == 404,
    )
    .await;
    cluster_settled(router, case, cluster).await;
    deleted
}

/// The `params` of the update an answer carries.
fn params(answer: &Answer) -> &serde_json::Value {
    &answer.body["update"]["params"]
}

/// The id of the update an answer carries.
fn update_id(case: &str, answer: &Answer) -> String {
    str_member(case, "update.id", &answer.body["update"]["id"])
}

/// The stored update, read back once the clock has carried it to `Successful`:
/// what `DescribeUpdate` answers is the object the mutation recorded, not a value
/// that lived only in the mutation's response.
async fn stored_update(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    id: &str,
) -> Answer {
    read_until(
        case,
        "the update to reach Successful",
        || describe_update(router, REGION, cluster, id),
        |answer| answer.body["update"]["status"] == serde_json::json!("Successful"),
    )
    .await
}

// ---------------------------------------------------------------------------
// RULE: the update an APPEND answers with reports the certificate authority
// signing for the cluster and every certificate authority the cluster trusts once
// the appended one is on it — both read from the cluster's records — and
// `DescribeUpdate` replays that same list.
// ---------------------------------------------------------------------------

/// The state a row's cluster is in when the append under test is made.
#[derive(Debug, Clone, Copy)]
enum Bundle {
    /// A cluster that trusts only the certificate authority Amazon EKS
    /// provisioned with it, which is the one signing.
    OnlyTheProvisionedAuthority,
    /// A cluster that has been through a whole rotation round: the certificate
    /// authority that signs is a successor an activation promoted, and the CA
    /// Amazon EKS provisioned has been deleted out of the bundle. The active
    /// parameter is then an id the append cannot have guessed from the request.
    APromotedSuccessorSigns,
}

#[tokio::test]
async fn an_append_update_reports_the_signer_and_the_trust_bundle_from_cluster_state() {
    let (router, _engine) = emulator_with_engine();

    // Rows differ along the trust bundle the append is made against, the cluster
    // name's shape and whether an idempotency token is supplied.
    let rows: Vec<(&str, &str, Bundle, Option<&str>)> = vec![
        (
            "a cluster that trusts only the CA Amazon EKS provisioned",
            "append-params-first",
            Bundle::OnlyTheProvisionedAuthority,
            None,
        ),
        (
            "a cluster whose signer is a successor a rotation promoted",
            "append-params-rotated",
            Bundle::APromotedSuccessorSigns,
            None,
        ),
        (
            "an append carrying an idempotency token",
            "Append9_params-Token",
            Bundle::OnlyTheProvisionedAuthority,
            Some("tok-append-params"),
        ),
    ];

    for (case, cluster, bundle, token) in rows {
        let provisioned = active_cluster(&router, case, cluster).await;
        if matches!(bundle, Bundle::APromotedSuccessorSigns) {
            let (_, successor) = append_distributed_successor(&router, case, cluster, None).await;
            activate_and_settle(&router, case, cluster, &successor).await;
            delete_and_settle(&router, case, cluster, &provisioned).await;
        }

        // Whatever the round, the cluster reports which CA signs for it, and that
        // is the id the append's `ActiveCertificateAuthority` parameter has to
        // carry — not the id of the CA the append mints.
        let signer = signer_of(&router, case, cluster).await;
        let (appended, successor) =
            append_distributed_successor(&router, case, cluster, token).await;

        // The trust bundle the append produces: what the cluster trusted plus the
        // appended CA, oldest first, in ONE comma-and-space-joined string.
        let expected = serde_json::json!([
            { "type": "ActiveCertificateAuthority", "value": signer },
            {
                "type": "TrustedCertificateAuthorities",
                "value": format!("{signer}, {successor}"),
            },
        ]);
        assert_eq!(
            *params(&appended),
            expected,
            "case {case:?}: the append's update must report the signer and the trust \
             bundle it leaves behind, got {:?}",
            params(&appended)
        );
        // The appended CA's own id is reported as part of the trust bundle and
        // never as the subject of the update: with a `CertificateAuthorityId`
        // parameter a client could not tell the signer from the CA just appended.
        assert_ne!(
            params(&appended)[0]["value"],
            serde_json::json!(successor),
            "case {case:?}: the active parameter must name the signer, not the \
             appended CA, got {:?}",
            params(&appended)
        );

        // The params are stored on the update, so re-reading it answers the same
        // list rather than something rebuilt per request.
        let id = update_id(case, &appended);
        let stored = stored_update(&router, case, cluster, &id).await;
        assert_eq!(
            *params(&stored),
            expected,
            "case {case:?}: DescribeUpdate must replay the params the append \
             recorded, got {:?}",
            params(&stored)
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the update a DELETION answers with names the certificate authority it
// takes out of the trust bundle and the signing status that authority holds in
// the cluster's state, and `DescribeUpdate` replays that same list.
// ---------------------------------------------------------------------------

/// Which of a cluster's certificate authorities a row deletes.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// A successor the caller appended, which has never signed.
    AnAppendedSuccessor,
    /// The outgoing CA an activation retired, which signed until then.
    TheRetiredOutgoingAuthority,
}

#[tokio::test]
async fn a_deletion_update_reports_the_authority_and_its_signing_status() {
    let (router, _engine) = emulator_with_engine();

    // Rows differ along which certificate authority of the pair is deleted, and so
    // along how it came to be the one that is not signing.
    let rows: Vec<(&str, &str, Target)> = vec![
        (
            "a successor the caller appended",
            "delete-params-successor",
            Target::AnAppendedSuccessor,
        ),
        (
            "the outgoing CA an activation retired",
            "delete-params-retired",
            Target::TheRetiredOutgoingAuthority,
        ),
    ];

    for (case, cluster, target) in rows {
        let provisioned = active_cluster(&router, case, cluster).await;
        let (_, successor) = append_distributed_successor(&router, case, cluster, None).await;
        let doomed = match target {
            Target::AnAppendedSuccessor => successor,
            Target::TheRetiredOutgoingAuthority => {
                activate_and_settle(&router, case, cluster, &successor).await;
                provisioned
            }
        };

        let deleted = delete_and_settle(&router, case, cluster, &doomed).await;
        // `NOT_USED` is "trusted by the cluster ... but isn't the signer": the
        // status the deleted CA holds in state, which is the only status a CA a
        // deletion is allowed to name can hold.
        let expected = serde_json::json!([
            { "type": "CertificateAuthorityId", "value": doomed },
            { "type": "SigningStatus", "value": "NOT_USED" },
        ]);
        assert_eq!(
            *params(&deleted),
            expected,
            "case {case:?}: the deletion's update must name the CA and the signing \
             status it holds, got {:?}",
            params(&deleted)
        );

        let id = update_id(case, &deleted);
        let stored = stored_update(&router, case, cluster, &id).await;
        assert_eq!(
            *params(&stored),
            expected,
            "case {case:?}: DescribeUpdate must replay the params the deletion \
             recorded, got {:?}",
            params(&stored)
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: `scheduledEvents` is reported only for a certificate authority that is
// still awaiting its activation — never activated, neither signing nor being
// promoted — and is absent for every certificate authority that has been
// activated; when it is reported, both instants are computed from the CA's own
// validity period.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn auto_activation_events_are_reported_only_while_an_authority_awaits_activation() {
    let (router, engine) = emulator_with_engine();
    let case_cluster = "sched-events";
    let provisioned = active_cluster(&router, "setup", case_cluster).await;

    // The table is the states one certificate authority of one cluster passes
    // through, read as the rotation reaches each of them: each row is
    // `(case, whether the member is reported, the CA as a read answers it)`.
    let mut rows: Vec<(&str, bool, serde_json::Value)> = Vec::new();

    let signing = describe_authority(&router, REGION, case_cluster, &provisioned).await;
    rows.push((
        "the signing CA Amazon EKS provisioned with the cluster",
        false,
        signing.body["certificateAuthority"].clone(),
    ));

    let (_, successor) =
        append_distributed_successor(&router, "setup", case_cluster, None).await;
    let awaiting = describe_authority(&router, REGION, case_cluster, &successor).await;
    rows.push((
        "a distributed successor awaiting its activation",
        true,
        awaiting.body["certificateAuthority"].clone(),
    ));

    // The promotion is held open past the settlement window, so the read below
    // lands inside it rather than racing the due instant.
    let activated = activate_authority(&router, REGION, case_cluster, &successor, None).await;
    assert_eq!(
        activated.status, 200,
        "setup: expected 200 from ActivateCertificateAuthority, got {activated:?}"
    );
    let promotion = update_id("setup", &activated);
    hold_cluster_update(
        &engine,
        REGION,
        case_cluster,
        &promotion,
        past_the_window(),
    );
    let activating = describe_authority(&router, REGION, case_cluster, &successor).await;
    assert_eq!(
        activating.body["certificateAuthority"]["signingStatus"],
        serde_json::json!("ACTIVATING"),
        "setup: the held promotion must leave the CA ACTIVATING, got {activating:?}"
    );
    rows.push((
        "a successor whose promotion is in flight",
        false,
        activating.body["certificateAuthority"].clone(),
    ));

    // Released, the promotion falls due and the clock applies it.
    hold_cluster_update(&engine, REGION, case_cluster, &promotion, SystemTime::now());
    read_until(
        "setup",
        "the promoted authority to be IN_USE",
        || describe_authority(&router, REGION, case_cluster, &successor),
        |answer| answer.body["certificateAuthority"]["signingStatus"] == serde_json::json!("IN_USE"),
    )
    .await;
    let promoted = describe_authority(&router, REGION, case_cluster, &successor).await;
    rows.push((
        "the successor the activation promoted",
        false,
        promoted.body["certificateAuthority"].clone(),
    ));
    let retired = describe_authority(&router, REGION, case_cluster, &provisioned).await;
    assert_eq!(
        retired.body["certificateAuthority"]["signingStatus"],
        serde_json::json!("NOT_USED"),
        "setup: the activation must retire the outgoing CA, got {retired:?}"
    );
    rows.push((
        "the outgoing CA the activation retired",
        false,
        retired.body["certificateAuthority"].clone(),
    ));

    for (case, reported, authority) in &rows {
        let events = &authority["scheduledEvents"];
        assert_eq!(
            !events.is_null(),
            *reported,
            "case {case:?}: expected scheduledEvents {}, got {events:?}",
            if *reported { "reported" } else { "absent" }
        );
        if !*reported {
            continue;
        }
        // "computed from its validity period": each instant is its lead before the
        // certificate's `notAfter`, and Amazon EKS may activate first and will
        // activate finally.
        let not_after = epoch(case, "validity.notAfter", &authority["validity"]["notAfter"]);
        let first = epoch(case, "scheduledEvents.firstAutoActivation", &events["firstAutoActivation"]);
        let last = epoch(case, "scheduledEvents.finalAutoActivation", &events["finalAutoActivation"]);
        assert!(
            same_instant(first, not_after - CA_FIRST_AUTO_ACTIVATION_LEAD.as_secs_f64()),
            "case {case:?}: firstAutoActivation is computed from notAfter \
             ({not_after}), got {first}"
        );
        assert!(
            same_instant(last, not_after - CA_FINAL_AUTO_ACTIVATION_LEAD.as_secs_f64()),
            "case {case:?}: finalAutoActivation is computed from notAfter \
             ({not_after}), got {last}"
        );
        assert!(
            first < last,
            "case {case:?}: Amazon EKS may activate first and will activate finally, \
             so {first} must come before {last}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: `rollbackAvailable` is true for every certificate authority of a cluster
// that trusts a second one — the dual trust period in which the cluster's signing
// can still be moved between them — and false once the bundle holds a single
// certificate authority again.
// ---------------------------------------------------------------------------

/// How a row's cluster gets back to trusting a single certificate authority.
#[derive(Debug, Clone, Copy)]
enum Closes {
    /// The rotation is completed and the outgoing CA deleted, which is the path
    /// the model describes.
    ByDeletingTheRetiredAuthority,
    /// The rotation is abandoned and the appended successor deleted, leaving the
    /// original signer alone in the bundle.
    ByDeletingTheSuccessor,
}

#[tokio::test]
async fn rollback_is_available_exactly_while_the_cluster_trusts_a_second_authority() {
    let (router, engine) = emulator_with_engine();

    // Rows differ along which certificate authority leaves the bundle, and so
    // along whether a promotion happened at all before it closed.
    let rows: Vec<(&str, &str, Closes)> = vec![
        (
            "the rotation completes and the retired CA is deleted",
            "rollback-retired",
            Closes::ByDeletingTheRetiredAuthority,
        ),
        (
            "the rotation is abandoned and the successor is deleted",
            "rollback-successor",
            Closes::ByDeletingTheSuccessor,
        ),
    ];

    for (case, cluster, closes) in rows {
        let provisioned = active_cluster(&router, case, cluster).await;

        // One certificate authority: there is no other to move the signing to.
        let alone = describe_authority(&router, REGION, cluster, &provisioned).await;
        assert_eq!(
            alone.body["certificateAuthority"]["rollbackAvailable"],
            serde_json::json!(false),
            "case {case:?}: a cluster that trusts one CA has nothing to revert to, got {:?}",
            alone.body["certificateAuthority"]["rollbackAvailable"]
        );

        // Appending a successor opens the dual trust period, and it is reported on
        // both the certificate authorities the cluster now trusts.
        let (_, successor) = append_distributed_successor(&router, case, cluster, None).await;
        for (which, authority) in [("the signer", &provisioned), ("the successor", &successor)] {
            let described = describe_authority(&router, REGION, cluster, authority).await;
            assert_eq!(
                described.body["certificateAuthority"]["rollbackAvailable"],
                serde_json::json!(true),
                "case {case:?}: with two trusted CAs a rollback is available for \
                 {which}, got {:?}",
                described.body["certificateAuthority"]["rollbackAvailable"]
            );
        }

        let doomed = match closes {
            Closes::ByDeletingTheSuccessor => successor,
            Closes::ByDeletingTheRetiredAuthority => {
                // Held open, the promotion is one every call finds still running:
                // the dual trust period does not close because a rotation is in
                // flight.
                let activated =
                    activate_authority(&router, REGION, cluster, &successor, None).await;
                assert_eq!(
                    activated.status, 200,
                    "case {case:?}: expected 200 from ActivateCertificateAuthority, got \
                     {activated:?}"
                );
                let promotion = update_id(case, &activated);
                hold_cluster_update(&engine, REGION, cluster, &promotion, past_the_window());
                let activating = describe_authority(&router, REGION, cluster, &successor).await;
                assert_eq!(
                    activating.body["certificateAuthority"]["rollbackAvailable"],
                    serde_json::json!(true),
                    "case {case:?}: a rollback is available while the promotion runs, got {:?}",
                    activating.body["certificateAuthority"]["rollbackAvailable"]
                );
                hold_cluster_update(&engine, REGION, cluster, &promotion, SystemTime::now());
                read_until(
                    case,
                    "the promoted authority to be IN_USE",
                    || describe_authority(&router, REGION, cluster, &successor),
                    |answer| {
                        answer.body["certificateAuthority"]["signingStatus"]
                            == serde_json::json!("IN_USE")
                    },
                )
                .await;
                cluster_settled(&router, case, cluster).await;
                // Both are still trusted, so the revert the model describes is
                // still available — to the outgoing CA and from the new signer.
                for (which, authority) in
                    [("the retired CA", &provisioned), ("the new signer", &successor)]
                {
                    let described = describe_authority(&router, REGION, cluster, authority).await;
                    assert_eq!(
                        described.body["certificateAuthority"]["rollbackAvailable"],
                        serde_json::json!(true),
                        "case {case:?}: after the activation a revert is still available \
                         for {which}, got {:?}",
                        described.body["certificateAuthority"]["rollbackAvailable"]
                    );
                }
                provisioned.clone()
            }
        };

        // The deletion closes the period: once the bundle holds one certificate
        // authority again there is nothing to move the signing to.
        delete_and_settle(&router, case, cluster, &doomed).await;
        let remaining = signer_of(&router, case, cluster).await;
        let closed = describe_authority(&router, REGION, cluster, &remaining).await;
        assert_eq!(
            closed.body["certificateAuthority"]["rollbackAvailable"],
            serde_json::json!(false),
            "case {case:?}: with the bundle back to one CA no rollback is available, got {:?}",
            closed.body["certificateAuthority"]["rollbackAvailable"]
        );
        // And reading again does not move anything on.
        let twice = describe_authority(&router, REGION, cluster, &remaining).await;
        assert_eq!(
            twice.body["certificateAuthority"], closed.body["certificateAuthority"],
            "case {case:?}: a second read must answer identically"
        );
    }
}
