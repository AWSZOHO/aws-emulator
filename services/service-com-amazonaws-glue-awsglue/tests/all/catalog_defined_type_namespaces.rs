// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the types the Glue Data Catalog itself DEFINES: the
//! namespace-qualified asset types and form types a client cannot register, and what the
//! asset surface does with a reference to one.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: an identifier of a type this surface addresses is the type's own
//! NAME, optionally qualified by the namespace that defines it
//! (`FormTypeId`'s `^(?![\.:])([\w.]+(::))?[A-Z]\w*$`, `smithy_query shape=FormTypeId`),
//! and the unqualified half is the only spelling a client can register one under
//! (`FormTypeName`'s `^[A-Z]\w*$` and `AssetTypeName`'s
//! `^(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$` admit `\w` only, so neither admits the `:` a
//! namespace is attached with — `smithy_query shape=FormTypeName,AssetTypeName`). A
//! NAMESPACE-QUALIFIED reference therefore names a type the catalog itself defines, which
//! this surface binds no operation to register or read: it is served and stored as sent
//! rather than refused as an entity this account does not hold, a read reports the form
//! type by its name inside that namespace, and a read of an asset reports the namespace its
//! type lives in. An UNQUALIFIED reference still resolves against this account's own
//! registry, so one nothing registered is still refused.
//!
//! The suites are tables whose rows differ along what the rule generalises over: the
//! namespace (one word, a dotted one, one carrying an underscore, the catalog's own), the
//! name inside it, whether the asset type, the form type or both are qualified, and whether
//! the reference is carried by a form the asset's own put stores or by an attachment
//! written onto it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{assert_catalog_form, call, emulator, error_code, error_message, ok};

/// The `Name` every put below stores its asset under.
const PUT_NAME: &str = "Reference";

/// The form type one row registers through `PutFormType`, to stand beside the
/// catalog-defined ones: the only spelling a client can register is unqualified
/// (`FormTypeName`'s `^[A-Z]\w*$`).
const REGISTERED_FORM_TYPE: &str = "DetailsForm";

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Register the one form type this account holds, so a row addressing a qualified reference
/// is told apart from a row addressing a registered one.
async fn given_registered_form_type(router: &MultiServiceRouter) {
    ok(
        router,
        "PutFormType",
        &json!({
            "Name": REGISTERED_FORM_TYPE,
            "Schema": format!("structure {REGISTERED_FORM_TYPE} {{ note: String }}"),
        }),
    )
    .await;
}

/// Store an asset as an instance of `asset_type`, carrying one form named `form_name` whose
/// form type is `form_type` and whose content is `content`.
async fn put_asset(
    router: &MultiServiceRouter,
    identifier: &str,
    asset_type: &str,
    form_name: &str,
    form_type: &str,
    content: &str,
) -> (u16, Value) {
    call(
        router,
        "PutAsset",
        &crate::wire::written_as_reported(&json!({
            "Identifier": identifier,
            "AssetTypeId": asset_type,
            "Name": PUT_NAME,
            "Forms": { form_name: { "FormTypeId": form_type, "Content": content } },
        })),
    )
    .await
}

/// The `GetAsset` answer for `identifier`.
async fn get_asset(router: &MultiServiceRouter, identifier: &str) -> Value {
    ok(router, "GetAsset", &json!({ "Identifier": identifier })).await
}

/// One row of the namespace table: the type identifiers a write names, and the namespace and
/// form type name a read of the asset must then report.
struct Row {
    case: &'static str,
    identifier: &'static str,
    /// The `AssetTypeId` the put names the asset's type by.
    asset_type: &'static str,
    /// The name the asset's one form is keyed by, which is the client's own choice
    /// (`AssetFormKey` carries no pattern, `smithy_query shape=AssetFormKey`).
    form_name: &'static str,
    /// The `FormTypeId` that form names.
    form_type: &'static str,
    /// The `Namespace` the read must report, or `None` where the asset's type carries none.
    namespace: Option<&'static str>,
    /// The `FormTypeId` the read must report for the stored form: the form type's own name.
    reported_form_type: &'static str,
}

