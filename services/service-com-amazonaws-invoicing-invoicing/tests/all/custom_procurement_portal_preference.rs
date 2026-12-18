// SPDX-License-Identifier: CC0-1.0

//! The procurement portal preference that names NO portal, and the contact rule every
//! preference follows, driven end to end over this service's wire (`POST /` with
//! `X-Amz-Target: Invoicing.<OperationName>` and an awsJson1_0 body) through the same
//! `MultiServiceRouter` the production router mounts, on the harness
//! `refused_procurement_portal_writes` already carries for this plane.
//!
//! RULE 1 — **a member the model documents as unsupported for a value of
//! `ProcurementPortalName` is refused with the modelled `ValidationException` (HTTP 400)
//! when a write of a preference naming that value states it, and accepted for every value
//! it does not say that about.** `CUSTOM` asks for "an Amazon EventBridge event for each
//! matching e-invoice instead of delivering e-invoices to a procurement portal", so the
//! members that configure a portal CONNECTION have nothing to be about: the shared secret,
//! the instance endpoint and the test environment are each "Not supported for a `CUSTOM`
//! preference", purchase order retrieval "Must be `false`" for one, and the delivery
//! configuration's own members say the same of attachment types, of the
//! `AWS_REQUEST_FOR_PAYMENT` document type wherever it is named, and of the
//! `TEST_ENV_REPLAY_TEST` connection test (`smithy_query(query="shape",
//! shape="CreateProcurementPortalPreferenceRequest,PutProcurementPortalPreferenceRequest,EinvoiceDeliveryPreference")`).
//! Each is a combination of two members no modelled constraint can express, so the boundary
//! validator passes it and the refusal is the service's own.
//!
//! RULE 2 — **`Contacts`: "specify exactly one contact when `EinvoiceDeliveryEnabled` or
//! `PurchaseOrderRetrievalEnabled` is `true`, for every procurement portal except `CUSTOM`.
//! For a `CUSTOM` preference, omit this member"**, and such a preference reports the empty
//! list (`ProcurementPortalPreference$Contacts`: "This list is empty for a `CUSTOM`
//! preference"). The member's own `@length(min: 0, max: 1)` admits an empty list and an
//! absent member either way, so this too is the service's own refusal.
//!
//! RULE 3 — **a protocol a write states is one of `Protocol`'s declared values, and the
//! preference reports the one it stated**: the model declares `CXML` ("for every
//! procurement portal other than Zip") and `UBL` ("only for Zip"), so a write naming either
//! is accepted and read back.
//!
//! Each rule is a TABLE: rule 1 over every member the model says a `CUSTOM` preference does
//! not support, each driven through BOTH writes and contrasted with a portal preference
//! that states exactly the same member; rule 2 over the portal and the non-portal value,
//! each enable flag, and the member stated as one contact, as an empty list and omitted;
//! rule 3 over every value `Protocol` declares.

use serde_json::{json, Value};

use service_com_amazonaws_invoicing_invoicing::ops::types::{
    PROCUREMENT_PORTAL_NAMES, PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL, PROTOCOL_VALUES,
};

use crate::refused_procurement_portal_writes::{
    arn_of, call, emulator_with_engine, error_code, get_preference, minimal_create,
    minimal_custom_create, ok,
};

/// The code a write of this plane is refused with for a combination the model excludes
/// (`smithy_query(query="operation",
/// operation="CreateProcurementPortalPreference,PutProcurementPortalPreference")`:
/// `ValidationException`, `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The key every refusal of the procurement-portal-preference plane carries its
/// explanatory text under.
const PORTAL_PLANE_KEY: &str = "Message";

/// A portal the service connects to, to contrast a `CUSTOM` preference with: the first
/// value of `ProcurementPortalName` that NAMES a portal.
fn a_portal() -> &'static str {
    PROCUREMENT_PORTAL_NAMES
        .first()
        .copied()
        .expect("the model declares at least one procurement portal")
}

