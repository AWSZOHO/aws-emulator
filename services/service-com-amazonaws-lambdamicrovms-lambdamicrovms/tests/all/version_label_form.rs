// SPDX-License-Identifier: CC0-1.0

//! What a call addressed AT a MicroVM image version answers for the `imageVersion` LABEL
//! itself, before anything is looked up under it.
//!
//! RULE: a version of a MicroVM image is NAMED `major.minor` — two decimal generation
//! counters either side of one `.`, the form every version this service mints carries —
//! so a call addressed at a version (`GetMicrovmImageVersion`,
//! `UpdateMicrovmImageVersion`) refuses a label in any other form as a bad REQUEST: HTTP
//! 400 `ValidationException` carrying `Invalid microVMImageVersion '<label>'`, quoting the
//! label exactly as the request sent it. The verdict is taken on the label alone, so it
//! does not depend on what the address resolves to, and nothing is written for it. A label
//! that IS in that form is addressed and answered about the RECORDS instead — the modelled
//! 404 for a generation no image holds, the record for one it does — whatever width its
//! components run to: nothing bounds them beyond `NonBlankString`'s own `@length(1..2048)`
//! and `@pattern ^[^\s]+$` (`smithy_query(query="operation",
//! operation="GetMicrovmImageVersion,UpdateMicrovmImageVersion")`), which the request
//! boundary already enforces.
//!
//! Each test states that rule and exercises it over a SET of labels — every way a label
//! fails to name a generation, and well-formed labels at both ends of the width the member
//! admits — rather than the one value any row happens to carry. The wire harness
//! (`emulator`, `call`, …) is the one `microvm_lifecycle` owns.

use serde_json::Value;
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    image_not_found_message, image_version_not_found_message, invalid_arn_format_message,
    invalid_image_version_message, version_address_image_not_found_message, FIRST_IMAGE_VERSION,
    VERSION_STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::image_version_deletion::image_with_versions;
use crate::image_version_status_publication::publish_status;
use crate::microvm_lifecycle::{as_uri_value, call, emulator, expected_image_arn, ACCOUNT, REGION};

/// The maximum `@length` the `imageVersion` label's own target declares
/// (`NonBlankString`, `@length(1..2048)`; `smithy_query(query="operation",
/// operation="GetMicrovmImageVersion")`), so a row AT it is a label the request boundary
/// still admits and the handler must answer for.
const MAX_LABEL_LENGTH: usize = 2048;

/// `GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}`.
async fn get_version(
    router: &MultiServiceRouter,
    identifier: &str,
    image_version: &str,
) -> (u16, Value) {
    let uri = format!(
        "/2025-09-09/microvm-images/{}/versions/{}",
        as_uri_value(identifier),
        as_uri_value(image_version)
    );
    call(router, "GET", &uri, None).await
}

/// Both calls addressed at ONE version of a MicroVM image, each as the operation the model
/// names and the answer it gave for the address.
async fn version_addressed(
    router: &MultiServiceRouter,
    identifier: &str,
    image_version: &str,
) -> Vec<(&'static str, (u16, Value))> {
    vec![
        (
            "GetMicrovmImageVersion",
            get_version(router, identifier, image_version).await,
        ),
        (
            "UpdateMicrovmImageVersion",
            publish_status(router, identifier, image_version, VERSION_STATUS_INACTIVE).await,
        ),
    ]
}

/// Every way a label fails to name a `major.minor` generation: no minor at all (a bare
/// counter, and the long run of digits a client sends when it means a counter), a word
/// that is no version, more than two components, an empty component either side, and a
/// component that is not decimal.
fn labels_in_no_version_form() -> Vec<(&'static str, String)> {
    vec![
        ("a bare generation counter", "9".to_string()),
        (
            "a run of digits at the width the member admits, with no minor",
            "1".repeat(MAX_LABEL_LENGTH),
        ),
        ("a word that is no version at all", "latest".to_string()),
        ("three components", "1.0.1".to_string()),
        ("a major with an empty minor", "1.".to_string()),
        ("an empty major", ".1".to_string()),
        ("a minor that is not decimal", "1.x".to_string()),
        ("a major that is not decimal", "v1.0".to_string()),
        ("a signed major", "-1.0".to_string()),
    ]
}