// ---------------------------------------------------------------------------
// A namespace-qualified reference is served, and read back by the name inside it
// ---------------------------------------------------------------------------

/// A put naming a namespace-qualified asset type and form type is SERVED and stored as sent,
/// and a read of the asset reports the namespace its type lives in beside the form type's own
/// name.
#[tokio::test]
async fn a_namespace_qualified_type_is_served_and_read_back_by_its_own_name() {
    let router = emulator();
    given_registered_form_type(&router).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a built-in reference link, asset type and form type alike",
            identifier: "reference-link",
            asset_type: "amazon::ReferenceLink",
            form_name: "ReferenceLink",
            form_type: "amazon::ReferenceLink",
            namespace: Some("amazon"),
            reported_form_type: "ReferenceLink",
        },
        Row {
            case: "the catalog's own namespace",
            identifier: "catalog-entry",
            asset_type: "catalog::Table",
            form_name: "Lineage",
            form_type: "catalog::Resource",
            namespace: Some("catalog"),
            reported_form_type: "Resource",
        },
        Row {
            case: "a namespace carrying a dot",
            identifier: "dotted-namespace",
            asset_type: "amazon.datazone::GlueTable",
            form_name: "Details",
            form_type: "amazon.datazone::AssetCommonDetailsForm",
            namespace: Some("amazon.datazone"),
            reported_form_type: "AssetCommonDetailsForm",
        },
        Row {
            case: "a namespace carrying an underscore",
            identifier: "underscored-namespace",
            asset_type: "partner_catalog::ReferenceLink",
            form_name: "Reference",
            form_type: "partner_catalog::Reference",
            namespace: Some("partner_catalog"),
            reported_form_type: "Reference",
        },
        Row {
            case: "a qualified form type under an asset type of this account's own",
            identifier: "mixed-reference",
            asset_type: "OrderAssetType",
            form_name: "ReferenceLink",
            form_type: "amazon::ReferenceLink",
            namespace: None,
            reported_form_type: "ReferenceLink",
        },
        Row {
            case: "a form type this account registered, under an unqualified asset type",
            identifier: "registered-reference",
            asset_type: "OrderAssetType",
            form_name: "Details",
            form_type: REGISTERED_FORM_TYPE,
            namespace: None,
            reported_form_type: REGISTERED_FORM_TYPE,
        },
    ];

    for row in &rows {
        let case = row.case;
        let content = format!("{{\"uri\":\"s3://bucket/{}\"}}", row.identifier);
        let (status, written) = put_asset(
            &router,
            row.identifier,
            row.asset_type,
            row.form_name,
            row.form_type,
            &content,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: the put must be served, got {status} with {written}"
        );

        // The put answers from the record it stored: its identity, the asset type as the
        // request addressed it, and the form it stored under the name the request keyed it
        // by, echoed as sent.
        assert_eq!(
            (
                written.get("Id").and_then(Value::as_str),
                written.get("Name").and_then(Value::as_str),
                written.get("AssetTypeId").and_then(Value::as_str),
            ),
            (Some(row.identifier), Some(PUT_NAME), Some(row.asset_type)),
            "case {case}: the put must report the asset it stored, got {written}"
        );
        assert!(
            written.get("CreatedAt").and_then(Value::as_f64).is_some(),
            "case {case}: the put must report CreatedAt, got {written}"
        );
        assert_eq!(
            written.pointer(&format!("/Forms/{}/FormTypeId", row.form_name)),
            Some(&json!(row.form_type)),
            "case {case}: the put must echo the form type the request named, got {written}"
        );

        // The read answers from the catalog's own record: the form type by its own name, the
        // namespace the asset's type lives in, and the type itself as the catalog holds it.
        let read = get_asset(&router, row.identifier).await;
        assert_eq!(
            read.pointer(&format!("/Forms/{}/FormTypeId", row.form_name)),
            Some(&json!(row.reported_form_type)),
            "case {case}: the read must name the form type inside its namespace, got {read}"
        );
        assert_eq!(
            read.pointer(&format!("/Forms/{}/Content", row.form_name)),
            Some(&json!(content)),
            "case {case}: the read must report the form's document, got {read}"
        );
        assert_eq!(
            read.get("Namespace").and_then(Value::as_str),
            row.namespace,
            "case {case}: expected Namespace {:?}, got {read}",
            row.namespace
        );
        assert_eq!(
            (
                read.get("AssetTypeId").and_then(Value::as_str),
                read.get("Type").and_then(Value::as_str),
            ),
            (Some(row.asset_type), Some(row.asset_type)),
            "case {case}: the read must report the asset type the catalog holds, got {read}"
        );

        // The catalog's own form stands beside the asset's own, whichever namespace the
        // asset's type lives in.
        let catalog_form = read.pointer(&format!(
            "/Forms/{}",
            service_com_amazonaws_glue_awsglue::state::CATALOG_RESOURCE_FORM_NAME
        ));
        assert_catalog_form(case, &read, catalog_form);

        // The list beside the map agrees with it about the form the asset holds.
        let listed = read
            .get("AssetForms")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: the read must report AssetForms, got {read}"));
        let own = listed
            .iter()
            .find(|entry| entry.get("FormName").and_then(Value::as_str) == Some(row.form_name))
            .unwrap_or_else(|| panic!("case {case}: AssetForms must name {}, got {read}", row.form_name));
        assert_eq!(
            own.get("FormTypeId").and_then(Value::as_str),
            Some(row.reported_form_type),
            "case {case}: AssetForms must agree with the map about the form type, got {own}"
        );

        // A read reports, it does not write: the next caller sees the same record.
        let again = get_asset(&router, row.identifier).await;
        assert_eq!(
            again, read,
            "case {case}: two reads of one asset must report one record, got {again}"
        );
    }
}