/// The explanatory text of a refusal of this plane.
fn refusal_text(body: &Value) -> String {
    body.get(PORTAL_PLANE_KEY)
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One contact, the single element `Contacts` admits.
fn one_contact() -> Value {
    json!([{"Name": "Portal Administrator", "Email": "portal.admin@example.com"}])
}

/// An `EinvoiceDeliveryPreference` with every member the shape requires
/// (`smithy_query(query="shape", shape="EinvoiceDeliveryPreference")`) and none of the ones
/// a `CUSTOM` preference does not support.
fn plain_delivery_preference() -> Value {
    json!({
        "EinvoiceDeliveryDocumentTypes": ["AWS_CLOUD_INVOICE"],
        "Protocol": "CXML",
        "PurchaseOrderDataSources": [{
            "EinvoiceDeliveryDocumentType": "AWS_CLOUD_INVOICE",
            "PurchaseOrderDataSourceType": "PURCHASE_ORDER_NOT_REQUIRED",
        }],
        "ConnectionTestingMethod": "PROD_ENV_DOLLAR_TEST",
        // A `Timestamp`, which awsJson1_0 carries as epoch seconds.
        "EinvoiceDeliveryActivationDate": 1_767_225_600_u64,
    })
}

/// [`plain_delivery_preference`] with one member replaced.
fn delivery_preference_with(member: &str, value: Value) -> Value {
    let mut preference = plain_delivery_preference();
    preference[member] = value;
    preference
}

/// A `TestEnvPreferenceInput` with every member it requires.
fn test_env_preference() -> Value {
    json!({
        "BuyerDomain": "NetworkID",
        "BuyerIdentifier": "AN01234567890",
        "SupplierDomain": "NetworkID",
        "SupplierIdentifier": "AN09876543210",
    })
}

/// One member the model documents as unsupported for a preference that names no portal.
#[derive(Debug)]
struct UnsupportedRow {
    case: &'static str,
    /// The member of the REQUEST the row states, and what it states in it. A member of the
    /// delivery configuration is stated by setting that whole configuration.
    request_member: &'static str,
    value: Value,
    /// The member a refusal of such a preference names.
    refused_member: &'static str,
}

/// Every member the model says a preference naming no portal does not support: the three
/// that configure the portal connection, the purchase-order flag that has to be false, and
/// the four statements the delivery configuration's own members carry.
fn unsupported_rows() -> Vec<UnsupportedRow> {
    vec![
        UnsupportedRow {
            case: "the portal's shared secret",
            request_member: "ProcurementPortalSharedSecret",
            value: json!("portal-shared-secret"),
            refused_member: "ProcurementPortalSharedSecret",
        },
        UnsupportedRow {
            case: "the portal's instance endpoint",
            request_member: "ProcurementPortalInstanceEndpoint",
            value: json!("https://portal.example.com/cxml"),
            refused_member: "ProcurementPortalInstanceEndpoint",
        },
        UnsupportedRow {
            case: "the test environment",
            request_member: "TestEnvPreference",
            value: test_env_preference(),
            refused_member: "TestEnvPreference",
        },
        UnsupportedRow {
            case: "purchase order retrieval enabled",
            request_member: "PurchaseOrderRetrievalEnabled",
            value: json!(true),
            refused_member: "PurchaseOrderRetrievalEnabled",
        },
        UnsupportedRow {
            case: "delivery attachment types",
            request_member: "EinvoiceDeliveryPreference",
            value: delivery_preference_with(
                "EinvoiceDeliveryAttachmentTypes",
                json!(["INVOICE_PDF"]),
            ),
            refused_member: "EinvoiceDeliveryAttachmentTypes",
        },
        UnsupportedRow {
            case: "a request-for-payment document type",
            request_member: "EinvoiceDeliveryPreference",
            value: delivery_preference_with(
                "EinvoiceDeliveryDocumentTypes",
                json!(["AWS_CLOUD_INVOICE", "AWS_REQUEST_FOR_PAYMENT"]),
            ),
            refused_member: "EinvoiceDeliveryDocumentTypes",
        },
        UnsupportedRow {
            case: "a request-for-payment purchase order data source",
            request_member: "EinvoiceDeliveryPreference",
            value: delivery_preference_with(
                "PurchaseOrderDataSources",
                json!([{
                    "EinvoiceDeliveryDocumentType": "AWS_REQUEST_FOR_PAYMENT",
                    "PurchaseOrderDataSourceType": "PURCHASE_ORDER_NOT_REQUIRED",
                }]),
            ),
            refused_member: "PurchaseOrderDataSources",
        },
        UnsupportedRow {
            case: "the test-environment connection test",
            request_member: "EinvoiceDeliveryPreference",
            value: delivery_preference_with(
                "ConnectionTestingMethod",
                json!("TEST_ENV_REPLAY_TEST"),
            ),
            refused_member: "ConnectionTestingMethod",
        },
    ]
}

/// A `PutProcurementPortalPreference` request for `arn`, restating the two flags the
/// operation marks required as the preference holds them.
fn put_request(arn: &str, purchase_order_retrieval_enabled: bool) -> Value {
    json!({
        "ProcurementPortalPreferenceArn": arn,
        "EinvoiceDeliveryEnabled": true,
        "PurchaseOrderRetrievalEnabled": purchase_order_retrieval_enabled,
    })
}

/// RULE 1, through BOTH writes: every member the model says a preference naming no portal
/// does not support is refused with the modelled 400 naming that member, while a preference
/// naming a PORTAL — which the model says nothing of the kind about — accepts exactly the
/// same member.
#[tokio::test]
async fn a_preference_that_names_no_portal_refuses_the_members_it_does_not_support() {
    for (index, row) in unsupported_rows().iter().enumerate() {
        // One emulator per row: each row creates preferences of its own, so a conflicting
        // identity never stands in for the rule's answer.
        let (router, _engine) = emulator_with_engine();
        let case = row.case;

        // THE CREATE, which states the portal value on its own input.
        let mut created = minimal_custom_create(
            &format!("custom-create-buyer-{index}"),
            &format!("custom-create-supplier-{index}"),
        );
        created[row.request_member] = row.value.clone();
        let (status, body) = call(&router, "CreateProcurementPortalPreference", &created).await;
        assert_eq!(
            status, 400,
            "case {case}: the create expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case}: the create expected {VALIDATION_EXCEPTION}, got {body}"
        );
        let text = refusal_text(&body);
        assert!(
            text.contains(row.refused_member)
                && text.contains(PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL),
            "case {case}: the refusal must name the member it refuses and the value it \
             refuses it for, got {text:?}"
        );

        // THE UPDATE, which reads the portal value off the STORED preference.
        let baseline = arn_of(
            &ok(
                &router,
                "CreateProcurementPortalPreference",
                &minimal_custom_create(
                    &format!("custom-put-buyer-{index}"),
                    &format!("custom-put-supplier-{index}"),
                ),
            )
            .await,
        );
        let before = get_preference(&router, &baseline).await;
        let mut update = put_request(&baseline, false);
        update[row.request_member] = row.value.clone();
        let (status, body) = call(&router, "PutProcurementPortalPreference", &update).await;
        assert_eq!(
            status, 400,
            "case {case}: the update expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case}: the update expected {VALIDATION_EXCEPTION}, got {body}"
        );
        let after = get_preference(&router, &baseline).await;
        assert_eq!(
            after, before,
            "case {case}: a refused update writes nothing, so the preference must still \
             report what its create left, got {after}"
        );

        // The CONTRAST: the same member, stated for a preference that names a portal, is
        // accepted — so what the refusal is about is the value the preference names, not
        // the member.
        let portal = a_portal();
        let mut created = minimal_create(
            portal,
            &format!("portal-create-buyer-{index}"),
            &format!("portal-create-supplier-{index}"),
        );
        created[row.request_member] = row.value.clone();
        let (status, body) = call(&router, "CreateProcurementPortalPreference", &created).await;
        assert_eq!(
            status, 200,
            "case {case}: a portal preference stating the same member expected HTTP 200, \
             got {status} {body}"
        );
    }
}

/// One row of the contact table.
#[derive(Debug)]
struct ContactRow {
    case: &'static str,
    /// The value of `ProcurementPortalName` the preference names.
    portal: &'static str,
    /// `Contacts` as the request states it, or `None` for a request that omits it.
    contacts: Option<Value>,
    /// The two plane flags the request states.
    einvoice_delivery_enabled: bool,
    purchase_order_retrieval_enabled: bool,
    /// Whether the create is refused.
    refused: bool,
}

/// Every combination the contact rule reads: the value that names no portal and a value
/// that names one, each enable flag, and the member stated as one contact, as an empty list
/// and omitted.
fn contact_rows(portal: &'static str) -> Vec<ContactRow> {
    vec![
        ContactRow {
            case: "no portal, no contact",
            portal: PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL,
            contacts: None,
            einvoice_delivery_enabled: true,
            purchase_order_retrieval_enabled: false,
            refused: false,
        },
        ContactRow {
            case: "no portal, an empty contact list",
            portal: PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL,
            contacts: Some(json!([])),
            einvoice_delivery_enabled: true,
            purchase_order_retrieval_enabled: false,
            refused: false,
        },
        ContactRow {
            case: "no portal, one contact",
            portal: PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL,
            contacts: Some(one_contact()),
            einvoice_delivery_enabled: true,
            purchase_order_retrieval_enabled: false,
            refused: true,
        },
        ContactRow {
            case: "no portal, one contact, both planes disabled",
            portal: PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL,
            contacts: Some(one_contact()),
            einvoice_delivery_enabled: false,
            purchase_order_retrieval_enabled: false,
            refused: true,
        },
        ContactRow {
            case: "a portal, one contact, e-invoice delivery enabled",
            portal,
            contacts: Some(one_contact()),
            einvoice_delivery_enabled: true,
            purchase_order_retrieval_enabled: false,
            refused: false,
        },
        ContactRow {
            case: "a portal, one contact, purchase order retrieval enabled",
            portal,
            contacts: Some(one_contact()),
            einvoice_delivery_enabled: false,
            purchase_order_retrieval_enabled: true,
            refused: false,
        },
        ContactRow {
            case: "a portal, no contact, e-invoice delivery enabled",
            portal,
            contacts: None,
            einvoice_delivery_enabled: true,
            purchase_order_retrieval_enabled: false,
            refused: true,
        },
        ContactRow {
            case: "a portal, no contact, purchase order retrieval enabled",
            portal,
            contacts: None,
            einvoice_delivery_enabled: false,
            purchase_order_retrieval_enabled: true,
            refused: true,
        },
        ContactRow {
            case: "a portal, an empty contact list, both planes enabled",
            portal,
            contacts: Some(json!([])),
            einvoice_delivery_enabled: true,
            purchase_order_retrieval_enabled: true,
            refused: true,
        },
        ContactRow {
            case: "a portal, no contact, both planes disabled",
            portal,
            contacts: None,
            einvoice_delivery_enabled: false,
            purchase_order_retrieval_enabled: false,
            refused: false,
        },
        ContactRow {
            case: "a portal, an empty contact list, both planes disabled",
            portal,
            contacts: Some(json!([])),
            einvoice_delivery_enabled: false,
            purchase_order_retrieval_enabled: false,
            refused: false,
        },
    ]
}

/// RULE 2 on the create: the contacts a write leaves on a preference are exactly one while
/// either plane is enabled for a preference naming a portal, none at all for one naming no
/// portal, and a write leaving any other list is refused with the modelled 400 naming the
/// member.
#[tokio::test]
async fn the_contacts_a_preference_holds_follow_its_portal_and_its_enabled_planes() {
    let (router, _engine) = emulator_with_engine();
    let portal = a_portal();

    for (index, row) in contact_rows(portal).iter().enumerate() {
        let case = row.case;
        let mut request = json!({
            "ProcurementPortalName": row.portal,
            "BuyerDomain": "NetworkID",
            "BuyerIdentifier": format!("contacts-{index}-buyer"),
            "SupplierDomain": "NetworkID",
            "SupplierIdentifier": format!("contacts-{index}-supplier"),
            "EinvoiceDeliveryEnabled": row.einvoice_delivery_enabled,
            "PurchaseOrderRetrievalEnabled": row.purchase_order_retrieval_enabled,
        });
        if let Some(contacts) = row.contacts.clone() {
            request["Contacts"] = contacts;
        }
        let (status, body) = call(&router, "CreateProcurementPortalPreference", &request).await;
        let expected_status = if row.refused { 400 } else { 200 };
        assert_eq!(
            status, expected_status,
            "case {case}: expected HTTP {expected_status}, got {status} {body}"
        );
        if row.refused {
            assert_eq!(
                error_code(&body),
                VALIDATION_EXCEPTION,
                "case {case}: expected {VALIDATION_EXCEPTION}, got {body}"
            );
            let text = refusal_text(&body);
            assert!(
                text.contains("Contacts"),
                "case {case}: the refusal must name the member it refuses, got {text:?}"
            );
            continue;
        }

        // Accepted: what the preference reports is the list the rule leaves it holding —
        // the empty list for a preference naming no portal, whatever the request stated.
        let preference = get_preference(&router, &arn_of(&body)).await;
        let reported = preference.get("Contacts").cloned();
        let expected = if row.portal == PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL {
            Some(json!([]))
        } else {
            row.contacts.clone()
        };
        assert_eq!(
            reported, expected,
            "case {case}: expected the preference to report {expected:?}, got {reported:?}"
        );
    }
}

/// RULE 2 on the update: the rule is about the list the write LEAVES on the preference, so
/// an update that omits the member keeps the one contact its create stored and is accepted,
/// while one that states an empty list for an enabled plane is refused and writes nothing.
#[tokio::test]
async fn an_update_is_read_against_the_contacts_it_leaves_on_the_preference() {
    let (router, _engine) = emulator_with_engine();
    let portal = a_portal();

    let arn = arn_of(
        &ok(
            &router,
            "CreateProcurementPortalPreference",
            &minimal_create(portal, "contacts-put-buyer", "contacts-put-supplier"),
        )
        .await,
    );
    let before = get_preference(&router, &arn).await;

    let (status, body) = call(
        &router,
        "PutProcurementPortalPreference",
        &put_request(&arn, true),
    )
    .await;
    assert_eq!(
        status, 200,
        "case an update that omits Contacts: expected HTTP 200, got {status} {body}"
    );
    let after = get_preference(&router, &arn).await;
    assert_eq!(
        after.get("Contacts"),
        before.get("Contacts"),
        "case an update that omits Contacts: expected the stored list to stay, got {after}"
    );

    let mut emptied = put_request(&arn, true);
    emptied["Contacts"] = json!([]);
    let (status, body) = call(&router, "PutProcurementPortalPreference", &emptied).await;
    assert_eq!(
        status, 400,
        "case an update that empties Contacts: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        VALIDATION_EXCEPTION,
        "case an update that empties Contacts: expected {VALIDATION_EXCEPTION}, got {body}"
    );
    let after = get_preference(&router, &arn).await;
    assert_eq!(
        after.get("Contacts"),
        before.get("Contacts"),
        "case an update that empties Contacts: a refused update writes nothing, got {after}"
    );
}

/// RULE 3: every value `Protocol` declares is accepted on a write's delivery configuration
/// and reported back by the reader — including the one the model names for Zip, which the
/// portals of this service are the reason the whole set is served.
#[tokio::test]
async fn every_declared_delivery_protocol_is_accepted_and_read_back() {
    let (router, _engine) = emulator_with_engine();
    let portal = a_portal();

    for (index, protocol) in PROTOCOL_VALUES.iter().enumerate() {
        let mut request = minimal_create(
            portal,
            &format!("protocol-{index}-buyer"),
            &format!("protocol-{index}-supplier"),
        );
        request["EinvoiceDeliveryPreference"] =
            delivery_preference_with("Protocol", json!(protocol));
        let (status, body) = call(&router, "CreateProcurementPortalPreference", &request).await;
        assert_eq!(
            status, 200,
            "case {protocol}: expected a declared protocol to be accepted, got {status} {body}"
        );
        let preference = get_preference(&router, &arn_of(&body)).await;
        assert_eq!(
            preference
                .get("EinvoiceDeliveryPreference")
                .and_then(|delivery| delivery.get("Protocol"))
                .and_then(Value::as_str),
            Some(*protocol),
            "case {protocol}: expected the preference to report the protocol it was created \
             with, got {preference}"
        );
    }

    // A value the enum does not declare is refused by the boundary, so the set a write
    // admits is the set the model declares and nothing besides.
    let mut request = minimal_create(portal, "protocol-outside-buyer", "protocol-outside-supplier");
    request["EinvoiceDeliveryPreference"] = delivery_preference_with("Protocol", json!("EDIFACT"));
    let (status, body) = call(&router, "CreateProcurementPortalPreference", &request).await;
    assert_eq!(
        status, 400,
        "case EDIFACT: expected HTTP 400 for a value outside the set, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        VALIDATION_EXCEPTION,
        "case EDIFACT: expected {VALIDATION_EXCEPTION}, got {body}"
    );
}
