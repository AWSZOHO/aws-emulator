// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the two refusals an operation that may act only on a CUSTOM
//! lens answers, and for the names it does serve.
//!
//! The rule pinned here, over a TABLE of lens names and of the operations that carry one
//! rather than one recorded request: such an operation addresses its lens by ARN — "for
//! custom lenses, this is the lens ARN" (`smithy_query(query="shape", shape="LensAlias")`),
//! and some operations "are not permitted on Amazon Web Services official lenses" (same
//! doc) — so it refuses two DISTINCT things with 400 `ValidationException`:
//!
//! 1. a `LensAlias` that is not an ARN at all is not a spelling the operation accepts,
//!    whichever lens the name happens to reach:
//!    `[Validation] Invalid lens alias(allowed value as alias is LensARN)` — entirely fixed
//!    text, nothing of the request echoed back;
//! 2. an ARN naming a lens Amazon Web Services publishes is a lens the operation is not
//!    permitted on: `[Validation] <lens arn> is an AWS official lens. This operation on AWS
//!    official lenses is not currently supported`, the ARN from the request inside fixed
//!    text.
//!
//! Keeping them apart is the point: a client that holds the ARN of the lens it named can
//! tell whether retrying with that ARN would help.
//!
//! The rows span the spelling (a bare official alias, a bare name no lens answers to, an
//! official lens ARN with an empty account segment and one naming the publisher), the
//! operation, and — for the second rule — the lens, because the message carries the ARN the
//! request sent. The caller's OWN lens, named by its ARN, is served by every one of these
//! operations, which is what makes the rows above refusals of the NAME.
//!
//! `ImportLens` carries only the second rule: its `LensAlias` is optional and a name that
//! is not an ARN asks for a NEW lens ("if no ARN is specified, a new custom lens is
//! created", `ImportLens` doc) rather than being a spelling it rejects.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The wire helpers are the ones the lens suites already spell.

use serde_json::Value;

use super::custom_lens_deletion::delete_lens;
use super::custom_lens_import::{export, import, imported_arn, lens_document};
use super::custom_lens_versions::create_version;
use super::lens_shares::create_share;
use super::workload_harness::{official_lens_arn, Answer, Client};

/// The `LensStatus` a delete of a whole custom lens names (`LensStatusType$ALL`).
const ALL: &str = "ALL";

/// An account a share may be offered to, in the 12-digit form `AwsAccountId` takes.
const RECIPIENT: &str = "111122223333";

/// Lens names that are not ARNs: the two spellings only an AWS-official lens answers to
/// (the framework lens's alias and a specialised lens's) and a bare word no lens answers to
/// at all. None of them is a spelling an operation on a custom lens accepts.
fn names_that_are_not_arns() -> Vec<(&'static str, String)> {
    vec![
        ("framework-alias", "wellarchitected".to_string()),
        ("specialised-alias", "serverless".to_string()),
        ("name-of-no-lens-at-all", "not-a-lens".to_string()),
    ]
}

/// ARNs of lenses Amazon Web Services publishes: the account segment of such an ARN is
/// either empty (the spelling the `LensAlias` doc gives) or the publisher (the spelling the
/// service reports), and both name the same lens.
fn official_lens_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "official-arn-without-an-account",
            official_lens_arn("us-east-1", "serverless"),
        ),
        (
            "official-framework-arn-without-an-account",
            official_lens_arn("us-west-2", "wellarchitected"),
        ),
        (
            "official-arn-naming-the-publisher",
            "arn:aws:wellarchitected::aws:lens/devops".to_string(),
        ),
    ]
}

/// The `Message` of the refusal a name that is not a lens ARN earns, which carries no
/// variable part at all.
const NOT_AN_ARN_MESSAGE: &str = "[Validation] Invalid lens alias(allowed value as alias is LensARN)";

/// The `Message` of the refusal an ARN naming an AWS-official lens earns: the ARN the
/// request sent inside fixed text.
fn official_lens_message(lens_arn: &str) -> String {
    format!(
        "[Validation] {lens_arn} is an AWS official lens. This operation on AWS official \
         lenses is not currently supported"
    )
}

/// Every assertion a refusal of this class owes: the modelled 400 `ValidationException`,
/// and the `Message` the rule words.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected a 400 ValidationException, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("Message").and_then(Value::as_str),
        Some(message),
        "case {case:?}: expected Message {message:?}, got {answer:?}"
    );
}

