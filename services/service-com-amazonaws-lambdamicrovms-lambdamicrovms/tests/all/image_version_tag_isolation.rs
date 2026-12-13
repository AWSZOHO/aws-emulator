// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the tag set a MicroVM image VERSION carries, driven over the
//! same router the emulator boots.
//!
//! RULE: a version's `tags` are "Key-value pairs associated with the version"
//! (`smithy_query(query="operation", operation="GetMicrovmImageVersion")`), and what a
//! version is associated with is what the request that MINTED it supplied: a version has no
//! ARN of its own and this API's tagging operations address an image ARN only
//! (`smithy_query(query="operation", operation="TagResource")`), so nothing tags a version
//! after the fact. The version a tagged `CreateMicrovmImage` mints therefore reports that
//! create's pairs on every projection of it — its own read, its row in the version listing
//! and the answer to a status publication — while a further generation minted by
//! `UpdateMicrovmImage`, which takes no `tags` at all, reports none; and tagging or untagging
//! the IMAGE afterwards moves the image's own set, which the image-addressed operations
//! report, without touching any version's.
//!
//! Each test states that rule and exercises it over a SET of inputs; the values any one
//! row happens to carry are examples, not the specification. The wire harness
//! (`emulator`, `call`, `image_body`, `poll_until`, …) is the one `microvm_lifecycle`
//! owns, the version read and the update are `base_image_release_as_of`'s, the version
//! listing is `image_version_listing`'s, the version delete is `image_version_deletion`'s
//! and the tagging calls are `resource_tagging`'s and `list_tags_read_path`'s.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    FIRST_IMAGE_VERSION, MAX_TAGS_PER_RESOURCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::base_image_release_as_of::{
    get_version, poll_until_updatable, update_image, update_version_status,
};
use crate::image_version_deletion::{delete_version, poll_until_version_gone};
use crate::image_version_listing::list_versions;
use crate::list_tags_read_path::list_tags;
use crate::microvm_image_and_instance_paths::get_image;
use crate::microvm_lifecycle::{call, emulator, expected_image_arn, image_body};
use crate::resource_tagging::{numbered_tags, tag_map, tag_resource};

/// `POST /2025-09-09/microvm-images` with whatever `extra` adds, asserting the create.
async fn create_image(router: &MultiServiceRouter, case: &str, name: &str, extra: Value) -> Value {
    let (status, body) = call(
        router,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(name, extra)),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: creating {name:?} expected 201, got {status} {body}"
    );
    body
}

/// The rows the version listing of `identifier` reports, newest first.
async fn listed_rows(router: &MultiServiceRouter, case: &str, identifier: &str) -> Vec<Value> {
    let (status, body) = list_versions(router, identifier, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the version listing of {identifier} got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items is a list, got {body}"))
        .clone()
}

/// Assert that every projection of the version `image_version` of the image `identifier`
/// — its own read and its row in the version listing — reports `expected` as its `tags`.
///
/// `expected` is `Value::Null` for a version associated with no pairs at all, which is the
/// member left out of the body rather than written as an empty map.
async fn assert_version_tags(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    image_version: &str,
    expected: &Value,
) {
    let (status, read) = get_version(router, identifier, image_version).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading version {image_version} expected 200, got {status} {read}"
    );
    assert_eq!(
        read["tags"], *expected,
        "case {case:?}: version {image_version}'s read reports the pairs its mint supplied \
         ({expected}), got {:?}",
        read["tags"]
    );

    let rows = listed_rows(router, case, identifier).await;
    let row = rows
        .iter()
        .find(|row| row["imageVersion"] == json!(image_version))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing holds a row for version {image_version}")
        });
    assert_eq!(
        row["tags"], *expected,
        "case {case:?}: the listing row for version {image_version} reports {expected}, got \
         {:?}",
        row["tags"]
    );
}

/// RULE: the version a create mints is associated with the pairs that create supplied, so
/// its read and its listing row report exactly them — the same set the image-addressed
/// projections report for the image resource.
#[tokio::test]
async fn a_created_version_reports_the_pairs_its_create_supplied() {
    let router = emulator();

    // Rows differ in the tag set the create supplies, which is what the version it mints is
    // associated with: none at all, the empty map, one pair, several pairs, and the most
    // pairs one resource may carry (`state::MAX_TAGS_PER_RESOURCE`). A create that supplies
    // no pair leaves the version associated with none, which is the member left out.
    let rows: Vec<(&str, &str, Value, Value, Value)> = vec![
        (
            "no tags member at all",
            "untagged",
            json!({}),
            json!({}),
            Value::Null,
        ),
        (
            "an empty tag map",
            "empty",
            json!({"tags": {}}),
            json!({}),
            Value::Null,
        ),
        (
            "one pair",
            "single",
            json!({"tags": {"team": "platform"}}),
            tag_map(&[("team", "platform")]),
            tag_map(&[("team", "platform")]),
        ),
        (
            "several pairs",
            "several",
            json!({"tags": {"team": "platform", "cost-centre": "1234"}}),
            tag_map(&[("team", "platform"), ("cost-centre", "1234")]),
            tag_map(&[("team", "platform"), ("cost-centre", "1234")]),
        ),
        (
            "the most pairs a resource may carry",
            "capped",
            json!({"tags": numbered_tags(MAX_TAGS_PER_RESOURCE, "capped")}),
            numbered_tags(MAX_TAGS_PER_RESOURCE, "capped"),
            numbered_tags(MAX_TAGS_PER_RESOURCE, "capped"),
        ),
    ];

    for (case, name, extra, image_tags, version_tags) in rows {
        let created = create_image(&router, case, name, extra).await;
        let version = created["imageVersion"]
            .as_str()
            .unwrap_or(FIRST_IMAGE_VERSION)
            .to_string();

        // The image's own set is reported by the image-addressed operations, unchanged.
        let (status, image) = get_image(&router, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: reading {name:?} back got {status} {image}"
        );
        assert_eq!(
            image["tags"], image_tags,
            "case {case:?}: the image read reports the image's tag set, got {:?}",
            image["tags"]
        );
        let (status, listed) = list_tags(&router, &expected_image_arn(name)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: listing {name:?}'s tags got {status} {listed}"
        );
        assert_eq!(
            listed["Tags"], image_tags,
            "case {case:?}: the tag listing reports the image's tag set, got {:?}",
            listed["Tags"]
        );

        // And the version that create minted reports the pairs the create supplied.
        assert_version_tags(&router, case, name, &version, &version_tags).await;
    }
}

