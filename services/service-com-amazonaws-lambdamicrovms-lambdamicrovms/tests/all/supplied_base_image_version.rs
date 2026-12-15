// SPDX-License-Identifier: CC0-1.0

//! What a MicroVM image version records as its base-image version when the REQUEST
//! carries one.
//!
//! RULE: `baseImageVersion` ("The specific version of the base MicroVM image to use") is
//! the caller's own value whenever the request carries one — stored on the version record
//! verbatim and reported unchanged by the create, by the single-version read and by every
//! listing row, whatever the value spells and whether or not the base image the request
//! named publishes it — and the service resolves a release of its own ONLY for a request
//! that OMITS the member. A value outside the member's modelled constraint is no value at
//! all: it is refused with the 400 `ValidationException` the framework words for that
//! constraint, and nothing is created.
//!
//! The rows span what the rule generalises over: the LENGTH of the supplied value at both
//! published bounds of `Version` (`@length(1..2048)`, `smithy_query(query="shape",
//! shape="Version")`) and one character past the upper one, a supplied value that is itself
//! a release the named base image publishes for an OLDER generation (so a value the service
//! could have resolved is still the caller's own), WHERE a `@pattern` (`^[^\s]+$`) violation
//! sits in the value, and the reader the stored value is read back through. The unpinned row
//! is the contrast case: it is the only one the service answers with a resolution of its own.
//!
//! What a supplied value of each FORM is recorded as — a generation counter, a release label,
//! a label of neither form — is pinned by `pinned_base_image_line`, and the resolution an
//! unpinned build is placed on by `base_image_release_as_of` and `image_version_pedigree`;
//! what this suite adds is the member's own bounds and what falls outside them.
//!
//! Every call goes through the shared wire harness `microvm_lifecycle` owns, the same
//! front door a client uses.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    latest_managed_base_image_version_label, managed_base_image_arn,
    managed_base_image_version_label, published_managed_base_image_versions,
    MANAGED_BASE_IMAGE_IDS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::microvm_lifecycle::{as_uri_value, call, emulator, expected_image_arn, image_body, REGION};

/// The published bounds of `Version`, the shape `baseImageVersion` targets:
/// `@length(min: 1, max: 2048)` (`smithy_query(query="shape", shape="Version")`).
const VERSION_MIN_LENGTH: usize = 1;
const VERSION_MAX_LENGTH: usize = 2048;

/// `Version`'s own `@pattern`, as a refusal states it: the model's `^[^\s]+$` without the
/// anchors a whole-value Smithy pattern carries.
const VERSION_PATTERN: &str = r"[^\s]+";

/// The member path a refusal of this member names.
const MEMBER_PATH: &str = "baseImageVersion";

/// How much of a refused value a constraint clause quotes before it elides the rest: the
/// framework echoes a prefix of this many characters and then states the whole value's
/// byte length, so a caller sees what it sent without a multi-megabyte message. The
/// rendering itself is `service_common`'s, so this suite and the refusal path cannot word
/// an elision two ways.
const MAX_ECHOED_VALUE: usize = 256;

/// A member's text, or the empty string when the member is absent.
fn text(value: &Value, member: &str) -> String {
    value[member].as_str().unwrap_or_default().to_string()
}

/// `POST /2025-09-09/microvm-images`.
async fn create_image(
    router: &MultiServiceRouter,
    name: &str,
    extra: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(name, extra)),
    )
    .await
}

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

/// The row one version holds in the version listing of its image.
async fn version_row(
    router: &MultiServiceRouter,
    identifier: &str,
    image_version: &str,
    case: &str,
) -> Value {
    let uri = format!(
        "/2025-09-09/microvm-images/{}/versions",
        as_uri_value(identifier)
    );
    let (status, body) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the version listing, got {status} {body}"
    );
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|row| row["imageVersion"].as_str() == Some(image_version))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing must carry the version {image_version:?}: {body}")
        })
}

/// `GET /2025-09-09/microvm-images/{imageIdentifier}`.
async fn get_image(router: &MultiServiceRouter, identifier: &str) -> (u16, Value) {
    let uri = format!("/2025-09-09/microvm-images/{}", as_uri_value(identifier));
    call(router, "GET", &uri, None).await
}

