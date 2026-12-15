// SPDX-License-Identifier: CC0-1.0

//! The ONE write path of an application's stored attachment list, exercised through the
//! operations that supply it.
//!
//! Turning a supplied `FileInput` into the stored `FileDetail` list is one function
//! ([`super::merged_file_details`]), and every operation that writes the member reaches it:
//! the create against the empty list a brand-new application starts from, the update and the
//! amendment against the list as it stood when the request arrived. The tests below drive
//! the two operations that supply the WHOLE list — `CreateBenefitApplication` and
//! `UpdateBenefitApplication` — over the real request path and compare what each stored for
//! the same supplied list, member for member, so the one rule has one observable result on
//! both.
//!
//! The rows differ along what that rule generalises over: how many attachments the request
//! names, whether an entry carries a `BusinessUseCase`, which file type the URI names, the
//! order the entries are given in, a URI carrying a query string, and the same URI named
//! twice.

use ::std::sync::Arc;

use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

use super::*;

/// The region the requests below sign for, a value the modelled `Arn` region field admits.
const REGION: &str = "us-west-2";

/// This service's sigv4 signing name, the 4th field of the credential scope the router
/// resolves the service from (`OPERATIONS.md`, "Wire protocol").
const SIGNING_NAME: &str = "partnercentral-benefits";

/// The `X-Amz-Target` prefix this service answers on (`OPERATIONS.md`, "Wire protocol").
const TARGET_PREFIX: &str = "PartnerCentralBenefitsService";

/// The access key id every request below is signed with; the service reports the caller it
/// names as the principal of a write that records one.
const ACCESS_KEY_ID: &str = "AKIDEXAMPLE";

/// The production catalog, one of the ones this service serves.
const CATALOG: &str = "AWS";

/// One emulator holding this service on one shared engine, reached over the wire.
struct Wire {
    router: MultiServiceRouter,
}

impl Wire {
    /// An emulator whose account holds an active AWS partner benefit, so the service's
    /// entitlement gate admits these requests. No modelled operation grants one (the API
    /// models no partner registration), so it is recorded in process here.
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        service_state(&*engine)
            .expect("the in-memory engine carries this service's state")
            .lock()
            .grant_partner_entitlement(::engine::EMULATOR_ACCOUNT_ID);
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below
        // is not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCESS_KEY_ID}/20261021/{REGION}/{SIGNING_NAME}/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation that must answer 200, and return its body.
    async fn ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, out) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {out:?}"
        );
        out
    }

    /// The id of the first `ACTIVE` benefit of [`CATALOG`], which every create applies for.
    async fn active_benefit_id(&self) -> String {
        let out = self
            .ok("seed", "ListBenefits", &json!({ "Catalog": CATALOG }))
            .await;
        let benefits = out["BenefitSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("ListBenefits returned no list: {out:?}"))
            .clone();
        let active = benefits
            .into_iter()
            .find(|benefit| benefit["Status"] == json!("ACTIVE"))
            .unwrap_or_else(|| panic!("the seeded catalog holds no ACTIVE benefit: {out:?}"));
        member(&active, "Id")
    }

    /// Read one application of [`CATALOG`] back.
    async fn get(&self, case: &str, identifier: &str) -> Value {
        self.ok(
            case,
            "GetBenefitApplication",
            &json!({ "Catalog": CATALOG, "Identifier": identifier }),
        )
        .await
    }

    /// The `FileDetails` one read reports, in the order the service reported them.
    async fn stored_files(&self, case: &str, identifier: &str) -> Vec<Value> {
        let application = self.get(case, identifier).await;
        match &application["FileDetails"] {
            Value::Array(files) => files.clone(),
            Value::Null => Vec::new(),
            other => panic!("case {case:?}: expected a FileDetails list, got {other:?}"),
        }
    }
}

/// A member of a JSON object as a string, failing the test when it is absent.
fn member(body: &Value, name: &str) -> String {
    body[name]
        .as_str()
        .unwrap_or_else(|| panic!("expected a {name}, got {body:?}"))
        .to_string()
}

/// One attachment as a request names it: the `FileURI`, and the `BusinessUseCase` beside it
/// where the case supplies one (the member is optional).
type SuppliedFile = (&'static str, Option<&'static str>);