/// Well-formed labels, differing in the width and the spelling of their components: the one
/// this service mints, a generation nothing built, the same generation written another way,
/// one below the first, and components run out to the width the member admits.
fn labels_in_version_form() -> Vec<(&'static str, String)> {
    let widest_minor = MAX_LABEL_LENGTH - "1.".len();
    vec![
        ("the generation this service mints", FIRST_IMAGE_VERSION.to_string()),
        ("a generation nothing built", "2.0".to_string()),
        ("the first generation written another way", "1.00".to_string()),
        ("a generation below the first", "0.9".to_string()),
        ("wide counters either side", format!("{}.{}", "9".repeat(30), "8".repeat(30))),
        (
            "a minor run out to the width the member admits",
            format!("1.{}", "0".repeat(widest_minor)),
        ),
    ]
}

/// Assert `answer` is the bad request this rule gives for `image_version`.
fn assert_label_refusal(case: &str, answer: &(u16, Value), image_version: &str) {
    let (status, body) = answer;
    assert_eq!(
        *status, 400,
        "case {case:?}: a label in no version form is a bad request, got {status} {body}"
    );
    assert_eq!(
        body["__type"].as_str(),
        Some("ValidationException"),
        "case {case:?}: expected ValidationException, got {body}"
    );
    let expected = invalid_image_version_message(image_version);
    let actual = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the refusal built from the label the request carried, got \
         {actual:?}"
    );
}

/// RULE: a label in no `major.minor` form is refused HTTP 400 `ValidationException` naming
/// it, by both calls addressed at a version and whether or not the address resolves to
/// anything — the verdict is on the label alone.
#[tokio::test]
async fn a_label_in_no_version_form_is_refused_as_a_bad_request() {
    let router = emulator();
    let case = "the labels in no version form";

    let held = image_with_versions(&router, case, "held", 1).await;

    // Rows differ in what the IMAGE half of the address resolves to as well, because the
    // label's verdict does not depend on it: an image this account holds, and an
    // own-account identifier nothing was created under.
    let identifiers: Vec<(&str, String)> = vec![
        ("an image this account holds", held.clone()),
        (
            "an own-account identifier nothing was created under",
            expected_image_arn("never-created"),
        ),
    ];

    for (address, identifier) in &identifiers {
        for (form, image_version) in labels_in_no_version_form() {
            for (operation, answer) in version_addressed(&router, identifier, &image_version).await
            {
                let row = format!("{operation} on {address} with {form}");
                assert_label_refusal(&row, &answer, &image_version);
            }
        }
    }

    // The refusal quotes the label WHOLE — a long one is echoed byte for byte, with none
    // of the framework's own elision of a long value in it.
    let long = "1".repeat(MAX_LABEL_LENGTH);
    let (_, body) = get_version(&router, &held, &long).await;
    let message = body["message"].as_str().unwrap_or_default().to_string();
    assert!(
        message.contains(long.as_str()),
        "case {case:?}: the refusal must quote the whole label, got {} characters",
        message.len()
    );
    for marker in ["... [", " bytes]"] {
        assert!(
            !message.contains(marker),
            "case {case:?}: the refusal must carry no {marker:?} of the framework's own, got \
             {} characters",
            message.len()
        );
    }

    // The positive control: the version the held image carries is still served and still
    // publishable through the same two paths, so the rows above are refused by the label
    // and not by a dead path.
    for (operation, (status, body)) in version_addressed(&router, &held, FIRST_IMAGE_VERSION).await
    {
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} on the held version expected 200, got {status} {body}"
        );
    }
}

