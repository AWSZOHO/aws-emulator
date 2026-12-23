// SPDX-License-Identifier: CC0-1.0

//! Three response-fidelity rules of the ECR Public surface, driven end to end over the
//! wire through the harness in [`crate::repository_image_lifecycle`].
//!
//! 1. `ImageDetail$imageSizeInBytes` is the size of the content a manifest REFERENCES —
//!    the total over the DISTINCT blobs the image is made of, its config blob and its
//!    layer blobs, and for a manifest list the max over the images it references — never
//!    the size of the manifest document itself. A blob's size is the one its descriptor
//!    declares, else the byte count the registry recorded for the blob it stored. Source:
//!    the member's own doc, via
//!    `smithy_query(query="doc", shape="ImageDetail", member="imageSizeInBytes")`:
//!    "The size, in bytes, of the image in the repository. If the image is a manifest
//!    list, this is the max size of all manifests in the list". A list's size is a
//!    statement about other images in the repository, so it follows them as they are
//!    pushed and deleted.
//! 2. `BatchDeleteImage` reports what it removed FULLY identified: one `ImageIdentifier`
//!    per digest-and-tag pair the delete detached, and a digest-only identifier when the
//!    image it removed carried no tag.
//! 3. A response omits a structure member that is neither `@required` nor `@default` and
//!    that the service has not set — `ImageDetail$imageTags` for a manifest that carries
//!    no tag, and `RepositoryCatalogData$marketplaceCertified`, which nothing a caller can
//!    do makes the service state — rather than writing a zero value, so "no statement"
//!    stays distinguishable from "an empty list" and from "false".
//! 4. Every INSTANT a response states is stated to the resolution of one millisecond, so
//!    the epoch-seconds number on the wire carries at most three fractional digits — never
//!    the sub-millisecond part of whatever clock the instant was read from. Source: the
//!    timestamp members' own docs, via `smithy_query(query="shape", shape="Repository")`
//!    and `shape="ImageDetail,ImageTagDetail,AuthorizationData"` — "the date and time, in
//!    JavaScript date format, when the repository was created", "the date and time,
//!    expressed in standard JavaScript date format, that the current image was pushed to
//!    the repository at" and "the Unix time in seconds and milliseconds when the
//!    authorization token expires".
//!
//! Each case names itself and the actual value in its assertion, and every table row
//! differs along what its rule generalises over: the number and size of layers, the
//! ordering and resolvability of a manifest list's children, the number of tags on a
//! deleted image and the way the request names it, which catalog members a create
//! supplies, and — for the instants — the operation that states one, the shape it is
//! stated on and the sub-millisecond part of the instant itself.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use aws_smithy_types::date_time::Format;
use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{
    as_timestamp, API_REGION, MAX_MANIFEST_LIST_ENTRIES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{descriptor, given_manifest_blobs, image_manifest, manifest_list};
use crate::repository_image_lifecycle::{call, call_text, digest_of, ok, refused, service};

/// Create one repository, named for the case.
async fn repository(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateRepository",
        json!({"repositoryName": name}),
        name,
    )
    .await;
}

/// Push `manifest` under `repository_name` with an optional tag, after putting every layer
/// blob it names into the repository.
async fn push(
    router: &MultiServiceRouter,
    repository_name: &str,
    manifest: &str,
    tag: Option<&str>,
    case: &str,
) -> String {
    given_manifest_blobs(router, repository_name, manifest, case).await;
    let mut body = json!({"repositoryName": repository_name, "imageManifest": manifest});
    if let Some(tag) = tag {
        body["imageTag"] = json!(tag);
    }
    ok(router, "PutImage", body, case).await;
    digest_of(manifest)
}

/// The one `imageDetails` entry for `digest`.
async fn detail_of(
    router: &MultiServiceRouter,
    repository_name: &str,
    digest: &str,
    case: &str,
) -> Value {
    let described = ok(
        router,
        "DescribeImages",
        json!({
            "repositoryName": repository_name,
            "imageIds": [{"imageDigest": digest}],
        }),
        case,
    )
    .await;
    described["imageDetails"][0].clone()
}

/// One image manifest, and the `imageSizeInBytes` the blobs its descriptors name add up
/// to.
struct SizeCase {
    case: &'static str,
    manifest: String,
    expected: Option<i64>,
}