/// Call one operation that accepts only a custom lens's ARN, naming `lens`. The slug keeps
/// every idempotency token distinct, so no row replays another's.
async fn call(client: &Client, operation: &str, lens: &str, slug: &str) -> Answer {
    match operation {
        "ExportLens" => export(client, lens, None).await,
        "CreateLensShare" => create_share(client, lens, RECIPIENT, &format!("tok-{slug}")).await,
        "CreateLensVersion" => create_version(client, lens, "1.0", None, &format!("tok-{slug}")).await,
        "DeleteLens" => delete_lens(client, lens, ALL, &format!("tok-{slug}")).await,
        "ImportLens" => {
            let document = lens_document("A lens under test", None, &[("governance", 1, 2)]);
            import(
                client,
                &document.to_string(),
                Some(lens),
                &format!("tok-{slug}"),
                None,
            )
            .await
        }
        other => panic!("case {slug:?}: this suite calls no operation named {other:?}"),
    }
}

/// The operations whose `LensAlias` must be a lens ARN: AWS "note[s] that some operations
/// (such as ExportLens and CreateLensShare) are not permitted on Amazon Web Services
/// official lenses" (`LensAlias` doc), and the lens each of these acts on is a custom one,
/// named by its ARN.
const CUSTOM_LENS_ONLY: [&str; 4] = [
    "ExportLens",
    "CreateLensShare",
    "CreateLensVersion",
    "DeleteLens",
];

/// Rule 1, over every operation that accepts only a lens ARN and every spelling that is not
/// one.
#[tokio::test]
async fn a_lens_name_that_is_not_an_arn_is_not_a_spelling_these_operations_accept() {
    let client = Client::new();
    for operation in CUSTOM_LENS_ONLY {
        for (name_case, lens) in names_that_are_not_arns() {
            let case = format!("{operation}/{name_case}");
            let answer = call(&client, operation, &lens, &case).await;
            assert_refused(&case, &answer, NOT_AN_ARN_MESSAGE);
        }
    }
}

/// Rule 2, over the same operations plus `ImportLens`, and every form an official lens ARN
/// takes — the message carries the ARN as sent, so each row's expectation is built from it.
#[tokio::test]
async fn an_official_lens_arn_is_a_lens_these_operations_are_not_permitted_on() {
    let client = Client::new();
    let operations: Vec<&str> = CUSTOM_LENS_ONLY
        .iter()
        .copied()
        .chain(std::iter::once("ImportLens"))
        .collect();
    for operation in operations {
        for (name_case, lens) in official_lens_arns() {
            let case = format!("{operation}/{name_case}");
            let answer = call(&client, operation, &lens, &case).await;
            assert_refused(&case, &answer, &official_lens_message(&lens));
        }
    }
}

/// …and the caller's own lens, named by the ARN the import minted, is served by every one of
/// those operations: the refusals above are about the NAME, not about the operations
/// refusing work.
#[tokio::test]
async fn a_custom_lenss_own_arn_is_served_by_each_of_them() {
    let client = Client::new();
    let document = lens_document("A served lens", None, &[("governance", 1, 2)]).to_string();
    let lens_arn = imported_arn(
        &import(&client, &document, None, "tok-served-import", None).await,
        "import",
    );

    // Named by its own ARN, the lens imports over, exports, publishes a version, shares and
    // deletes — in that order, because the delete is what takes it away.
    let imported_over = import(
        &client,
        &document,
        Some(&lens_arn),
        "tok-served-reimport",
        None,
    )
    .await;
    assert_eq!(
        imported_over.status, 200,
        "case \"ImportLens\": the caller's own lens must import over, got {imported_over:?}"
    );
    let exported = export(&client, &lens_arn, None).await;
    assert_eq!(
        exported.status, 200,
        "case \"ExportLens\": the caller's own lens must export, got {exported:?}"
    );
    let published = create_version(&client, &lens_arn, "1.0", None, "tok-served-publish").await;
    assert_eq!(
        published.status, 200,
        "case \"CreateLensVersion\": the caller's own lens must publish, got {published:?}"
    );
    let shared = create_share(&client, &lens_arn, RECIPIENT, "tok-served-share").await;
    assert_eq!(
        shared.status, 200,
        "case \"CreateLensShare\": the caller's own lens must share, got {shared:?}"
    );
    let deleted = delete_lens(&client, &lens_arn, ALL, "tok-served-delete").await;
    assert_eq!(
        deleted.status, 200,
        "case \"DeleteLens\": the caller's own lens must delete, got {deleted:?}"
    );
}