/// An ATTACHMENT carries the same kind of reference, so the same rule holds for it: a
/// namespace-qualified form type is served, and a read of the asset names that form type
/// inside its namespace.
#[tokio::test]
async fn an_attachment_takes_a_catalog_defined_form_type_too() {
    let router = emulator();
    given_registered_form_type(&router).await;
    let (status, written) = put_asset(
        &router,
        "attached-reference",
        "amazon::ReferenceLink",
        "ReferenceLink",
        "amazon::ReferenceLink",
        r#"{"uri":"s3://bucket/attached"}"#,
    )
    .await;
    assert_eq!(status, 200, "the put must be served, got {status} with {written}");

    // (case, the form type the attachment names, the form type a read must report)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("a built-in form type", "amazon::ReferenceLink", "ReferenceLink"),
        (
            "a built-in form type in a dotted namespace",
            "amazon.datazone::AssetCommonDetailsForm",
            "AssetCommonDetailsForm",
        ),
        (
            "a form type this account registered",
            REGISTERED_FORM_TYPE,
            REGISTERED_FORM_TYPE,
        ),
    ];

    for (index, (case, form_type, reported)) in rows.iter().enumerate() {
        let attachment = format!("context{index}");
        let content = format!("{{\"note\":\"{index}\"}}");
        let (status, body) = call(
            &router,
            "PutAttachment",
            &crate::wire::written_as_reported(&json!({
                "AssetIdentifier": "attached-reference",
                "AttachmentName": &attachment,
                "FormTypeId": form_type,
                "Content": &content,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: the attachment write must be served, got {status} with {body}"
        );
        assert_eq!(
            body.get("FormTypeId").and_then(Value::as_str),
            Some(*form_type),
            "case {case}: the write must echo the form type the request named, got {body}"
        );

        let read = get_asset(&router, "attached-reference").await;
        assert_eq!(
            read.pointer(&format!("/Attachments/{attachment}/FormTypeId")),
            Some(&json!(reported)),
            "case {case}: the read must name the form type inside its namespace, got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// An unqualified reference still resolves against this account's registry
// ---------------------------------------------------------------------------

/// A form type reference carrying NO namespace names a form type of this account's own
/// registry, so a write naming one nothing registered is still refused — the acceptance above
/// is the catalog's own namespaces and not a lookup that stopped happening.
#[tokio::test]
async fn an_unqualified_form_type_nothing_registered_is_still_refused() {
    let router = emulator();
    given_registered_form_type(&router).await;

    // (case, the form type the put names) — every one unqualified, so every one is looked
    // for in this account's registry, which holds only `REGISTERED_FORM_TYPE`.
    let rows: Vec<(&str, &str)> = vec![
        ("a form type nothing ever registered", "NeverRegisteredForm"),
        ("the registered form type recased", "DETAILSFORM"),
        ("the registered form type with one more character", "DetailsForms"),
    ];

    for (case, form_type) in &rows {
        let (status, body) = put_asset(
            &router,
            "unregistered-reference",
            "amazon::ReferenceLink",
            "Details",
            form_type,
            r#"{"note":"refused"}"#,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            service_com_amazonaws_glue_awsglue::state::form_type_not_found_message(form_type),
            "case {case}: expected the form type miss, got {body}"
        );

        // Nothing was stored: the refusal left no asset behind for a later read to find.
        let (status, read) = call(
            &router,
            "GetAsset",
            &json!({ "Identifier": "unregistered-reference" }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the refused put must store nothing, got {status} with {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// The glossary-term association reaches an asset of a catalog-defined type
// ---------------------------------------------------------------------------

/// An asset whose type is one the catalog defines is an asset like any other: a glossary term
/// associates with it and disassociates from it, and each answer echoes the asset it changed
/// under every member name this surface publishes it as beside the terms the asset carries
/// afterwards.
#[tokio::test]
async fn glossary_terms_associate_with_an_asset_of_a_catalog_defined_type() {
    let router = emulator();

    // (case, the asset identifier, the asset type it is an instance of)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("a built-in reference link", "linked-asset", "amazon::ReferenceLink"),
        ("a built-in type in another namespace", "dotted-asset", "amazon.datazone::GlueTable"),
        ("an asset type of this account's own", "own-asset", "OrderAssetType"),
    ];

    let glossary = ok(&router, "CreateGlossary", &json!({ "Name": "AssetGlossary" })).await;
    let glossary_id = glossary
        .get("Id")
        .and_then(Value::as_str)
        .expect("CreateGlossary must mint an Id")
        .to_string();

    for (index, (case, identifier, asset_type)) in rows.iter().enumerate() {
        let term = ok(
            &router,
            "CreateGlossaryTerm",
            &json!({ "GlossaryIdentifier": &glossary_id, "Name": format!("Term{index}") }),
        )
        .await;
        let term_id = term
            .get("Id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: CreateGlossaryTerm must mint an Id, got {term}"))
            .to_string();

        let (status, written) = put_asset(
            &router,
            identifier,
            asset_type,
            "ReferenceLink",
            "amazon::ReferenceLink",
            r#"{"uri":"s3://bucket/linked"}"#,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: the put must be served, got {status} with {written}"
        );

        for (operation, expected_terms) in [
            ("AssociateGlossaryTerms", vec![Value::String(term_id.clone())]),
            ("DisassociateGlossaryTerms", Vec::new()),
        ] {
            let (status, body) = call(
                &router,
                operation,
                &json!({
                    "AssetIdentifier": identifier,
                    "GlossaryTermIdentifiers": [&term_id],
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: {operation} must be served, got {status} with {body}"
            );
            // The asset is echoed under every member name this surface publishes it as.
            for member in ["AssetId", "AssetIdentifier", "Identifier"] {
                assert_eq!(
                    body.get(member).and_then(Value::as_str),
                    Some(*identifier),
                    "case {case}: {operation} must report the asset under {member}, got {body}"
                );
            }
            assert_eq!(
                body.get("GlossaryTerms").and_then(Value::as_array),
                Some(&expected_terms),
                "case {case}: {operation} must report {expected_terms:?}, got {body}"
            );

            // An independent read reports the same set, so the write landed on the record.
            let read = get_asset(&router, identifier).await;
            assert_eq!(
                read.get("GlossaryTerms").and_then(Value::as_array),
                Some(&expected_terms),
                "case {case}: GetAsset after {operation} must report {expected_terms:?}, got {read}"
            );
        }
    }
}