/// RULE: what a version is associated with is settled when it is MINTED — so the generation
/// a create minted keeps that create's pairs, the generation an update mints is associated
/// with none (the update takes no `tags`), and tagging the IMAGE afterwards changes neither.
/// The answer to a status publication projects the same set the version's read does.
#[tokio::test]
async fn a_generation_keeps_the_pairs_its_own_mint_supplied() {
    let router = emulator();

    let case = "two generations of a tagged image";
    let name = "generations";
    let created = create_image(
        &router,
        case,
        name,
        json!({"tags": {"team": "platform", "tier": "gold"}}),
    )
    .await;
    let created_tags = tag_map(&[("team", "platform"), ("tier", "gold")]);
    let first = created["imageVersion"]
        .as_str()
        .unwrap_or(FIRST_IMAGE_VERSION)
        .to_string();

    // An update mints a FURTHER version, which is the second path a version record is
    // written by; it takes no `tags` input at all.
    poll_until_updatable(&router, name, case).await;
    let (status, updated) = update_image(&router, name, name, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update expected 200, got {status} {updated}"
    );
    let second = updated["imageVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_ne!(
        second, first,
        "case {case:?}: the update mints a further generation, got {updated}"
    );

    assert_version_tags(&router, case, name, &first, &created_tags).await;
    assert_version_tags(&router, case, name, &second, &Value::Null).await;

    // Tagging the IMAGE adds pairs to the image resource, not to any version of it: the
    // taggable-resource ARNs this API accepts name an image
    // (`smithy_query(query="operation", operation="TagResource")`).
    let (status, tagged) = tag_resource(
        &router,
        &expected_image_arn(name),
        tag_map(&[("owner", "payments")]),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: tagging the image expected 204, got {status} {tagged}"
    );
    let (status, image) = get_image(&router, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading {name:?} back got {status} {image}"
    );
    assert_eq!(
        image["tags"],
        tag_map(&[
            ("team", "platform"),
            ("tier", "gold"),
            ("owner", "payments")
        ]),
        "case {case:?}: the image carries the pairs the tagging merged, got {:?}",
        image["tags"]
    );
    assert_version_tags(&router, case, name, &first, &created_tags).await;
    assert_version_tags(&router, case, name, &second, &Value::Null).await;

    // The publication that answers for a version projects the same tag set its read does.
    poll_until_updatable(&router, name, case).await;
    let (status, published) = update_version_status(&router, name, &second, "ACTIVE").await;
    assert_eq!(
        status, 200,
        "case {case:?}: publishing version {second} expected 200, got {status} {published}"
    );
    assert_eq!(
        published["tags"],
        Value::Null,
        "case {case:?}: the publication reports version {second}'s own (empty) set, got {:?}",
        published["tags"]
    );
    let (status, republished) = update_version_status(&router, name, &first, "ACTIVE").await;
    assert_eq!(
        status, 200,
        "case {case:?}: publishing version {first} expected 200, got {status} {republished}"
    );
    assert_eq!(
        republished["tags"], created_tags,
        "case {case:?}: the publication reports version {first}'s own set, got {:?}",
        republished["tags"]
    );
}

/// RULE: the tag set a version projection reports is read off that version's own record, so
/// deleting a sibling version moves neither the pairs the survivor's own mint supplied nor
/// the image's own set.
#[tokio::test]
async fn the_version_surviving_a_delete_keeps_its_own_pairs() {
    let router = emulator();

    let case = "the version left after a sibling is deleted";
    let name = "survivor";
    let created = create_image(
        &router,
        case,
        name,
        json!({"tags": {"team": "platform"}}),
    )
    .await;
    let created_tags = tag_map(&[("team", "platform")]);
    let first = created["imageVersion"]
        .as_str()
        .unwrap_or(FIRST_IMAGE_VERSION)
        .to_string();

    poll_until_updatable(&router, name, case).await;
    let (status, updated) = update_image(&router, name, name, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update expected 200, got {status} {updated}"
    );
    let second = updated["imageVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let (status, deleted) = delete_version(&router, name, &first).await;
    assert_eq!(
        status, 200,
        "case {case:?}: deleting version {first} expected 200, got {status} {deleted}"
    );
    poll_until_version_gone(&router, case, name, &first).await;

    let rows = listed_rows(&router, case, name).await;
    assert_eq!(
        rows.len(),
        1,
        "case {case:?}: one version survives the delete, got {rows:?}"
    );
    // The survivor was minted by the update, which supplies no pairs, so it reports none —
    // and the IMAGE still carries the set its create supplied, which the delete of a
    // version never touched.
    assert_version_tags(&router, case, name, &second, &Value::Null).await;
    let (status, image) = get_image(&router, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading {name:?} back got {status} {image}"
    );
    assert_eq!(
        image["tags"], created_tags,
        "case {case:?}: the image keeps its own tag set, got {:?}",
        image["tags"]
    );
}
