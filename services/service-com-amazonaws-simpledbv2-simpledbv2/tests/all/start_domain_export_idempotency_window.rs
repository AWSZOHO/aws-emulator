// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHEN `StartDomainExport` answers a `clientToken` repeat.
//!
//! The rule under test: a request that carries a `clientToken` an earlier, completed
//! start already used, and that arrives inside that token's validity window, is answered
//! from the record the token names BEFORE the domain the request names is resolved
//! against the account's registry — identical parameters replay that record's own
//! `exportArn`, `clientToken` and `requestedAt`, and any changed parameter is the
//! modelled `ConflictException` — so "multiple identical calls have the same effect as
//! one single call" holds for the whole window however the account changed in between
//! (source:
//! `smithy_query(query="doc",shape="StartDomainExportRequest",member="clientToken")`).
//! A start under a token no completed call used is still resolved against the registry,
//! so it is still the modelled `NoSuchDomainException` for a domain the account does not
//! hold.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, the
//! 2009-04-15 form-encoded wire for the domain actions, restJson1 for the modelled
//! export operations, the modelled-constraint walk and the handlers.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::state::refusal_message::{
    no_such_resource, CONFLICT_MESSAGE, DOMAIN_RESOURCE,
};
use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::{
    MAX_DOMAIN_NAME_LEN, MIN_DOMAIN_NAME_LEN,
};

use crate::domain_export_lifecycle::{call, emulator, error_code, member, ok_call, summary_arns};
use crate::simpledb_query_api::{create_domain, served};

/// A bucket name the modelled `S3BucketName` pattern
/// `^[a-z0-9A-Z]+[\.\-\w]*[a-z0-9A-Z]+$` admits, so no case here is refused on it.
const BUCKET: &str = "idempotency-window-bucket";

/// A second bucket name of the same admitted form, for the rows that CHANGE the bucket.
const OTHER_BUCKET: &str = "idempotency-window-other";

/// A domain of the account that no case exports, so deleting it changes the registry
/// without touching the domain under test.
const BYSTANDER: &str = "bystander-domain";

/// What happens to the account between the first start and its repeat. The rule says a
/// repeat is answered off the token's record whatever this did, so these are the rows'
/// second axis.
#[derive(Debug, Clone, Copy)]
enum Between {
    /// Nothing at all: the plain retry.
    Nothing,
    /// The exported domain is removed by the 2009-04-15 `DeleteDomain` this endpoint
    /// also serves — the state this service deliberately models, since an export record
    /// outlives the domain it exported.
    ExportedDomainDeleted,
    /// The exported domain is removed and then created again, so the registry holds a
    /// NEW domain under the old name.
    ExportedDomainDeletedAndRecreated,
    /// A different domain of the account goes, leaving the exported one alone.
    AnotherDomainDeleted,
}

impl Between {
    /// Apply this change to `router`'s account.
    async fn apply(self, router: &MultiServiceRouter, domain: &str) {
        match self {
            Self::Nothing => {}
            Self::ExportedDomainDeleted => delete_domain(router, domain).await,
            Self::ExportedDomainDeletedAndRecreated => {
                delete_domain(router, domain).await;
                create_domain(router, domain).await;
            }
            Self::AnotherDomainDeleted => delete_domain(router, BYSTANDER).await,
        }
    }
}

/// Delete `domain` on the 2009-04-15 wire.
async fn delete_domain(router: &MultiServiceRouter, domain: &str) {
    served(router, "DeleteDomain", &[("DomainName", domain)]).await;
}

/// A `StartDomainExport` body carrying `domainName`, `s3Bucket` and whichever optional
/// members the row supplies.
fn body(
    client_token: &str,
    domain: &str,
    bucket: &str,
    optional: &[(&str, &str)],
) -> Value {
    let mut request = json!({
        "clientToken": client_token,
        "domainName": domain,
        "s3Bucket": bucket,
    });
    let object = request.as_object_mut().expect("a JSON object");
    for (name, value) in optional {
        object.insert((*name).to_string(), Value::String((*value).to_string()));
    }
    request
}

