// SPDX-License-Identifier: CC0-1.0

//! Which procurement portals this service SERVES, driven end to end over its wire
//! (`POST /` with `X-Amz-Target: Invoicing.<OperationName>` and an awsJson1_0 body) through
//! the same `MultiServiceRouter` the production router mounts, on the harness
//! `refused_procurement_portal_writes` already carries for this plane.
//!
//! RULE under test: **the `ProcurementPortalName` value set is the service's whole set of
//! supported values — every value of it is accepted wherever a request names a portal,
//! every value outside it is refused HTTP 400 `ValidationException` whose message advertises
//! that same set in the order the service declares it, and the catalog the service reports
//! holds exactly one portal per value that NAMES a portal.** So the set a caller is told
//! about, the set a write accepts and the set a read reports are one set.
//!
//! `portal_value_set_advertised.rs` asserts the CORRESPONDENCE between the advertised set
//! and the accepted set without naming a value; this suite pins WHICH set that is, which a
//! self-referential assertion cannot catch — a set narrowed on both sides at once keeps the
//! correspondence and still refuses portals AWS onboards. The set is the one the model
//! snapshot declares (`smithy_query(query="shape", shape="ProcurementPortalName")`).
//!
//! The rows span what the rule generalises over: for the refused half, the FORM of a value
//! outside the set (a portal product nothing declares, a served value in another case, and a
//! served value with a suffix); for the accepted half, EVERY value of the set.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_invoicing_invoicing::ops::types::{
    PROCUREMENT_PORTAL_NAMES, PROCUREMENT_PORTAL_NAME_VALUES,
    PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL,
};

use crate::refused_procurement_portal_writes::{
    arn_of, call, emulator_with_engine, error_code, get_preference, minimal_create,
    minimal_custom_create,
};

/// Every value this service supports, in the order a refusal advertises them: the
/// declaration order of the `ProcurementPortalName` enum the create's input is rendered
/// from (`smithy_query(query="shape", shape="ProcurementPortalName")`), which is what the
/// front door lists when a request names a value outside the set.
///
/// The ORDER is stated here because a rendered value set carries none, so a refreshed
/// snapshot that reorders the enum fails on this constant rather than in
/// `src/ops/types/procurement_portal_value_set.rs`; which SET it is, is pinned against
/// [`PROCUREMENT_PORTAL_NAME_VALUES`] by the catalog test below.
const SUPPORTED_PORTALS: &[&str] = &[
    "SAP_BUSINESS_NETWORK",
    "COUPA",
    "JAGGAER",
    "ZIP",
    "CUSTOM",
];

/// The member a refusal of this input names, as the wire spells it: the lowerCamelCase form
/// of the modelled member name.
const WIRE_MEMBER: &str = "procurementPortalName";

/// The code a request refused for a value outside a modelled set carries
/// (`smithy_query(query="operation",operation="CreateProcurementPortalPreference")`:
/// `ValidationException`, `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The text a refusal of this plane carries.
fn refusal_text(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The whole sentence a request carrying one value outside this set is refused with.
fn value_set_refusal(member: &str, portals: &[&str]) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must satisfy enum value set: [{}]",
        portals.join(", ")
    )
}

#[tokio::test]
async fn a_value_outside_the_set_advertises_every_supported_portal() {
    let (router, _engine) = emulator_with_engine();
    let expected = value_set_refusal(WIRE_MEMBER, SUPPORTED_PORTALS);

    // Rows: the forms a value outside the set takes. Each is refused with the SAME
    // advertised set, so what the message states is the service's set rather than anything
    // about the value it refused.
    for (index, rejected) in ["NOT_A_REAL_PORTAL", "zip", "JAGGAER_TEST", "ARIBA"]
        .into_iter()
        .enumerate()
    {
        let case = format!("ProcurementPortalName={rejected:?}");
        let (status, body) = call(
            &router,
            "CreateProcurementPortalPreference",
            &minimal_create(
                rejected,
                &format!("outside-{index}-buyer"),
                &format!("outside-{index}-supplier"),
            ),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for a value outside the set, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {body}"
        );
        let message = refusal_text(&body);
        assert_eq!(
            message, expected,
            "case {case}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn every_supported_portal_is_accepted_and_read_back() {
    let (router, _engine) = emulator_with_engine();

    // Rows: every value the set holds, each created under its own identities so the row
    // turns on the value alone, and each read back through the implemented reader. The one
    // value that names NO portal states the members its own documentation states
    // differently, which is what `minimal_custom_create` carries.
    for (index, portal) in SUPPORTED_PORTALS.iter().enumerate() {
        let request = if *portal == PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL {
            minimal_custom_create(
                &format!("supported-{index}-buyer"),
                &format!("supported-{index}-supplier"),
            )
        } else {
            minimal_create(
                portal,
                &format!("supported-{index}-buyer"),
                &format!("supported-{index}-supplier"),
            )
        };
        let (status, created) =
            call(&router, "CreateProcurementPortalPreference", &request).await;
        assert_eq!(
            status, 200,
            "case {portal}: expected a supported portal to be accepted, got {status} {created}"
        );
        let preference = get_preference(&router, &arn_of(&created)).await;
        assert_eq!(
            preference.get("ProcurementPortalName").and_then(Value::as_str),
            Some(*portal),
            "case {portal}: expected the preference to report the portal it was created \
             for, got {preference}"
        );
    }
}

#[tokio::test]
async fn the_reported_catalog_holds_one_portal_per_supported_value() {
    let (router, _engine) = emulator_with_engine();
    let (status, listed) = call(&router, "ListProcurementPortals", &json!({})).await;
    assert_eq!(
        status, 200,
        "expected the portal catalog to read, got {status} {listed}"
    );
    let entries = listed["ProcurementPortals"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a list of portals in {listed}"));
    let reported: BTreeSet<String> = entries
        .iter()
        .map(|portal| {
            portal
                .get("PortalName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    // The catalog holds one entry per supported value that NAMES a portal: the value that
    // names none is not a portal for the catalog to report.
    let supported: BTreeSet<String> = SUPPORTED_PORTALS
        .iter()
        .filter(|portal| **portal != PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL)
        .map(|portal| (*portal).to_string())
        .collect();
    assert_eq!(
        reported, supported,
        "expected the catalog to report one portal per supported value, got {reported:?}"
    );
    assert_eq!(
        entries.len(),
        supported.len(),
        "expected no portal reported twice, got {listed}"
    );

    // The value-set constants every other suite of this crate reads its rows from hold that
    // same set, so no layer of this service serves a value the refusal does not advertise
    // or refuses one it does.
    let declared: BTreeSet<String> = PROCUREMENT_PORTAL_NAME_VALUES
        .iter()
        .map(|portal| (*portal).to_string())
        .collect();
    let stated: BTreeSet<String> = SUPPORTED_PORTALS
        .iter()
        .map(|portal| (*portal).to_string())
        .collect();
    assert_eq!(
        declared, stated,
        "expected the declared value set to be the supported one, got {declared:?}"
    );
    let portals: BTreeSet<String> = PROCUREMENT_PORTAL_NAMES
        .iter()
        .map(|portal| (*portal).to_string())
        .collect();
    assert_eq!(
        portals, supported,
        "expected the crate's portal list to be the catalog's, got {portals:?}"
    );
}