#[tokio::test]
async fn image_size_in_bytes_totals_the_blobs_the_manifest_references() {
    let router = service();
    repository(&router, "sizes/images").await;

    let cases = [
        SizeCase {
            case: "one layer",
            manifest: image_manifest("one-layer", 7, &[209]),
            expected: Some(216),
        },
        SizeCase {
            case: "three layers of different sizes",
            manifest: image_manifest("three-layers", 7, &[1, 1024, 65_536]),
            expected: Some(66_568),
        },
        SizeCase {
            case: "a config blob far larger than the layers",
            manifest: image_manifest("fat-config", 10_000_000, &[12, 30]),
            expected: Some(10_000_042),
        },
        SizeCase {
            // No layer content at all: the image is its config blob, so that is its size.
            case: "no layers at all",
            manifest: image_manifest("no-layers", 7, &[]),
            expected: Some(7),
        },
        SizeCase {
            case: "a layer past the 32-bit range, since the member is a long",
            manifest: image_manifest("big-layer", 7, &[4_294_967_296, 1]),
            expected: Some(4_294_967_304),
        },
        SizeCase {
            case: "a docker v2 manifest, not an oci one",
            manifest: json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
                "config": descriptor(
                    "application/vnd.docker.container.image.v1+json",
                    "docker-config",
                    5_000,
                ),
                "layers": [
                    descriptor(
                        "application/vnd.docker.image.rootfs.diff.tar.gzip",
                        "docker-layer",
                        777,
                    ),
                ],
            })
            .to_string(),
            expected: Some(5_777),
        },
        SizeCase {
            // A document that references no sized content says nothing about an image
            // size, and `imageSizeInBytes` is neither required nor defaulted.
            case: "a schema 1 manifest, whose fsLayers carry no sizes",
            manifest: json!({
                "schemaVersion": 1,
                "name": "legacy",
                "fsLayers": [{"blobSum": "sha256:0"}],
            })
            .to_string(),
            expected: None,
        },
        SizeCase {
            // A descriptor's size is the byte count of its blob, so a value below zero is
            // no byte count at all: what the document does not state about a blob, the
            // registry's own count of the blob it stored does — here the 22 bytes of the
            // layer body `negative-layer-layer-0` the push uploaded.
            case: "a layer size that is not a byte count, counted by the registry instead",
            manifest: image_manifest("negative-layer", 7, &[-1_000, 50]),
            expected: Some(7 + "negative-layer-layer-0".len() as i64 + 50),
        },
        SizeCase {
            // The config descriptor is one of the blobs the total is over, so the same
            // reading holds for it: the registry counted `negative-config-config`.
            case: "a config size that is not a byte count, counted by the registry instead",
            manifest: image_manifest("negative-config", -1, &[50]),
            expected: Some("negative-config-config".len() as i64 + 50),
        },
        SizeCase {
            // The addends come from the request, so the total is computed with checked
            // arithmetic: a total no `long` can represent is reported as unknown, never
            // wrapped to a negative size, and never a panic.
            case: "layer sizes whose total no long can represent",
            manifest: image_manifest("overflowing-layers", 7, &[i64::MAX, i64::MAX]),
            expected: None,
        },
        SizeCase {
            // A descriptor naming no blob at all names nothing the registry could have
            // counted, so the total it belongs to is unknown rather than understated.
            case: "a layer descriptor that declares neither a size nor a digest",
            manifest: json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "layers": [
                    {"mediaType": "application/vnd.oci.image.layer.v1.tar+gzip"},
                    descriptor(
                        "application/vnd.oci.image.layer.v1.tar+gzip",
                        "sized-layer",
                        5,
                    ),
                ],
            })
            .to_string(),
            expected: None,
        },
        SizeCase {
            // A JSON document that references neither layers nor manifests states the
            // size of nothing. (A body that is not JSON at all never reaches this
            // question: `PutImage` refuses it — see `tests/all/json_document_members.rs`.)
            case: "a json document that references nothing",
            manifest: json!({"schemaVersion": 2, "note": "not a manifest at all"}).to_string(),
            expected: None,
        },
    ];

    for (index, size_case) in cases.iter().enumerate() {
        let case = size_case.case;
        let digest = push(
            &router,
            "sizes/images",
            &size_case.manifest,
            Some(&format!("v{index}")),
            case,
        )
        .await;
        let detail = detail_of(&router, "sizes/images", &digest, case).await;
        assert_eq!(
            detail["imageSizeInBytes"].as_i64(),
            size_case.expected,
            "case {case:?}: expected imageSizeInBytes {:?}, got {}",
            size_case.expected,
            detail["imageSizeInBytes"]
        );
        if let Some(expected) = size_case.expected {
            assert_ne!(
                expected, size_case.manifest.len() as i64,
                "case {case:?}: the row must distinguish the referenced blob total from \
                 the manifest's own byte length"
            );
        }
    }
}