/// RULE: a create that supplies `baseImageVersion` has that value recorded on the version
/// it mints and reported back by the create, by the version read and by the listing row;
/// a create that supplies none is the only one the service answers with the release it
/// resolved from the base image the request named.
#[tokio::test]
async fn the_supplied_base_image_version_is_what_every_reader_reports() {
    let router = emulator();

    let image_id = MANAGED_BASE_IMAGE_IDS[0];
    let base_image_arn = managed_base_image_arn(REGION, image_id);
    // The release the catalogue resolves an UNPINNED build on that base image to, and the
    // release its OLDEST published generation ships — both read off the catalogue rather
    // than written here, so a republished entry is covered without touching this suite.
    let resolved = latest_managed_base_image_version_label(image_id)
        .unwrap_or_else(|| panic!("the catalogue publishes a release of {image_id:?}"))
        .to_string();
    let generations = published_managed_base_image_versions(image_id);
    let oldest_generation = generations
        .last()
        .unwrap_or_else(|| panic!("the catalogue publishes a generation of {image_id:?}"));
    let oldest_release = managed_base_image_version_label(image_id, oldest_generation)
        .unwrap_or_else(|| {
            panic!("generation {oldest_generation:?} of {image_id:?} ships a release")
        })
        .to_string();

    // Rows: what the request says about the base-image version — nothing at all, and then
    // supplied values spanning the length bounds the member admits and a release the named
    // base image itself publishes.
    let rows: Vec<(&str, Option<String>)> = vec![
        ("nothing at all, so the service resolves one", None),
        (
            "the shortest value the member admits",
            Some("9".repeat(VERSION_MIN_LENGTH)),
        ),
        (
            "the longest value the member admits",
            Some("9".repeat(VERSION_MAX_LENGTH)),
        ),
        (
            "a release the named base image publishes for an older generation",
            Some(oldest_release.clone()),
        ),
    ];

    for (index, (case, supplied)) in rows.iter().enumerate() {
        let name = format!("supplied-base-version-{index}");
        let mut extra = json!({"baseImageArn": base_image_arn.clone()});
        if let Some(supplied) = supplied {
            extra["baseImageVersion"] = json!(supplied);
        }
        let expected = supplied.clone().unwrap_or_else(|| resolved.clone());

        let (status, created) = create_image(&router, &name, extra).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from the create, got {status} {created}"
        );
        let answered = text(&created, "baseImageVersion");
        assert_eq!(
            answered, expected,
            "case {case:?}: expected baseImageVersion {expected:?}, got {answered:?}"
        );

        // The response is the stored record: every reader of that version reports the one
        // stored value, so a client cannot be told two base-image versions for one build.
        let image_arn = text(&created, "imageArn");
        let image_version = text(&created, "imageVersion");
        let (status, read) = get_version(&router, &image_arn, &image_version).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the version read, got {status} {read}"
        );
        let served = text(&read, "baseImageVersion");
        assert_eq!(
            served, expected,
            "case {case:?}: expected the version read to report {expected:?}, got {served:?}"
        );
        let row = version_row(&router, &image_arn, &image_version, case).await;
        let listed = text(&row, "baseImageVersion");
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the listing row to report {expected:?}, got {listed:?}"
        );

        // A value the request SUPPLIED is never traded for the one the service would have
        // resolved, and a request that supplied none is answered with exactly that
        // resolution — which is what separates the two halves of the rule.
        match supplied {
            Some(supplied) => assert_eq!(
                answered, *supplied,
                "case {case:?}: expected the supplied {supplied:?}, got {answered:?}"
            ),
            None => assert_eq!(
                answered, resolved,
                "case {case:?}: expected the resolved release {resolved:?}, got {answered:?}"
            ),
        }
    }
}

/// RULE: a `baseImageVersion` outside the bounds of `Version` is refused with HTTP 400
/// `ValidationException` stating the constraint it broke, and the create writes nothing —
/// the only case in which the service answers a supplied value with anything but that
/// value.
#[tokio::test]
async fn a_base_image_version_outside_the_members_constraint_creates_nothing() {
    let router = emulator();

    // Rows: one character past the published maximum length, and a `@pattern` violation
    // at each place whitespace can sit in a value — leading, inside and trailing.
    let over_long = "9".repeat(VERSION_MAX_LENGTH + 1);
    let rows: Vec<(&str, String, String)> = vec![
        (
            "one character past the published maximum length",
            over_long.clone(),
            format!("Member must have length less than or equal to {VERSION_MAX_LENGTH}"),
        ),
        (
            "a leading space",
            " 1.0".to_string(),
            format!("Member must satisfy regular expression pattern: {VERSION_PATTERN}"),
        ),
        (
            "a space inside the value",
            "1 .0".to_string(),
            format!("Member must satisfy regular expression pattern: {VERSION_PATTERN}"),
        ),
        (
            "a trailing tab",
            "1.0\t".to_string(),
            format!("Member must satisfy regular expression pattern: {VERSION_PATTERN}"),
        ),
    ];

    for (index, (case, value, requirement)) in rows.iter().enumerate() {
        let name = format!("refused-base-version-{index}");
        let (status, body) =
            create_image(&router, &name, json!({"baseImageVersion": value})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from the create, got {status} {body}"
        );
        assert_eq!(
            body["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {body}"
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{MEMBER_PATH}' failed to \
             satisfy constraint: {requirement}",
            service_common::validation::quoted_echo_up_to(value, MAX_ECHOED_VALUE)
        );
        assert_eq!(
            body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            body["message"]
        );

        // The refusal came before the resource: nothing of that create is held, so the ARN
        // it would have minted is answered for as one nobody created.
        let (status, after) = get_image(&router, &expected_image_arn(&name)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create must leave no image behind, got {status} {after}"
        );
        assert_eq!(
            after["__type"].as_str(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException for the absent image, got {after}"
        );
    }
}