/// Every `exportArn` the unfiltered enumeration reports, which is how a case checks that
/// a repeat stored nothing of its own.
async fn every_export_arn(router: &MultiServiceRouter) -> Vec<String> {
    summary_arns(&ok_call(router, "ListExports", &json!({})).await)
}

/// One row of the replay table: the request's shape and what the account did between the
/// two identical calls.
struct ReplayRow {
    case: &'static str,
    domain: String,
    optional: Vec<(&'static str, &'static str)>,
    between: Between,
}

/// The rows differ along the FORM and SIZE of the exported domain's name, along WHICH
/// optional members the request supplies, and along WHAT the account did between the two
/// calls — the three things the rule generalises over. `DomainName` carries only
/// `@length(min: 1)` (source: `smithy_query(query="shape",shape="DomainName")`), so the
/// names here are ones the syntax Amazon SimpleDB documents for a domain name admits (3
/// to 255 characters of `a-z`, `A-Z`, `0-9`, `_`, `-` and `.`), including both published
/// bounds; the `s3SseAlgorithm` values are the modelled enum's own (`AES256`, `KMS`).
fn replay_rows() -> Vec<ReplayRow> {
    vec![
        ReplayRow {
            case: "only the required members, nothing changed in between",
            domain: "orders".to_string(),
            optional: Vec::new(),
            between: Between::Nothing,
        },
        ReplayRow {
            case: "only the required members, the exported domain deleted in between",
            domain: "orders".to_string(),
            optional: Vec::new(),
            between: Between::ExportedDomainDeleted,
        },
        ReplayRow {
            case: "a key prefix, the exported domain deleted in between",
            domain: "Mixed-Case.Domain_1".to_string(),
            optional: vec![("s3KeyPrefix", "dumps/")],
            between: Between::ExportedDomainDeleted,
        },
        ReplayRow {
            case: "SSE-S3, the exported domain deleted and created again in between",
            domain: "2026".to_string(),
            optional: vec![("s3SseAlgorithm", "AES256")],
            between: Between::ExportedDomainDeletedAndRecreated,
        },
        ReplayRow {
            case: "SSE-KMS with a key, the exported domain deleted in between",
            domain: "d".repeat(MIN_DOMAIN_NAME_LEN),
            optional: vec![
                ("s3SseAlgorithm", "KMS"),
                ("s3SseKmsKeyId", "alias/simpledb-exports"),
            ],
            between: Between::ExportedDomainDeleted,
        },
        ReplayRow {
            case: "every optional member at once, the exported domain deleted in between",
            domain: "l".repeat(MAX_DOMAIN_NAME_LEN),
            optional: vec![
                ("s3KeyPrefix", "tenant/42/"),
                ("s3SseAlgorithm", "KMS"),
                ("s3SseKmsKeyId", "alias/first"),
                ("s3BucketOwner", "210987654321"),
            ],
            between: Between::ExportedDomainDeleted,
        },
        ReplayRow {
            case: "a bucket owner, another domain of the account deleted in between",
            domain: "customers".to_string(),
            optional: vec![("s3BucketOwner", "000000000000")],
            between: Between::AnotherDomainDeleted,
        },
    ]
}