#[tokio::test]
async fn a_manifest_list_reports_the_max_size_of_the_images_it_references() {
    let router = service();
    repository(&router, "sizes/lists").await;

    // Three single-platform images, pushed first, as a client pushes a manifest list's
    // children before the list itself. Each child's own size is its config blob plus its
    // layers: 17, 507 and 78 bytes.
    let small = image_manifest("small", 7, &[10]);
    let large = image_manifest("large", 7, &[500]);
    let middle = image_manifest("middle", 7, &[70, 1]);
    let small_digest = push(&router, "sizes/lists", &small, Some("small"), "children").await;
    let large_digest = push(&router, "sizes/lists", &large, Some("large"), "children").await;
    let middle_digest = push(&router, "sizes/lists", &middle, Some("middle"), "children").await;

    // Each row is a different set and ordering of referenced children, every one of them
    // held by the repository as a push requires: the answer is the max over them, never the
    // first, the last, or the sum.
    let rows: Vec<(&str, Vec<&str>, Option<i64>)> = vec![
        (
            "largest child last",
            vec![
                small_digest.as_str(),
                middle_digest.as_str(),
                large_digest.as_str(),
            ],
            Some(507),
        ),
        (
            "largest child first",
            vec![
                large_digest.as_str(),
                middle_digest.as_str(),
                small_digest.as_str(),
            ],
            Some(507),
        ),
        (
            "a subset that excludes the largest child",
            vec![small_digest.as_str(), middle_digest.as_str()],
            Some(78),
        ),
        ("a single child", vec![small_digest.as_str()], Some(17)),
        ("an empty list", vec![], None),
    ];

    for (index, (case, children, expected)) in rows.into_iter().enumerate() {
        let list = manifest_list(&children);
        let digest = push(
            &router,
            "sizes/lists",
            &list,
            Some(&format!("list-{index}")),
            case,
        )
        .await;
        let detail = detail_of(&router, "sizes/lists", &digest, case).await;
        assert_eq!(
            detail["imageSizeInBytes"].as_i64(),
            expected,
            "case {case:?}: expected imageSizeInBytes {expected:?}, got {}",
            detail["imageSizeInBytes"]
        );
    }

    // A list may name as many children as the service reads, and no more: at the bound
    // it is read, one past it the document states no size this service reports rather
    // than a max over part of its entries. Source: `state::MAX_MANIFEST_LIST_ENTRIES`.
    // Every entry names a child the repository holds, which is what a push requires, so the
    // padding children are pushed first.
    let mut padding = Vec::new();
    for entry in 0..MAX_MANIFEST_LIST_ENTRIES {
        let child = image_manifest(&format!("padding-{entry}"), 7, &[1]);
        padding.push(push(&router, "sizes/lists", &child, None, "the padding children").await);
    }
    for (case, entry_count, expected) in [
        ("entries exactly at the bound", MAX_MANIFEST_LIST_ENTRIES, Some(507)),
        ("one entry past the bound", MAX_MANIFEST_LIST_ENTRIES + 1, None),
    ] {
        // The held child is the last entry, so an implementation reading only a prefix
        // would answer differently from one reading the whole document.
        let mut children: Vec<&str> = padding
            .iter()
            .take(entry_count - 1)
            .map(String::as_str)
            .collect();
        children.push(large_digest.as_str());
        assert_eq!(
            children.len(),
            entry_count,
            "case {case:?}: the row must name {entry_count} children"
        );
        let list = manifest_list(&children);
        // The tag is only a label for the pushed list; it is spelled from the case with the
        // spaces replaced, because an image tag is admitted from the character set an ECR
        // tag is composed of (letters, digits, `-`, `_` and `.`) and a space is outside it.
        let tag = case.replace(' ', "-");
        let digest = push(&router, "sizes/lists", &list, Some(&tag), case).await;
        let detail = detail_of(&router, "sizes/lists", &digest, case).await;
        assert_eq!(
            detail["imageSizeInBytes"].as_i64(),
            expected,
            "case {case:?}: expected imageSizeInBytes {expected:?}, got {}",
            detail["imageSizeInBytes"]
        );
    }

    // Naming one child repeatedly is naming it once.
    let repeated = manifest_list(&[
        small_digest.as_str(),
        small_digest.as_str(),
        small_digest.as_str(),
    ]);
    let repeated_digest = push(
        &router,
        "sizes/lists",
        &repeated,
        Some("repeated"),
        "the same child named three times",
    )
    .await;
    let detail = detail_of(
        &router,
        "sizes/lists",
        &repeated_digest,
        "the same child named three times",
    )
    .await;
    assert_eq!(
        detail["imageSizeInBytes"].as_i64(),
        Some(17),
        "case {:?}: expected the child's own size, got {detail}",
        "the same child named three times"
    );
}

#[tokio::test]
async fn a_manifest_list_follows_the_children_it_references() {
    let router = service();
    repository(&router, "sizes/order").await;

    // A list may only be pushed over children the repository already holds, so a list
    // pushed BEFORE them is refused and nothing is stored for it.
    let small = image_manifest("ordered-small", 7, &[10]);
    let large = image_manifest("ordered-large", 7, &[640]);
    let small_digest = digest_of(&small);
    let large_digest = digest_of(&large);
    let list = manifest_list(&[small_digest.as_str(), large_digest.as_str()]);
    let list_digest = digest_of(&list);
    refused(
        &router,
        "PutImage",
        json!({
            "repositoryName": "sizes/order",
            "imageManifest": list,
            "imageTag": "index",
        }),
        "ReferencedImagesNotFoundException",
        "list first",
    )
    .await;

    // Each child is pushed, and then the list over them states the max of their sizes.
    for (case, manifest, tag) in [
        ("the smaller child arrives", &small, "small"),
        ("the larger child arrives", &large, "large"),
    ] {
        push(&router, "sizes/order", manifest, Some(tag), case).await;
    }
    push(&router, "sizes/order", &list, Some("index"), "the list over its children").await;
    let detail = detail_of(
        &router,
        "sizes/order",
        &list_digest,
        "the list over its children",
    )
    .await;
    assert_eq!(
        detail["imageSizeInBytes"].as_i64(),
        Some(647),
        "case {:?}: expected the max of the children's sizes, got {detail}",
        "the list over its children"
    );

    // And a child that leaves stops counting: deleting the largest leaves the next.
    ok(
        &router,
        "BatchDeleteImage",
        json!({
            "repositoryName": "sizes/order",
            "imageIds": [{"imageDigest": large_digest}],
        }),
        "the larger child leaves",
    )
    .await;
    let after = detail_of(&router, "sizes/order", &list_digest, "the larger child leaves").await;
    assert_eq!(
        after["imageSizeInBytes"].as_i64(),
        Some(17),
        "case {:?}: expected the remaining child's size, got {after}",
        "the larger child leaves"
    );
}