/// The `FileDetails` list a request carries for `files`, as the modelled `FileInput`
/// members.
fn file_inputs(files: &[SuppliedFile]) -> Value {
    Value::Array(
        files
            .iter()
            .map(|(uri, use_case)| match use_case {
                Some(use_case) => json!({ "FileURI": uri, "BusinessUseCase": use_case }),
                None => json!({ "FileURI": uri }),
            })
            .collect(),
    )
}

/// The attachment lists the table below drives through both write paths. The rows differ in
/// how many entries the list has, whether an entry carries a `BusinessUseCase`, which
/// `FileType` the URI names, the order of the entries, a URI carrying a query string, and
/// the same URI named twice.
fn rows() -> Vec<(&'static str, Vec<SuppliedFile>)> {
    let plan: SuppliedFile = (
        "s3://partner-bucket/proposals/plan.pdf",
        Some("funding request"),
    );
    let extra: SuppliedFile = ("s3://partner-bucket/proposals/extra.pdf", None);
    let notes: SuppliedFile = ("s3://partner-bucket/proposals/notes.docx", Some("background"));
    let sheet: SuppliedFile = ("s3://partner-bucket/proposals/budget.xlsx", Some("budget"));
    let queried: SuppliedFile = (
        "s3://partner-bucket/proposals/signed.png?versionId=3",
        Some("signature"),
    );

    vec![
        ("no attachment at all", vec![]),
        ("one attachment with a use case", vec![plan]),
        ("one attachment with no use case", vec![extra]),
        ("two attachments of different types", vec![plan, notes]),
        ("the same two attachments, reversed", vec![notes, plan]),
        (
            "three attachments, one of them without a use case",
            vec![plan, extra, sheet],
        ),
        ("a URI carrying a query string", vec![queried]),
        ("the same URI named twice", vec![plan, plan]),
    ]
}

/// The members of a stored `FileDetail` that the supplied list governs: what the caller sent
/// and what the URI derives, with the upload facts left out (they record WHO wrote the entry
/// and WHEN, which differs between two calls by construction).
fn supplied_members(file: &Value) -> Value {
    json!({
        "FileURI": file.get("FileURI").cloned().unwrap_or(Value::Null),
        "BusinessUseCase": file.get("BusinessUseCase").cloned().unwrap_or(Value::Null),
        "FileName": file.get("FileName").cloned().unwrap_or(Value::Null),
        "FileType": file.get("FileType").cloned().unwrap_or(Value::Null),
        "FileStatus": file.get("FileStatus").cloned().unwrap_or(Value::Null),
        "FileStatusReason": file.get("FileStatusReason").cloned().unwrap_or(Value::Null),
    })
}