/// An identical repeat inside the token's window answers the very export the first call
/// answered — the same `exportArn`, `clientToken` and `requestedAt`, and no second
/// record — whatever happened to the exported domain in between.
#[tokio::test]
async fn an_identical_repeat_replays_whatever_the_registry_holds_now() {
    for row in replay_rows() {
        let router = emulator();
        create_domain(&router, &row.domain).await;
        create_domain(&router, BYSTANDER).await;

        let request = body("window-token", &row.domain, BUCKET, &row.optional);
        let first = ok_call(&router, "StartDomainExport", &request).await;
        let export_arn = member(&first, "exportArn")
            .unwrap_or_else(|| panic!("case {}: no exportArn in {first:?}", row.case));

        row.between.apply(&router, &row.domain).await;

        let (status, second) = call(&router, "StartDomainExport", &request).await;
        assert_eq!(
            status, 200,
            "case {}: the identical repeat must be served, got HTTP {status} with \
             {second:?}",
            row.case
        );
        assert_eq!(
            second, first,
            "case {}: a repeat with the same clientToken and parameters answers the same \
             export; expected {first:?}, got {second:?}",
            row.case
        );

        // The repeat had the effect of the one call it repeats: exactly one record is
        // stored, and it is the one both answers name.
        let stored = every_export_arn(&router).await;
        assert_eq!(
            stored,
            vec![export_arn.clone()],
            "case {}: the repeat must have stored no export of its own, got {stored:?}",
            row.case
        );
        let fetched = ok_call(&router, "GetExport", &json!({ "exportArn": export_arn })).await;
        assert_eq!(
            member(&fetched, "domainName").as_deref(),
            Some(row.domain.as_str()),
            "case {}: the replayed export is still the record of the domain it exported, \
             got {fetched:?}",
            row.case
        );
    }
}

/// One row of the conflict table: what the repeat changes, and what the account did
/// between the two calls.
struct ConflictRow {
    case: &'static str,
    repeat_domain: &'static str,
    repeat_bucket: &'static str,
    repeat_optional: Vec<(&'static str, &'static str)>,
    between: Between,
}

/// The domain every conflict row's FIRST call exports.
const CONFLICT_DOMAIN: &str = "conflicts";

/// A name no case ever creates, so the registry never holds it.
const NEVER_CREATED: &str = "never-created";

/// A name created and deleted before the first start, so the registry does not hold it
/// and no export record names it either.
const CREATED_THEN_DELETED: &str = "transient-domain";

/// The rows differ along WHICH parameter the repeat changed and along whether the name
/// it changed to is one the registry holds — a live domain, a deleted one, one that
/// never existed — because the rule is that the token decides the answer before the
/// registry is consulted at all.
fn conflict_rows() -> Vec<ConflictRow> {
    vec![
        ConflictRow {
            case: "a domainName the registry never held",
            repeat_domain: NEVER_CREATED,
            repeat_bucket: BUCKET,
            repeat_optional: vec![("s3KeyPrefix", "one/")],
            between: Between::Nothing,
        },
        ConflictRow {
            case: "a domainName created and deleted before the first start",
            repeat_domain: CREATED_THEN_DELETED,
            repeat_bucket: BUCKET,
            repeat_optional: vec![("s3KeyPrefix", "one/")],
            between: Between::Nothing,
        },
        ConflictRow {
            case: "a domainName the registry still holds",
            repeat_domain: BYSTANDER,
            repeat_bucket: BUCKET,
            repeat_optional: vec![("s3KeyPrefix", "one/")],
            between: Between::Nothing,
        },
        ConflictRow {
            case: "a changed s3Bucket after the exported domain was deleted",
            repeat_domain: CONFLICT_DOMAIN,
            repeat_bucket: OTHER_BUCKET,
            repeat_optional: vec![("s3KeyPrefix", "one/")],
            between: Between::ExportedDomainDeleted,
        },
        ConflictRow {
            case: "a dropped s3KeyPrefix after the exported domain was deleted",
            repeat_domain: CONFLICT_DOMAIN,
            repeat_bucket: BUCKET,
            repeat_optional: Vec::new(),
            between: Between::ExportedDomainDeleted,
        },
        ConflictRow {
            case: "a domainName the registry never held, after the exported domain was deleted",
            repeat_domain: NEVER_CREATED,
            repeat_bucket: BUCKET,
            repeat_optional: vec![("s3KeyPrefix", "one/")],
            between: Between::ExportedDomainDeleted,
        },
        ConflictRow {
            case: "a changed s3KeyPrefix after the exported domain was created again",
            repeat_domain: CONFLICT_DOMAIN,
            repeat_bucket: BUCKET,
            repeat_optional: vec![("s3KeyPrefix", "two/")],
            between: Between::ExportedDomainDeletedAndRecreated,
        },
    ]
}