/// One `BatchDeleteImage` call, and the digest-and-tag pairs it must report.
struct DeleteCase {
    case: &'static str,
    /// The tags the stored image carries before the delete.
    tags: Vec<&'static str>,
    /// Whether the request names the image by digest.
    by_digest: bool,
    /// The tag the request names, if any.
    by_tag: Option<&'static str>,
    /// The tags the reported identifiers must carry; empty means one identifier with no
    /// `imageTag` at all.
    reported_tags: Vec<&'static str>,
}

#[tokio::test]
async fn batch_delete_image_reports_every_digest_and_tag_pair_it_removed() {
    let cases = [
        DeleteCase {
            case: "one tag, deleted by digest",
            tags: vec!["probe-tag"],
            by_digest: true,
            by_tag: None,
            reported_tags: vec!["probe-tag"],
        },
        DeleteCase {
            case: "three tags, deleted by digest",
            tags: vec!["alpha", "beta", "gamma"],
            by_digest: true,
            by_tag: None,
            reported_tags: vec!["alpha", "beta", "gamma"],
        },
        DeleteCase {
            case: "no tag at all, deleted by digest",
            tags: vec![],
            by_digest: true,
            by_tag: None,
            reported_tags: vec![],
        },
        DeleteCase {
            case: "two tags, one of them deleted by tag",
            tags: vec!["keep", "remove"],
            by_digest: false,
            by_tag: Some("remove"),
            reported_tags: vec!["remove"],
        },
        DeleteCase {
            case: "the last tag, deleted by tag",
            tags: vec!["only"],
            by_digest: false,
            by_tag: Some("only"),
            reported_tags: vec!["only"],
        },
        DeleteCase {
            case: "two tags, named by digest and one tag together",
            tags: vec!["first", "second"],
            by_digest: true,
            by_tag: Some("second"),
            reported_tags: vec!["first", "second"],
        },
    ];

    for (index, delete_case) in cases.iter().enumerate() {
        let router = service();
        let case = delete_case.case;
        let repository_name = format!("deletes/case{index:02}");
        repository(&router, &repository_name).await;

        let manifest = image_manifest(case, 7, &[11, 22]);
        let digest = digest_of(&manifest);
        if delete_case.tags.is_empty() {
            push(&router, &repository_name, &manifest, None, case).await;
        } else {
            for tag in &delete_case.tags {
                push(&router, &repository_name, &manifest, Some(tag), case).await;
            }
        }

        let mut requested = json!({});
        if delete_case.by_digest {
            requested["imageDigest"] = json!(digest);
        }
        if let Some(tag) = delete_case.by_tag {
            requested["imageTag"] = json!(tag);
        }
        let reply = ok(
            &router,
            "BatchDeleteImage",
            json!({"repositoryName": repository_name, "imageIds": [requested]}),
            case,
        )
        .await;

        let reported = reply["imageIds"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected imageIds, got {reply}"))
            .clone();
        assert_eq!(
            reported.len(),
            delete_case.reported_tags.len().max(1),
            "case {case:?}: expected one identifier per removed digest-and-tag pair, \
             got {reply}"
        );
        for identifier in &reported {
            assert_eq!(
                identifier["imageDigest"],
                json!(digest),
                "case {case:?}: every reported identifier carries the digest, got \
                 {identifier}"
            );
        }
        let reported_tags: BTreeSet<String> = reported
            .iter()
            .filter_map(|identifier| identifier["imageTag"].as_str())
            .map(ToString::to_string)
            .collect();
        let expected_tags: BTreeSet<String> = delete_case
            .reported_tags
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            reported_tags, expected_tags,
            "case {case:?}: expected the removed tags {expected_tags:?} to be reported, \
             got {reported_tags:?} in {reply}"
        );
        if delete_case.reported_tags.is_empty() {
            assert_eq!(
                reported[0]["imageTag"],
                Value::Null,
                "case {case:?}: an untagged image is reported by digest alone, got {reply}"
            );
        }
        assert_eq!(
            reply["failures"],
            json!([]),
            "case {case:?}: expected no failures, got {reply}"
        );

        // What was reported is what is gone: a tag the delete did not detach still
        // resolves, and one it did no longer does.
        let surviving: Vec<&str> = delete_case
            .tags
            .iter()
            .copied()
            .filter(|tag| !delete_case.reported_tags.contains(tag))
            .collect();
        for tag in &surviving {
            let described = ok(
                &router,
                "DescribeImages",
                json!({
                    "repositoryName": repository_name,
                    "imageIds": [{"imageTag": tag}],
                }),
                case,
            )
            .await;
            assert_eq!(
                described["imageDetails"][0]["imageDigest"],
                json!(digest),
                "case {case:?}: expected the tag {tag:?} the delete did not report to \
                 still resolve, got {described}"
            );
        }
        for tag in &delete_case.reported_tags {
            let (status, body) = call(
                &router,
                "DescribeImages",
                json!({
                    "repositoryName": repository_name,
                    "imageIds": [{"imageTag": tag}],
                }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the reported tag {tag:?} to be gone, got \
                 {status} with {body}"
            );
        }
        if surviving.is_empty() {
            let left = ok(
                &router,
                "DescribeImages",
                json!({"repositoryName": repository_name}),
                case,
            )
            .await;
            assert_eq!(
                left["imageDetails"],
                json!([]),
                "case {case:?}: expected the image itself to be gone, got {left}"
            );
        }
    }
}

#[tokio::test]
async fn an_image_detail_omits_the_tag_list_of_a_manifest_that_carries_no_tag() {
    let router = service();
    repository(&router, "tags/omitted").await;

    // One row per tag set a stored manifest can have: pushed with no tag at all, pushed
    // with one, pushed with several, and left untagged again because another push moved
    // its last tag away.
    let untagged = image_manifest("untagged", 7, &[3]);
    let untagged_digest = push(&router, "tags/omitted", &untagged, None, "no tag at all").await;
    let detail = detail_of(&router, "tags/omitted", &untagged_digest, "no tag at all").await;
    assert!(
        detail.get("imageTags").is_none(),
        "case {:?}: expected no imageTags member at all, got {detail}",
        "no tag at all"
    );

    // The same manifest, now pushed with a tag: the member appears, so the omission is
    // about an image with no tags and not about dropping the member.
    push(
        &router,
        "tags/omitted",
        &untagged,
        Some("first"),
        "one tag",
    )
    .await;
    let detail = detail_of(&router, "tags/omitted", &untagged_digest, "one tag").await;
    assert_eq!(
        detail["imageTags"],
        json!(["first"]),
        "case {:?}: expected the one tag to be reported, got {detail}",
        "one tag"
    );
    push(
        &router,
        "tags/omitted",
        &untagged,
        Some("second"),
        "two tags",
    )
    .await;
    let detail = detail_of(&router, "tags/omitted", &untagged_digest, "two tags").await;
    assert_eq!(
        detail["imageTags"],
        json!(["first", "second"]),
        "case {:?}: expected both tags to be reported, got {detail}",
        "two tags"
    );

    // A tag is mutable, so pushing both of them onto another manifest leaves the first
    // one with no tag: the member goes away again.
    let other = image_manifest("other", 7, &[4]);
    for tag in ["first", "second"] {
        push(&router, "tags/omitted", &other, Some(tag), "the tags move").await;
    }
    let detail = detail_of(&router, "tags/omitted", &untagged_digest, "the tags move").await;
    assert!(
        detail.get("imageTags").is_none(),
        "case {:?}: expected the member to go away with the last tag, got {detail}",
        "the tags move"
    );
}

#[tokio::test]
async fn catalog_data_omits_the_certification_member_the_service_never_set() {
    let router = service();

    // One row per shape of catalog data a create can supply: none at all, one member,
    // every member, and a logo payload (which is the one member the service derives).
    let rows: Vec<(&str, Option<Value>)> = vec![
        ("no catalogData member", None),
        ("an empty catalogData", Some(json!({}))),
        (
            "one text member",
            Some(json!({"description": "a short description"})),
        ),
        (
            "every member a caller may set",
            Some(json!({
                "description": "described",
                "architectures": ["x86-64"],
                "operatingSystems": ["Linux"],
                "aboutText": "about",
                "usageText": "usage",
            })),
        ),
        (
            // `logoImageBlob` travels as base64 on awsJson1_1; this is the byte 0x01.
            "a logo payload",
            Some(json!({"logoImageBlob": "AQ=="})),
        ),
    ];

    for (index, (case, catalog_data)) in rows.into_iter().enumerate() {
        let repository_name = format!("catalog/case{index:02}");
        let mut body = json!({"repositoryName": repository_name});
        if let Some(catalog_data) = catalog_data.clone() {
            body["catalogData"] = catalog_data;
        }
        let created = ok(&router, "CreateRepository", body, case).await;

        let catalog = created["catalogData"]
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a catalogData object, got {created}"));
        assert!(
            !catalog.contains_key("marketplaceCertified"),
            "case {case:?}: expected no marketplaceCertified key at all, got {:?}",
            created["catalogData"]
        );

        // The members the caller did set are still reported, so the omission is about an
        // unset member and not about dropping catalog data.
        if let Some(Value::Object(requested)) = catalog_data {
            for (member, value) in requested {
                if member == "logoImageBlob" {
                    assert!(
                        catalog
                            .get("logoUrl")
                            .and_then(Value::as_str)
                            .is_some_and(|url| !url.is_empty()),
                        "case {case:?}: expected a logo URL derived from the payload, \
                         got {:?}",
                        created["catalogData"]
                    );
                    continue;
                }
                assert_eq!(
                    catalog.get(&member),
                    Some(&value),
                    "case {case:?}: expected the stored {member} to be reported, got {:?}",
                    created["catalogData"]
                );
            }
        }
    }
}

/// One pushed manifest, and the subject this registry must report for it.
struct SubjectCase {
    case: &'static str,
    manifest: String,
    /// The `subjectManifestDigest` a reader must report, or `None` when the document
    /// refers to no subject this registry can name.
    expected: Option<String>,
}

/// An OCI artifact manifest that refers to `subject` — the `subject` descriptor is what an
/// image uses to attach itself to another manifest — or, when `subject` is `None`, the same
/// document without one.
fn referrer(name: &str, subject: Option<Value>) -> String {
    let mut document: Value = serde_json::from_str(&image_manifest(name, 9, &[31]))
        .expect("the shared builder makes a JSON document");
    if let Some(subject) = subject {
        document["subject"] = subject;
    }
    document.to_string()
}

#[tokio::test]
async fn an_image_reports_the_subject_its_own_manifest_refers_to() {
    // `ImageDetail$subjectManifestDigest` is "the digest of the manifest that this image
    // refers to as its subject", which is a statement the PUSHED DOCUMENT makes, so it is
    // read out of that document and reported by every reader of the image — and absent for
    // a manifest that refers to no subject. The rows differ along what the document says:
    // no subject at all, a subject naming a manifest in the repository, one naming a
    // manifest that is not, a digest spelled in upper-case hex (a digest is the same digest
    // either way), and `subject` values that name no digest at all, which state no subject.
    let router = service();
    let repository_name = "subjects/images";
    repository(&router, repository_name).await;

    let target = image_manifest("subject-target", 9, &[41]);
    let target_digest = push(&router, repository_name, &target, Some("target"), "the target").await;
    let absent_digest =
        "sha256:1111111111111111111111111111111111111111111111111111111111111111".to_string();
    let mixed_case = format!("sha256:{}", "ABCDEF0123456789".repeat(4));

    let cases = vec![
        SubjectCase {
            case: "a manifest with no subject descriptor",
            manifest: referrer("subject-none", None),
            expected: None,
        },
        SubjectCase {
            case: "a subject naming a manifest this repository holds",
            manifest: referrer(
                "subject-held",
                Some(json!({
                    "mediaType": "application/vnd.oci.image.manifest.v1+json",
                    "digest": target_digest,
                    "size": 1,
                })),
            ),
            expected: Some(target_digest.clone()),
        },
        SubjectCase {
            case: "a subject naming a manifest this repository does not hold",
            manifest: referrer(
                "subject-absent",
                Some(json!({
                    "mediaType": "application/vnd.oci.image.manifest.v1+json",
                    "digest": absent_digest,
                    "size": 1,
                })),
            ),
            // The subject is what the document says, not what the registry holds: nothing
            // in the model makes the member a claim that the subject is present.
            expected: Some(absent_digest.clone()),
        },
        SubjectCase {
            case: "a subject whose hex is upper case",
            manifest: referrer(
                "subject-mixed-case",
                Some(json!({"digest": mixed_case.clone(), "size": 1})),
            ),
            expected: Some(mixed_case.to_ascii_lowercase()),
        },
        SubjectCase {
            case: "a subject descriptor naming no digest",
            manifest: referrer("subject-no-digest", Some(json!({"size": 1}))),
            expected: None,
        },
        SubjectCase {
            case: "a subject whose digest is not a digest",
            manifest: referrer(
                "subject-not-a-digest",
                Some(json!({"digest": "not-a-digest"})),
            ),
            expected: None,
        },
        SubjectCase {
            case: "a subject that is not a descriptor at all",
            manifest: referrer("subject-not-an-object", Some(json!("the other manifest"))),
            expected: None,
        },
    ];

    for (index, case) in cases.into_iter().enumerate() {
        // Short, pattern-safe tags: what the row varies is the manifest, not the tag.
        let tag = format!("subject-{index}");
        let digest = push(
            &router,
            repository_name,
            &case.manifest,
            Some(&tag),
            case.case,
        )
        .await;

        // The push reports it on the image it stored...
        let pushed = ok(
            &router,
            "PutImage",
            json!({
                "repositoryName": repository_name,
                "imageManifest": case.manifest,
                "imageTag": format!("{tag}-again"),
            }),
            case.case,
        )
        .await;
        assert_eq!(
            pushed["image"]["subjectManifestDigest"]
                .as_str()
                .map(ToString::to_string),
            case.expected,
            "case {:?}: expected the pushed image to report its subject, got {pushed}",
            case.case
        );

        // ...and so does every later read of the image.
        let detail = detail_of(&router, repository_name, &digest, case.case).await;
        assert_eq!(
            detail["subjectManifestDigest"]
                .as_str()
                .map(ToString::to_string),
            case.expected,
            "case {:?}: expected the described image to report its subject, got {detail}",
            case.case
        );
        assert_eq!(
            detail.get("subjectManifestDigest").is_some(),
            case.expected.is_some(),
            "case {:?}: expected the member to be absent exactly when the document states \
             no subject, got {detail}",
            case.case
        );
    }
}

/// Every member of this service's shapes that states an INSTANT, as the awsJson1_1 wire
/// spells it.
///
/// Source: the modelled shapes, via `smithy_query(query="shape",
/// shape="Repository,ImageDetail,ImageTagDetail,AuthorizationData")` —
/// `Repository$createdAt` and `ImageTagDetail$createdAt` (both `CreationTimestamp`),
/// `ImageDetail$imagePushedAt`, which `ReferencedImageDetail` carries under the same
/// name (`PushTimestamp`), `AuthorizationData$expiresAt` (`ExpirationTimestamp`) and
/// `ImageDetail$scheduledDeletionAt` (`Timestamp`). No member of the list carries a
/// `@timestampFormat` override, so on this protocol each is an epoch-seconds number.
const TIMESTAMP_MEMBERS: [&str; 4] = [
    "createdAt",
    "imagePushedAt",
    "expiresAt",
    "scheduledDeletionAt",
];

/// How far a reported instant may sit from the test's own reading of the clock and still
/// be this call's instant: generous, because what is under test is the RENDERING and not
/// how fast the host runs.
const CLOCK_WINDOW: Duration = Duration::from_secs(600);

/// Every epoch-seconds number `body` states for `member`, as the TEXT the wire carries.
///
/// The text is what a client's parser reads, and parsing it into a number and printing
/// that back cannot stand in for it: the fractional digits are exactly what is asserted.
fn rendered_instants(body: &str, member: &str) -> Vec<String> {
    let needle = format!("\"{member}\":");
    let mut rendered = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find(&needle) {
        let after = &rest[at + needle.len()..];
        let end = after.find([',', '}', ']']).unwrap_or(after.len());
        rendered.push(after[..end].trim().to_string());
        rest = &after[end..];
    }
    rendered
}

/// The epoch-seconds rendering of one instant, in whole milliseconds.
fn assert_millisecond_rendering(rendered: &str, member: &str, case: &str) {
    let (whole, fraction) = match rendered.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (rendered, None),
    };
    assert!(
        !whole.is_empty() && whole.bytes().all(|byte| byte.is_ascii_digit()),
        "case {case:?}: expected {member} to be an epoch-seconds number, got {rendered:?}"
    );
    if let Some(fraction) = fraction {
        assert!(
            !fraction.is_empty()
                && fraction.len() <= 3
                && fraction.bytes().all(|byte| byte.is_ascii_digit()),
            "case {case:?}: expected {member} to state an instant to millisecond \
             resolution, so at most three fractional digits, got {rendered:?}"
        );
    }
}