/// The create and the update store the SAME `FileDetail` list for the same supplied
/// `FileDetails`: for every row, the list the create wrote onto a brand-new application and
/// the list an update wrote onto an application created without attachments agree entry for
/// entry on every member the supplied list governs, and each entry records the calling
/// principal as its uploader.
#[tokio::test]
async fn the_create_and_the_update_store_one_merges_result() {
    let wire = Wire::new();
    let benefit_id = wire.active_benefit_id().await;

    for (row, (case, files)) in rows().iter().enumerate() {
        // 1. the create, which supplies the whole list for an application that holds none.
        let created = wire
            .ok(
                case,
                "CreateBenefitApplication",
                &json!({
                    "Catalog": CATALOG,
                    "ClientToken": format!("tok-create-{row}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": "one-merge-subject",
                    "FileDetails": file_inputs(files),
                }),
            )
            .await;
        let by_create = wire.stored_files(case, &member(&created, "Id")).await;

        // 2. the update, which supplies the same list for an application created with none.
        let seeded = wire
            .ok(
                case,
                "CreateBenefitApplication",
                &json!({
                    "Catalog": CATALOG,
                    "ClientToken": format!("tok-seed-{row}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": "one-merge-subject",
                }),
            )
            .await;
        let updated_id = member(&seeded, "Id");
        wire.ok(
            case,
            "UpdateBenefitApplication",
            &json!({
                "Catalog": CATALOG,
                "ClientToken": format!("tok-update-{row}"),
                "Identifier": updated_id,
                "Revision": member(&seeded, "Revision"),
                "FileDetails": file_inputs(files),
            }),
        )
        .await;
        let by_update = wire.stored_files(case, &updated_id).await;

        assert_eq!(
            by_create.len(),
            files.len(),
            "case {case:?}: the create must store the {} attachments it was given, got \
             {by_create:?}",
            files.len()
        );
        assert_eq!(
            by_update.len(),
            files.len(),
            "case {case:?}: the update must store the {} attachments it was given, got \
             {by_update:?}",
            files.len()
        );

        for (index, (created_entry, updated_entry)) in
            by_create.iter().zip(by_update.iter()).enumerate()
        {
            assert_eq!(
                supplied_members(created_entry),
                supplied_members(updated_entry),
                "case {case:?}: position {index} must be derived the same way by both write \
                 paths, got {created_entry:?} from the create and {updated_entry:?} from the \
                 update"
            );
            for (path, entry) in [("the create", created_entry), ("the update", updated_entry)] {
                assert!(
                    !member(entry, "CreatedBy").is_empty(),
                    "case {case:?}: position {index} stored by {path} must record an \
                     uploading principal, got {entry:?}"
                );
                assert!(
                    entry.get("CreatedAt").is_some_and(|at| !at.is_null()),
                    "case {case:?}: position {index} stored by {path} must record an upload \
                     instant, got {entry:?}"
                );
            }
        }
    }
}

/// What the create stores for a supplied list is exactly what the one merge produces for
/// that list against the empty one a new application starts from, read back over the wire:
/// the handler adds no derivation of its own.
#[tokio::test]
async fn the_create_stores_the_merge_against_the_empty_list() {
    let wire = Wire::new();
    let benefit_id = wire.active_benefit_id().await;

    for (row, (case, files)) in rows().iter().enumerate() {
        let created = wire
            .ok(
                case,
                "CreateBenefitApplication",
                &json!({
                    "Catalog": CATALOG,
                    "ClientToken": format!("tok-merge-{row}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": "one-merge-subject",
                    "FileDetails": file_inputs(files),
                }),
            )
            .await;
        let stored = wire.stored_files(case, &member(&created, "Id")).await;
        let uploader = stored
            .first()
            .map(|entry| member(entry, "CreatedBy"))
            .unwrap_or_default();
        let uploaded_at = stored
            .first()
            .map(|entry| entry["CreatedAt"].clone())
            .unwrap_or(Value::Null);

        // The same list the merge builds for those inputs, with the upload facts the stored
        // entries report, so only the DERIVATION is compared.
        let supplied: Vec<FileInput> = files
            .iter()
            .map(|(uri, use_case)| FileInput {
                file_uri: (*uri).to_string(),
                business_use_case: use_case.map(str::to_string),
            })
            .collect();
        let expected = merged_file_details(&[], &supplied, &uploader, 0);
        assert_eq!(
            stored.len(),
            expected.len(),
            "case {case:?}: expected {} stored attachments, got {stored:?}",
            expected.len()
        );
        for (index, (entry, expected)) in stored.iter().zip(expected.iter()).enumerate() {
            assert_eq!(
                member(entry, "FileURI"),
                expected.file_uri,
                "case {case:?}: position {index} must carry the supplied URI, got {entry:?}"
            );
            assert_eq!(
                entry.get("BusinessUseCase").and_then(Value::as_str),
                expected.business_use_case.as_deref(),
                "case {case:?}: position {index} must carry the supplied use case, got {entry:?}"
            );
            assert_eq!(
                entry.get("FileName").and_then(Value::as_str),
                expected.file_name.as_deref(),
                "case {case:?}: position {index} must carry the name the URI derives, got \
                 {entry:?}"
            );
            assert_eq!(
                entry.get("FileType").and_then(Value::as_str),
                expected.file_type.as_deref(),
                "case {case:?}: position {index} must carry the type the URI derives, got \
                 {entry:?}"
            );
            assert_eq!(
                member(entry, "CreatedBy"),
                uploader,
                "case {case:?}: position {index} must record the one uploading principal, got \
                 {entry:?}"
            );
            assert_eq!(
                entry["CreatedAt"], uploaded_at,
                "case {case:?}: every entry of one create records the one upload instant, got \
                 {entry:?}"
            );
        }
    }
}
