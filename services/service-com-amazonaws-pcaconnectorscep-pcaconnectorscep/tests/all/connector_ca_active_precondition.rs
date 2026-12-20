// SPDX-License-Identifier: CC0-1.0

//! Whether the private CA a create links is IN SERVICE is an OUTCOME of the connector's
//! creation, not a precondition of the call.
//!
//! The RULE these cases assert, over a table rather than one recorded request: a resource a
//! create only REFERENCES, which the service that owns it HOLDS but reports in a status it
//! cannot be used from, is resolved — so the call is accepted (HTTP 202), the connector starts
//! `CREATING`, and the creation lands in `FAILED` carrying the `ConnectorStatusReason` the
//! model declares for that condition. Only a reference that resolves to NOTHING is refused at
//! the call, there being no resource to report an outcome about.
//!
//! What the model says: `CreateConnector`'s modelled success is HTTP 202 and `ConnectorStatus`
//! carries `CREATING`, so the creation is asynchronous; `Connector$StatusReason` is
//! "Information about why connector creation failed, if status is `FAILED`" (smithy_query
//! shape=Connector member=StatusReason) over an enum that declares `PRIVATECA_INVALID_STATE`
//! beside the other reasons a reference could not be served (smithy_query
//! shape=ConnectorStatusReason) — a value only a connector that was created and then failed
//! can report.
//!
//! So this suite mounts Private CA beside this service on ONE engine — what the assembled
//! emulator does — and builds every CA through that service's own front door, asking it for
//! the status each row rests on rather than assuming it.
//!
//! Rows differ along what the rule generalises over: which status of Private CA's own
//! catalogue the CA is in (still being created, waiting for its certificate, in service,
//! disabled again, deleted), how it got there, the Region the CA and the connector live in,
//! and whether the request also restricts the connector to a VPC endpoint.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

use service_com_amazonaws_acmpca_acmprivateca::state as pca;

/// The Region most cases are signed for — not the emulator default, so nothing can pass by a
/// hardcoded default.
const REGION: &str = "eu-west-2";

/// A second Region this emulator also serves, so the rule is not one Region's.
const OTHER_REGION: &str = "ap-northeast-1";

/// The status a freshly created connector is in until its transition comes due.
const STATUS_CREATING: &str = scep::state::STATUS_CREATING;
/// The settled status of a connector whose references all resolved to something servable.
const STATUS_ACTIVE: &str = scep::state::STATUS_ACTIVE;
/// The settled status of a connector whose creation did not come up.
const STATUS_FAILED: &str = scep::state::STATUS_FAILED;

/// The `ConnectorStatusReason` the model declares for a private CA the owning service holds in
/// a status it cannot be used from.
const REASON_INVALID_STATE: &str = scep::state::REASON_PRIVATECA_INVALID_STATE;

/// Every value the model declares for `ConnectorStatusReason`, so a row's expectation is
/// checked to be a value the wire enum accepts and not a string of this suite's own
/// (smithy_query shape=ConnectorStatusReason).
const CONNECTOR_STATUS_REASON_VALUES: &[&str] =
    scep::ops::types::shared_types::CONNECTOR_STATUS_REASON_VALUES;