/// Seconds since the Unix epoch, as a floating-point reading of the test's own clock.
fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock is after the Unix epoch")
        .as_secs_f64()
}

/// One response that states at least one instant.
struct InstantRow {
    case: &'static str,
    operation: &'static str,
    body: Value,
    member: &'static str,
    least: usize,
}

#[tokio::test]
async fn every_reported_instant_is_rendered_to_millisecond_resolution() {
    let router = service();
    let images = "instants/images";
    repository(&router, images).await;
    // Four pushes and three creates, so the rows below render several INDEPENDENT clock
    // readings rather than one: the sub-millisecond part of a reading is whatever the
    // host clock happened to carry, and no answer may state it.
    for index in 0..4 {
        let manifest = image_manifest(&format!("instant-{index}"), 7, &[i64::from(index) + 1]);
        push(&router, images, &manifest, Some(&format!("v{index}")), "pushes").await;
    }
    repository(&router, "instants/second").await;
    repository(&router, "instants/doomed").await;

    // Each row is a different operation, shape and member stating an instant.
    let rows = vec![
        InstantRow {
            case: "the create that mints a repository",
            operation: "CreateRepository",
            body: json!({"repositoryName": "instants/created-now"}),
            member: "createdAt",
            least: 1,
        },
        InstantRow {
            case: "every element of a page of repositories",
            operation: "DescribeRepositories",
            body: json!({}),
            member: "createdAt",
            least: 4,
        },
        InstantRow {
            case: "every element of a page of images",
            operation: "DescribeImages",
            body: json!({"repositoryName": images}),
            member: "imagePushedAt",
            least: 4,
        },
        InstantRow {
            case: "every tag entry of a page of image tags",
            operation: "DescribeImageTags",
            body: json!({"repositoryName": images}),
            member: "createdAt",
            least: 4,
        },
        InstantRow {
            case: "the image a tag entry describes, nested in the tag detail",
            operation: "DescribeImageTags",
            body: json!({"repositoryName": images}),
            member: "imagePushedAt",
            least: 4,
        },
        InstantRow {
            case: "a freshly minted authorization token",
            operation: "GetAuthorizationToken",
            body: json!({}),
            member: "expiresAt",
            least: 1,
        },
        InstantRow {
            case: "the repository a delete reports back",
            operation: "DeleteRepository",
            body: json!({"repositoryName": "instants/doomed"}),
            member: "createdAt",
            least: 1,
        },
    ];

    for row in rows {
        let case = row.case;
        let (status, body) = call_text(&router, row.operation, row.body.clone(), API_REGION).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {} to answer 200, got {status} with {body:?}",
            row.operation
        );
        let rendered = rendered_instants(&body, row.member);
        assert!(
            rendered.len() >= row.least,
            "case {case:?}: expected at least {} {} values in the response, got \
             {rendered:?} in {body:?}",
            row.least,
            row.member
        );
        // The member the row is about, and every other member of the response that
        // states an instant: one rule covers all of them.
        for member in TIMESTAMP_MEMBERS {
            for value in rendered_instants(&body, member) {
                assert_millisecond_rendering(&value, member, case);
            }
        }
    }
}