/// RULE: a label IN `major.minor` form is addressed and answered about the records —
/// whatever width its components run to — so a generation no image holds is the modelled
/// 404 and never the bad request the label-form refusal gives.
#[tokio::test]
async fn a_major_minor_label_is_answered_about_the_records() {
    let router = emulator();
    let case = "the well-formed labels";

    let held = image_with_versions(&router, case, "held", 1).await;
    let absent = expected_image_arn("never-created");

    for (form, image_version) in labels_in_version_form() {
        // On an image this account holds, the answer is about the VERSION: the record for
        // the generation it carries, the modelled 404 for every other.
        let (status, body) = get_version(&router, &held, &image_version).await;
        let row = format!("GetMicrovmImageVersion on the held image with {form}");
        match image_version == FIRST_IMAGE_VERSION {
            true => assert_eq!(
                status, 200,
                "case {row:?}: the generation the image carries is served, got {status} {body}"
            ),
            false => {
                assert_eq!(
                    status, 404,
                    "case {row:?}: a generation the image does not hold is the modelled \
                     not-found, got {status} {body}"
                );
                let expected = version_address_image_not_found_message(&held, &image_version);
                assert_eq!(
                    body["message"].as_str(),
                    Some(expected.as_str()),
                    "case {row:?}: expected this read's own not-found sentence, got {:?}",
                    body["message"]
                );
            }
        }

        // The version status update answers the same way about the same records.
        let (status, body) =
            publish_status(&router, &held, &image_version, VERSION_STATUS_INACTIVE).await;
        let row = format!("UpdateMicrovmImageVersion on the held image with {form}");
        match image_version == FIRST_IMAGE_VERSION {
            true => assert_eq!(
                status, 200,
                "case {row:?}: the generation the image carries is published, got {status} {body}"
            ),
            false => {
                assert_eq!(
                    status, 404,
                    "case {row:?}: a generation the image does not hold is the modelled \
                     not-found, got {status} {body}"
                );
                let expected = image_version_not_found_message(&held, &image_version);
                assert_eq!(
                    body["message"].as_str(),
                    Some(expected.as_str()),
                    "case {row:?}: expected the version-absence sentence, got {:?}",
                    body["message"]
                );
            }
        }

        // And on an own-account identifier nothing was created under, the answer is about
        // the IMAGE half — still not the label-form refusal.
        for (operation, (status, body)) in version_addressed(&router, &absent, &image_version).await
        {
            let row = format!("{operation} on an absent image with {form}");
            assert_eq!(
                status, 404,
                "case {row:?}: an own-account identifier holding no record is the modelled \
                 not-found, got {status} {body}"
            );
            let expected = match operation == "GetMicrovmImageVersion" {
                true => version_address_image_not_found_message(&absent, &image_version),
                false => image_not_found_message(&absent),
            };
            assert_eq!(
                body["message"].as_str(),
                Some(expected.as_str()),
                "case {row:?}: expected the image-absence sentence, got {:?}",
                body["message"]
            );
        }
    }
}

/// RULE: the IMAGE half of the address is answered for first, so a value that is no
/// identifier of this API, and one this account has no record of at all, each keep their
/// own verdict even when the label beside them names no generation.
#[tokio::test]
async fn the_identifier_verdict_comes_before_the_label() {
    let router = emulator();
    let case = "the identifier verdicts";

    // Rows differ in HOW the identifier half fails: a value that is no identifier this API
    // can address at all (the bad request the identifier's own form gives), and an
    // identifier outside this account's own image namespace (the authorization verdict
    // every customer-facing call addressed at one takes).
    let rows: Vec<(&str, String, u16, Option<String>)> = vec![
        (
            "a value that is no identifier of this API",
            "not-an-identifier".to_string(),
            400,
            Some(invalid_arn_format_message("not-an-identifier")),
        ),
        (
            "another account's ARN for an image name",
            format!("arn:aws:lambda:{REGION}:210987654321:microvm-image:held"),
            403,
            None,
        ),
    ];

    for (form, identifier, expected_status, expected_message) in &rows {
        for (label_form, image_version) in labels_in_no_version_form() {
            for (operation, (status, body)) in
                version_addressed(&router, identifier, &image_version).await
            {
                let row = format!("{operation} on {form} with {label_form}");
                assert_eq!(
                    status, *expected_status,
                    "case {row:?}: the identifier's own verdict stands, got {status} {body}"
                );
                let message = body["message"].as_str().unwrap_or_default();
                if let Some(expected) = expected_message {
                    assert_eq!(
                        message,
                        expected.as_str(),
                        "case {row:?}: expected {expected:?}, got {message:?}"
                    );
                }
                assert!(
                    !message.contains("Invalid microVMImageVersion"),
                    "case {row:?}: the label's refusal must not displace the identifier's, got \
                     {message:?}"
                );
            }
        }
    }

    // The control: the same labels on an identifier of this account's OWN namespace are
    // the label-form refusal, so the rows above are answered by the identifier and the
    // label check is not gone.
    let own = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm-image:never-created");
    for (label_form, image_version) in labels_in_no_version_form() {
        for (operation, answer) in version_addressed(&router, &own, &image_version).await {
            let row = format!("{case}: {operation} on an own-account ARN with {label_form}");
            assert_label_refusal(&row, &answer, &image_version);
        }
    }
}