/// A repeat inside the window that CHANGED a parameter is the modelled
/// `ConflictException`, including every row whose changed `domainName` names nothing the
/// registry holds — the token is what decides the answer, not the registry.
#[tokio::test]
async fn a_same_token_repeat_with_changed_parameters_conflicts() {
    for row in conflict_rows() {
        let router = emulator();
        for domain in [CONFLICT_DOMAIN, BYSTANDER, CREATED_THEN_DELETED] {
            create_domain(&router, domain).await;
        }
        delete_domain(&router, CREATED_THEN_DELETED).await;

        let first = ok_call(
            &router,
            "StartDomainExport",
            &body(
                "conflict-token",
                CONFLICT_DOMAIN,
                BUCKET,
                &[("s3KeyPrefix", "one/")],
            ),
        )
        .await;
        let export_arn = member(&first, "exportArn")
            .unwrap_or_else(|| panic!("case {}: no exportArn in {first:?}", row.case));

        row.between.apply(&router, CONFLICT_DOMAIN).await;

        let (status, refused) = call(
            &router,
            "StartDomainExport",
            &body(
                "conflict-token",
                row.repeat_domain,
                row.repeat_bucket,
                &row.repeat_optional,
            ),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {}: expected HTTP 400, got {status} with {refused:?}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {}: expected the ConflictException the clientToken documentation names, \
             got {refused:?}",
            row.case
        );
        assert_eq!(
            member(&refused, "message").as_deref(),
            Some(CONFLICT_MESSAGE),
            "case {}: expected the sentence this service states for an idempotency \
             mismatch ({CONFLICT_MESSAGE:?}), got {refused:?}",
            row.case
        );

        let stored = every_export_arn(&router).await;
        assert_eq!(
            stored,
            vec![export_arn],
            "case {}: a refused repeat stores nothing, got {stored:?}",
            row.case
        );
    }
}

/// The registry still decides a start that is NOT a repeat: under a token no completed
/// call used, a domain the account does not hold is the modelled `NoSuchDomainException`
/// — whether the name was never created, was deleted, or is one an export record still
/// names.
#[tokio::test]
async fn a_start_under_a_fresh_token_still_resolves_the_registry() {
    let router = emulator();
    create_domain(&router, CONFLICT_DOMAIN).await;
    let started = ok_call(
        &router,
        "StartDomainExport",
        &body("first-token", CONFLICT_DOMAIN, BUCKET, &[]),
    )
    .await;
    let export_arn = member(&started, "exportArn").expect("the start minted an ARN");
    delete_domain(&router, CONFLICT_DOMAIN).await;

    let absent = [
        ("a name nothing ever created", NEVER_CREATED),
        ("the deleted name an export record still names", CONFLICT_DOMAIN),
        ("the deleted name capitalised", "Conflicts"),
    ];
    let documented = no_such_resource(DOMAIN_RESOURCE);
    for (index, (case, domain)) in absent.into_iter().enumerate() {
        let token = format!("fresh-token-{index}");
        let (status, refused) = call(
            &router,
            "StartDomainExport",
            &body(&token, domain, BUCKET, &[]),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "NoSuchDomainException",
            "case {case}: expected the NoSuchDomainException shape, got {refused:?}"
        );
        assert_eq!(
            member(&refused, "message").as_deref(),
            Some(documented.as_str()),
            "case {case}: expected the sentence the service states for a domain that does \
             not exist ({documented:?}), got {refused:?}"
        );
    }

    let stored = every_export_arn(&router).await;
    assert_eq!(
        stored,
        vec![export_arn],
        "case the refused fresh-token starts: none of them stored an export, got {stored:?}"
    );
}