#[tokio::test]
async fn a_reported_instant_is_this_registry_s_own_clock_reading() {
    let router = service();
    let before = unix_now();
    let created = ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": "instants/clock"}),
        "the clock reading a create states",
    )
    .await;
    let after = unix_now();

    let reported = created["repository"]["createdAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("expected a createdAt number, got {created}"));
    assert!(
        reported >= before - CLOCK_WINDOW.as_secs_f64()
            && reported <= after + CLOCK_WINDOW.as_secs_f64(),
        "case {:?}: expected createdAt to be this call's instant, between {before} and \
         {after}, got {reported}",
        "the clock reading a create states"
    );
}

#[tokio::test]
async fn one_repository_states_one_created_instant_on_every_path() {
    let router = service();
    let name = "instants/stable";
    let (_, created_body) = call_text(
        &router,
        "CreateRepository",
        json!({"repositoryName": name}),
        API_REGION,
    )
    .await;
    let created = rendered_instants(&created_body, "createdAt");
    let case = "the instant a create states, read back";
    assert_eq!(
        created.len(),
        1,
        "case {case:?}: expected one createdAt in the create's answer, got \
         {created:?} in {created_body:?}"
    );

    // Every later read of the same repository states the same instant, in the same text:
    // the stamp is a label the record carries, not a value recomputed per answer.
    for (reader, body) in [
        ("DescribeRepositories", json!({})),
        (
            "DescribeRepositories",
            json!({"repositoryNames": [name]}),
        ),
        ("DeleteRepository", json!({"repositoryName": name})),
    ] {
        let (status, answered) = call_text(&router, reader, body.clone(), API_REGION).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {reader} to answer 200, got {status} with {answered:?}"
        );
        let read_back = rendered_instants(&answered, "createdAt");
        assert!(
            read_back.contains(&created[0]),
            "case {case:?}: expected {reader} to state the created instant {:?}, got \
             {read_back:?} in {answered:?}",
            created[0]
        );
    }
}