/// An emulator holding this service AND Amazon Web Services Private CA over one shared
/// engine, which is what the assembled emulator mounts.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about these services' behaviour.
    router.set_request_authentication(false);
    router.register_service(scep::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_acmpca_acmprivateca::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// One `CreateConnector` call for `ca_arn`, signed for `region`, optionally restricted to a
/// VPC endpoint.
async fn create_connector(
    router: &MultiServiceRouter,
    region: &str,
    ca_arn: &str,
    vpc_endpoint_id: Option<&str>,
) -> harness::Answer {
    let mut request = json!({ "CertificateAuthorityArn": ca_arn });
    if let Some(vpce) = vpc_endpoint_id {
        request["VpcEndpointId"] = json!(vpce);
    }
    harness::call(router, region, "POST", "/connectors", Some(request)).await
}

/// The `Connector` `GetConnector` reports for `arn` in `region`.
async fn get_connector(router: &MultiServiceRouter, region: &str, arn: &str) -> harness::Answer {
    harness::call(
        router,
        region,
        "GET",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

/// How many connectors of `region` name `ca_arn` — read through `ListConnectors`, so a claim
/// about what the create left behind rests on what this service reports rather than on its
/// store.
async fn connectors_for(router: &MultiServiceRouter, region: &str, ca_arn: &str) -> usize {
    let listed = harness::call(router, region, "GET", "/connectors", None).await;
    listed.body["Connectors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["CertificateAuthorityArn"] == json!(ca_arn))
        .count()
}

/// Drive one row: create the connector, check the call was ACCEPTED, that the connector is
/// still provisioning before its transition comes due, and what the creation lands in once it
/// has. `reason` is the `ConnectorStatusReason` the row expects, `None` for a creation that
/// comes up. Answers the connector's ARN.
async fn assert_settles(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    region: &str,
    ca_arn: &str,
    vpc_endpoint_id: Option<&str>,
    reason: Option<&str>,
) -> String {
    let expected_status = if reason.is_some() {
        STATUS_FAILED
    } else {
        STATUS_ACTIVE
    };
    if let Some(reason) = reason {
        assert!(
            CONNECTOR_STATUS_REASON_VALUES.contains(&reason),
            "case {case:?}: {reason:?} must be a declared ConnectorStatusReason, got \
             {CONNECTOR_STATUS_REASON_VALUES:?}"
        );
    }

    let created = create_connector(router, region, ca_arn, vpc_endpoint_id).await;
    assert_eq!(
        (created.status, created.error_type.as_str()),
        (202, ""),
        "case {case:?}: the create is accepted whatever status the CA it references is in, so \
         expected 202, got {} / {:?}",
        created.status,
        created.body
    );
    let arn = created.text("ConnectorArn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: the accepted create must answer a ConnectorArn, got {:?}",
        created.body
    );

    // Before the transition is due the connector reads the same whatever its creation will
    // land in: still provisioning, with nothing said about why anything failed.
    harness::hold_pending(engine, &arn);
    let creating = get_connector(router, region, &arn).await;
    assert_eq!(
        (creating.connector("Status"), creating.connector("StatusReason")),
        (&json!(STATUS_CREATING), &Value::Null),
        "case {case:?}: a connector whose transition is not due yet is {STATUS_CREATING} with no \
         StatusReason, got {:?}",
        creating.body
    );

    harness::release_pending(engine, &arn);
    let settled = get_connector(router, region, &arn).await;
    let expected_reason = reason.map_or(Value::Null, |reason| json!(reason));
    assert_eq!(
        (settled.connector("Status"), settled.connector("StatusReason")),
        (&json!(expected_status), &expected_reason),
        "case {case:?}: expected {expected_status} with StatusReason {expected_reason:?}, got \
         {:?}",
        settled.body
    );
    // The record is the one the request asked for: the CA ARN is stored and reported exactly
    // as it was named, whatever the outcome of linking it was.
    assert_eq!(
        settled.connector("CertificateAuthorityArn"),
        &json!(ca_arn),
        "case {case:?}: the connector must carry the CA its create named, got {:?}",
        settled.body
    );
    arn
}

/// Every status Private CA reports a CA in other than `ACTIVE` makes the creation land in
/// `FAILED` carrying the reason for it, and the `ACTIVE` one brings the connector up —
/// whatever else the request carries.
#[tokio::test]
async fn a_ca_not_in_service_fails_the_creation_rather_than_refusing_the_call() {
    let (router, engine) = emulator();

    // The CAs, each built through Private CA's own API and left in a different status: one
    // waiting for its certificate, one in service, one put in service and disabled again, one
    // deleted inside its restoration period, and — created last, so no later fixture's clock
    // move settles it — one still being created.
    let pending =
        harness::pending_certificate_private_ca(&router, &engine, REGION, "scep-ca-status-pending")
            .await;
    let (active, _held) =
        harness::active_private_ca(&router, &engine, REGION, "scep-ca-status-active").await;
    let (disabled, _disabled_held) =
        harness::active_private_ca(&router, &engine, REGION, "scep-ca-status-disabled").await;
    harness::private_ca_client(&router, REGION)
        .update_certificate_authority()
        .certificate_authority_arn(&disabled)
        .status(::aws_sdk_acmpca::types::CertificateAuthorityStatus::Disabled)
        .send()
        .await
        .expect("Private CA must disable the certificate authority");
    let deleted =
        harness::pending_certificate_private_ca(&router, &engine, REGION, "scep-ca-status-deleted")
            .await;
    harness::private_ca_client(&router, REGION)
        .delete_certificate_authority()
        .certificate_authority_arn(&deleted)
        .send()
        .await
        .expect("Private CA must delete the certificate authority");
    let creating = harness::created_private_ca(&router, REGION, "scep-ca-status-creating").await;

    // The rows: the CA, whether its creation must come up, and a VPC endpoint id on some of
    // them, so the outcome is shown to be about the CA and not about the rest of the request.
    let rows: Vec<(&str, &String, bool, Option<&str>)> = vec![
        ("a CA still being created", &creating, false, None),
        ("a CA waiting for its certificate", &pending, false, None),
        ("a CA in service", &active, true, None),
        ("a CA its account disabled again", &disabled, false, None),
        (
            "a CA inside the restoration period of its delete",
            &deleted,
            false,
            None,
        ),
        (
            "a CA waiting for its certificate, restricted to a VPC endpoint",
            &pending,
            false,
            Some("vpce-0123abcd"),
        ),
        (
            "a CA in service, restricted to a VPC endpoint",
            &active,
            true,
            Some("vpce-00112233445566778"),
        ),
    ];

    // Which statuses of that service's own catalogue the rows actually rest on, so the table is
    // shown to span the class rather than one status reported five times.
    let mut statuses: BTreeSet<String> = BTreeSet::new();
    let mut connectors_created = 0usize;

    for (case, ca_arn, comes_up, vpc_endpoint_id) in rows {
        // What Private CA itself reports: the rule is about that answer, so the row's
        // expectation is checked against it rather than against how this suite built the CA.
        let reported = harness::reported_private_ca_status(&router, REGION, ca_arn).await;
        assert_eq!(
            reported == pca::STATUS_ACTIVE,
            comes_up,
            "case {case:?}: a creation comes up exactly when Private CA reports {:?}; it \
             reports {reported:?}",
            pca::STATUS_ACTIVE
        );
        statuses.insert(reported);

        let reason = if comes_up {
            None
        } else {
            Some(REASON_INVALID_STATE)
        };
        assert_settles(
            &router,
            &engine,
            case,
            REGION,
            ca_arn,
            vpc_endpoint_id,
            reason,
        )
        .await;
        connectors_created += 1;

        // The accepted create left a record behind: one connector per create this row made for
        // that CA, which is the thing a refusal would not have produced.
        let listed = connectors_for(&router, REGION, ca_arn).await;
        assert!(
            listed >= 1,
            "case {case:?}: the accepted create must register a connector for {ca_arn:?}, got \
             {listed}"
        );
    }

    assert!(
        statuses.len() >= 4,
        "the table must rest on several of Private CA's statuses, got {statuses:?}"
    );
    assert_eq!(
        connectors_for(&router, REGION, &pending).await
            + connectors_for(&router, REGION, &active).await
            + connectors_for(&router, REGION, &disabled).await
            + connectors_for(&router, REGION, &deleted).await
            + connectors_for(&router, REGION, &creating).await,
        connectors_created,
        "every row's create must be answered with a connector of its own"
    );
}

/// The outcome is decided from the CA's status at the instant of the call: the identical call
/// fails the creation while the CA is waiting for its certificate and brings it up once that
/// same CA is in service — in either Region this suite uses — and the connector that already
/// settled keeps the outcome it settled with.
#[tokio::test]
async fn the_same_request_comes_up_once_that_ca_reaches_active() {
    for (case, region) in [
        ("the Region most cases use", REGION),
        ("a second Region", OTHER_REGION),
    ] {
        let (router, engine) = emulator();
        let ca_arn =
            harness::pending_certificate_private_ca(&router, &engine, region, "scep-waited-for")
                .await;
        assert_eq!(
            harness::reported_private_ca_status(&router, region, &ca_arn).await,
            pca::STATUS_PENDING_CERTIFICATE,
            "case {case:?}: the CA must start out waiting for its certificate"
        );
        let failed = assert_settles(
            &router,
            &engine,
            case,
            region,
            &ca_arn,
            None,
            Some(REASON_INVALID_STATE),
        )
        .await;

        // That same CA is then put in service through Private CA's own procedure, and the
        // identical call is made again.
        harness::activate_private_ca(&router, &engine, region, &ca_arn).await;
        assert_eq!(
            harness::reported_private_ca_status(&router, region, &ca_arn).await,
            pca::STATUS_ACTIVE,
            "case {case:?}: the CA must now be in service"
        );
        assert_settles(&router, &engine, case, region, &ca_arn, None, None).await;

        // The connector created while that CA was not in service settled on what Private CA
        // reported at the time, and nothing re-decides it.
        let unchanged = get_connector(&router, region, &failed).await;
        assert_eq!(
            (
                unchanged.connector("Status"),
                unchanged.connector("StatusReason")
            ),
            (&json!(STATUS_FAILED), &json!(REASON_INVALID_STATE)),
            "case {case:?}: the connector that already settled keeps its outcome, got {:?}",
            unchanged.body
        );
        assert_eq!(
            connectors_for(&router, region, &ca_arn).await,
            2,
            "case {case:?}: both accepted creates must be listed, the failed one included"
        );
    }
}