/// One stored instant and the instant this service REPORTS for it.
struct TruncationCase {
    case: &'static str,
    since_epoch: Duration,
    expected_millis: i64,
}

#[test]
fn a_reported_instant_drops_the_sub_millisecond_part_of_the_clock() {
    // A host clock reads nanoseconds; this API states milliseconds. The rows differ
    // along the sub-millisecond part of the reading and the magnitude of the instant,
    // including the epoch itself and an instant past the range a 32-bit second count
    // covers.
    let base = Duration::from_secs(1_700_000_000);
    let cases = [
        TruncationCase {
            case: "the epoch itself",
            since_epoch: Duration::ZERO,
            expected_millis: 0,
        },
        TruncationCase {
            case: "a whole second",
            since_epoch: base,
            expected_millis: 1_700_000_000_000,
        },
        TruncationCase {
            case: "one nanosecond past a whole second",
            since_epoch: base + Duration::from_nanos(1),
            expected_millis: 1_700_000_000_000,
        },
        TruncationCase {
            case: "one nanosecond short of the first whole millisecond",
            since_epoch: base + Duration::from_nanos(999_999),
            expected_millis: 1_700_000_000_000,
        },
        TruncationCase {
            case: "a whole millisecond",
            since_epoch: base + Duration::from_millis(652),
            expected_millis: 1_700_000_000_652,
        },
        TruncationCase {
            case: "a millisecond and a half",
            since_epoch: base + Duration::from_micros(652_500),
            expected_millis: 1_700_000_000_652,
        },
        TruncationCase {
            case: "the microsecond-precision reading of the reported divergence",
            since_epoch: base + Duration::from_nanos(652_068_900),
            expected_millis: 1_700_000_000_652,
        },
        TruncationCase {
            case: "one nanosecond short of the next second",
            since_epoch: base + Duration::new(0, 999_999_999),
            expected_millis: 1_700_000_000_999,
        },
        TruncationCase {
            case: "an instant past the range a 32-bit second count covers",
            since_epoch: Duration::from_secs(4_294_967_296) + Duration::from_nanos(123_456_789),
            expected_millis: 4_294_967_296_123,
        },
    ];

    for TruncationCase {
        case,
        since_epoch,
        expected_millis,
    } in cases
    {
        let reported = as_timestamp(SystemTime::UNIX_EPOCH + since_epoch);
        let reported_millis =
            reported.secs() * 1_000 + i64::from(reported.subsec_nanos() / 1_000_000);
        assert_eq!(
            reported.subsec_nanos() % 1_000_000,
            0,
            "case {case:?}: expected a whole number of milliseconds, got \
             {reported_millis} ms and {} ns over",
            reported.subsec_nanos() % 1_000_000
        );
        assert_eq!(
            reported_millis, expected_millis,
            "case {case:?}: expected the instant {expected_millis} ms after the epoch, \
             got {reported_millis}"
        );
        let rendered = reported
            .fmt(Format::EpochSeconds)
            .unwrap_or_else(|error| panic!("case {case:?}: the instant renders ({error})"));
        assert_millisecond_rendering(&rendered, "an epoch-seconds timestamp", case);
    }
}
