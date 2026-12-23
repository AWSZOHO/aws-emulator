// SPDX-License-Identifier: CC0-1.0

//! The gallery's registry API at the emulator's OWN endpoint, driven through the front door a
//! client reaches this emulator at.
//!
//! The sibling suite `published_gallery_address::dialled_authority` dials the address this
//! registry PUBLISHES and performs the whole handshake over a real socket. This one drives the
//! same plane through the router itself, which is the other address it answers at: a client that
//! reached this emulator's own endpoint and composed a path on this registry's alias speaks the
//! registry API there too (`crate::service::registry_v2`), and one route decides both addresses'
//! answers.
//!
//! The rules under test:
//!
//! 1. a request that presents no bearer token is answered `401` with the
//!    `Www-Authenticate: Bearer realm=…,service=…` challenge that says where to fetch one;
//! 2. the token endpoint answers a token to a client that presents nothing at all (the anonymous
//!    pull a public registry serves) and refuses a `docker login` credential this registry never
//!    issued;
//! 3. a token holder reads the manifest the control plane stored — by tag and by digest, with
//!    the stored digest and the pushed media type stated on the answer, and with a `HEAD`
//!    reporting the same without the bytes — the tags the repository carries, and the blob bytes
//!    the manifest references;
//! 4. a path naming a registry alias or a repository this registry does not hold answers `404`,
//!    whatever the rest of it spells.
//!
//! The BARE version check (`GET /v2/`) is not among them at THIS address: it names no registry,
//! and the private registry's own `/v2` plane claims it at the emulator's shared endpoint, so
//! this gallery answers it at the address it publishes instead — where the sibling suite
//! `dialled_authority` drives it.
//!
//! Every case goes through the wire: nothing reaches into the state struct.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_image_lifecycle::{ok, registry_alias, service};

/// The repository the images of this suite are pushed into.
const REPOSITORY: &str = "team/gallery-api";

/// The tag the pushed manifest carries.
const IMAGE_TAG: &str = "v1.0";

/// The media type the pushed manifest declares, which is what the registry API serves it under.
const MANIFEST_MEDIA_TYPE: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The address every request of this suite states as the host it reached — an HTTP/1.1 request
/// carries one, and it is what the `401` challenge names its realm on.
const REACHED_AT: &str = "127.0.0.1:9297";

/// One request to the gallery's registry API at this emulator's own endpoint: the status, the
/// response fields and the body the plane answered with.
async fn registry_request(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    fields: &[(&str, &str)],
) -> (u16, Vec<(String, String)>, Vec<u8>) {
    registry_request_with_body(router, case, method, path, fields, Vec::new()).await
}

/// [`registry_request`] carrying a body, which is what a push sends.
async fn registry_request_with_body(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    fields: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", REACHED_AT);
    for (name, value) in fields {
        request = request.header(*name, *value);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .unwrap_or_else(|error| panic!("case {case:?}: a well-formed request: {error}"));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_ascii_lowercase(),
                String::from_utf8_lossy(value.as_bytes()).to_string(),
            )
        })
        .collect();
    (status, answered, response.into_body().to_vec())
}

/// The value of the response field `name`, or `None` when the answer carried none.
fn field(fields: &[(String, String)], name: &str) -> Option<String> {
    fields
        .iter()
        .find(|(field, _value)| field == name)
        .map(|(_field, value)| value.clone())
}

/// The `realm` and the `service` a `Www-Authenticate: Bearer` challenge names.
fn challenge(case: &str, fields: &[(String, String)]) -> (String, String) {
    let challenge = field(fields, "www-authenticate").unwrap_or_else(|| {
        panic!("case {case:?}: expected a Www-Authenticate field, got {fields:?}")
    });
    let (scheme, parameters) = challenge
        .split_once(' ')
        .unwrap_or_else(|| panic!("case {case:?}: expected a challenge scheme, got {challenge:?}"));
    assert!(
        scheme.eq_ignore_ascii_case("bearer"),
        "case {case:?}: expected the Bearer scheme a public registry challenges with, got \
         {challenge:?}"
    );
    let parameter = |name: &str| {
        parameters
            .split(',')
            .filter_map(|entry| entry.split_once('='))
            .find(|(key, _value)| key.trim().eq_ignore_ascii_case(name))
            .map(|(_key, value)| value.trim().trim_matches('"').to_string())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {name:?} in the challenge, got {challenge:?}")
            })
    };
    (parameter("realm"), parameter("service"))
}

/// The path a realm URL names, for a realm this plane published on an address of its own.
fn realm_path(case: &str, realm: &str) -> String {
    let after_scheme = realm
        .split_once("://")
        .map(|(_scheme, rest)| rest)
        .unwrap_or_else(|| panic!("case {case:?}: expected a realm URL, got {realm:?}"));
    let (_authority, path) = after_scheme
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected a path in the realm {realm:?}"));
    format!("/{path}")
}

/// Push one image into [`REPOSITORY`]: the layer it references, then the manifest, exactly as a
/// client pushes one. Answers the layer's bytes, the layer digest and the manifest digest.
async fn given_an_image(router: &MultiServiceRouter, case: &str) -> (Vec<u8>, String, String) {
    let layer = b"the layer this image references".to_vec();
    let layer_digest = format!("sha256:{:x}", Sha256::digest(&layer));
    ok(
        router,
        "CreateRepository",
        json!({"repositoryName": REPOSITORY}),
        case,
    )
    .await;
    let opened = ok(
        router,
        "InitiateLayerUpload",
        json!({"repositoryName": REPOSITORY}),
        case,
    )
    .await;
    let upload_id = opened["uploadId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an upload id, got {opened}"))
        .to_string();
    ok(
        router,
        "UploadLayerPart",
        json!({
            "repositoryName": REPOSITORY,
            "uploadId": upload_id,
            "partFirstByte": 0,
            "partLastByte": layer.len() - 1,
            "layerPartBlob": aws_smithy_types::base64::encode(&layer[..]),
        }),
        case,
    )
    .await;
    ok(
        router,
        "CompleteLayerUpload",
        json!({
            "repositoryName": REPOSITORY,
            "uploadId": upload_id,
            "layerDigests": [layer_digest],
        }),
        case,
    )
    .await;
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": MANIFEST_MEDIA_TYPE,
        "config": {"digest": layer_digest, "size": layer.len()},
        "layers": [{"digest": layer_digest, "size": layer.len()}],
    })
    .to_string();
    let pushed = ok(
        router,
        "PutImage",
        json!({
            "repositoryName": REPOSITORY,
            "imageManifest": manifest,
            "imageTag": IMAGE_TAG,
        }),
        case,
    )
    .await;
    let digest = pushed["image"]["imageId"]["imageDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the pushed digest, got {pushed}"))
        .to_string();
    (layer, layer_digest, digest)
}

#[tokio::test]
async fn the_registry_api_answers_a_pull_from_what_the_control_plane_stored() {
    let router = service();
    let case = "a pushed image";
    let (layer, layer_digest, digest) = given_an_image(&router, case).await;
    let alias = registry_alias();
    let repository_path = format!("{alias}/{REPOSITORY}");

    // 1. A pull that presents no credential is challenged, and the challenge says where to
    //    fetch one.
    let manifest_path = format!("/v2/{repository_path}/manifests/{IMAGE_TAG}");
    let (status, fields, _body) =
        registry_request(&router, case, "GET", &manifest_path, &[]).await;
    assert_eq!(
        status, 401,
        "case {case:?}: expected a pull with no credential to be challenged, got {status} with \
         {fields:?}"
    );
    let (realm, service_named) = challenge(case, &fields);
    assert_eq!(
        service_named,
        service_common::data_plane_addressing::host_only(REACHED_AT),
        "case {case:?}: expected the challenge to name the host the request reached, got \
         {fields:?}"
    );

    // 2. The token endpoint answers anyone — the anonymous pull a public registry serves.
    let token_path = realm_path(case, &realm);
    let (status, _fields, body) = registry_request(&router, case, "GET", &token_path, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the realm to answer a token, got {status}"
    );
    let answered: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a token document ({error})"));
    let token = answered["token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a token, got {answered}"))
        .to_string();
    assert_eq!(
        answered["access_token"].as_str(),
        Some(token.as_str()),
        "case {case:?}: expected the OAuth2 spelling to carry the same token, got {answered}"
    );
    let bearer = format!("Bearer {token}");
    let authorized: [(&str, &str); 1] = [("authorization", bearer.as_str())];

    // A `docker login` credential whose PASSWORD this registry never issued still gets a token —
    // the token endpoint of a public registry answers anyone, which is what makes an anonymous
    // pull work — but that token reads and does not push, which is the barrier a corrupted
    // password meets (pinned by `a_push_over_the_registry_api_takes_a_logged_in_token_…`). A
    // pair naming another USER names no login of this registry at all.
    let forged = format!(
        "Basic {}",
        aws_smithy_types::base64::encode("AWS:never-issued")
    );
    let (status, fields, _body) = registry_request(
        &router,
        "a password this registry never issued",
        "GET",
        &token_path,
        &[("authorization", forged.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case: expected the token endpoint to answer any client, got {status} with {fields:?}"
    );
    let wrong_user = format!(
        "Basic {}",
        aws_smithy_types::base64::encode("someone-else:never-issued")
    );
    let (status, fields, _body) = registry_request(
        &router,
        "a login naming another user",
        "GET",
        &token_path,
        &[("authorization", wrong_user.as_str())],
    )
    .await;
    assert_eq!(
        status, 401,
        "case: expected a login naming another user to be refused, got {status} with {fields:?}"
    );

    // The plane states the API version a client reads to discover a v2 registry on every answer
    // it serves.
    let (status, fields, _body) = registry_request(
        &router,
        case,
        "GET",
        &format!("/v2/{repository_path}/tags/list"),
        &authorized,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the token holder to be served, got {status}"
    );
    assert_eq!(
        field(&fields, "docker-distribution-api-version").as_deref(),
        Some("registry/2.0"),
        "case {case:?}: expected the API version a client reads to discover a v2 registry, got \
         {fields:?}"
    );

    // 3. The manifest, by tag and by digest, with the stored digest and the pushed media type
    //    stated on the answer — and a `HEAD` reporting the same without the bytes.
    for reference in [IMAGE_TAG.to_string(), digest.clone()] {
        let path = format!("/v2/{repository_path}/manifests/{reference}");
        for method in ["GET", "HEAD"] {
            let row = format!("{method} {reference}");
            let (status, fields, body) =
                registry_request(&router, &row, method, &path, &authorized).await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected the manifest at {path:?}, got {status} with {fields:?}"
            );
            assert_eq!(
                field(&fields, "docker-content-digest").as_deref(),
                Some(digest.as_str()),
                "case {row:?}: expected the stored digest beside the manifest, got {fields:?}"
            );
            assert_eq!(
                field(&fields, "content-type").as_deref(),
                Some(MANIFEST_MEDIA_TYPE),
                "case {row:?}: expected the media type the manifest was pushed under, got \
                 {fields:?}"
            );
            match method {
                "HEAD" => assert!(
                    body.is_empty(),
                    "case {row:?}: expected no body on a manifest check, got {} bytes",
                    body.len()
                ),
                _ => {
                    let manifest: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
                        panic!("case {row:?}: expected the manifest document ({error})")
                    });
                    assert_eq!(
                        manifest["layers"][0]["digest"].as_str(),
                        Some(layer_digest.as_str()),
                        "case {row:?}: expected the manifest the push stored, got {manifest}"
                    );
                }
            }
        }
    }

    // The tags the repository carries, and the blob the manifest references.
    let (status, _fields, body) = registry_request(
        &router,
        case,
        "GET",
        &format!("/v2/{repository_path}/tags/list"),
        &authorized,
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: expected the tag listing");
    let listing: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a tag listing ({error})"));
    assert_eq!(
        listing,
        json!({"name": repository_path, "tags": [IMAGE_TAG]}),
        "case {case:?}: expected the tags the control plane reports, got {listing}"
    );

    let (status, fields, served) = registry_request(
        &router,
        case,
        "GET",
        &format!("/v2/{repository_path}/blobs/{layer_digest}"),
        &authorized,
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: expected the blob");
    assert_eq!(
        served, layer,
        "case {case:?}: expected the very bytes the layer upload carried"
    );
    assert_eq!(
        field(&fields, "docker-content-digest").as_deref(),
        Some(layer_digest.as_str()),
        "case {case:?}: expected the blob's own digest on the answer, got {fields:?}"
    );

    // 4. What this registry does not hold answers nothing: a repository this registry never
    //    created, a tag nothing is pushed under, and a blob digest no layer was uploaded for. A
    //    path naming ANOTHER registry's alias is not this gallery's to answer at this shared
    //    address at all — it names no repository of this registry, so nothing here claims it;
    //    the address this gallery publishes answers that one itself (`dialled_authority`).
    let absent: [(&str, String); 3] = [
        (
            "a repository this registry does not hold",
            format!("/v2/{alias}/no-such-repository/manifests/{IMAGE_TAG}"),
        ),
        (
            "a tag nothing is pushed under",
            format!("/v2/{repository_path}/manifests/no-such-tag"),
        ),
        (
            "a blob no layer was uploaded for",
            format!("/v2/{repository_path}/blobs/sha256:{}", "0".repeat(64)),
        ),
    ];
    for (row, path) in absent {
        let (status, _fields, body) =
            registry_request(&router, row, "GET", &path, &authorized).await;
        assert_eq!(
            status, 404,
            "case {row:?}: expected {path:?} to answer 404, got {status}"
        );
        let answered: Value = serde_json::from_slice(&body)
            .unwrap_or_else(|error| panic!("case {row:?}: expected an error document ({error})"));
        assert!(
            answered["errors"][0]["code"].is_string(),
            "case {row:?}: expected the registry API's own error document, got {answered}"
        );
    }

    // And a request that presents no token reaches none of it, whatever it asks for.
    for (row, path) in [
        ("a manifest", format!("/v2/{repository_path}/manifests/{IMAGE_TAG}")),
        ("a tag listing", format!("/v2/{repository_path}/tags/list")),
        (
            "a blob",
            format!("/v2/{repository_path}/blobs/{layer_digest}"),
        ),
    ] {
        let (status, fields, _body) = registry_request(&router, row, "GET", &path, &[]).await;
        assert_eq!(
            status, 401,
            "case {row:?}: expected an unauthenticated client to be challenged, got {status}"
        );
        let (_realm, _service) = challenge(row, &fields);
    }
}

/// A bearer token minted by this gallery's token endpoint, for a client presenting the
/// `docker login` credential `authorization_token` — or nothing at all, which is the anonymous
/// pull a public registry serves.
async fn minted_token(
    router: &MultiServiceRouter,
    case: &str,
    authorization_token: Option<&str>,
) -> String {
    let presented = authorization_token.map(|token| format!("Basic {token}"));
    let fields: Vec<(&str, &str)> = presented
        .as_deref()
        .map(|value| vec![("authorization", value)])
        .unwrap_or_default();
    let (status, _fields, body) = registry_request(router, case, "GET", "/token/", &fields).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the token endpoint to answer a token, got {status}"
    );
    let answered: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a token document ({error})"));
    answered["token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a token, got {answered}"))
        .to_string()
}

#[tokio::test]
async fn a_push_over_the_registry_api_takes_a_logged_in_token_and_is_read_back_by_the_control_plane()
{
    let router = service();
    let case = "a push over the registry API";
    let alias = registry_alias();
    let repository = "team/pushed-over-the-api";
    let repository_path = format!("{alias}/{repository}");
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": repository}),
        case,
    )
    .await;

    // A `docker login` credential whose PASSWORD this registry never issued still gets a token —
    // the token endpoint of a public registry answers anyone, which is what makes an anonymous
    // pull work — but that token reads and does not push. WHICH refusal a push then meets
    // follows from what the client presented: a login this registry does not honour is DENIED,
    // and a client that presented none is challenged to authenticate.
    let anonymous = minted_token(&router, case, None).await;
    let forged = aws_smithy_types::base64::encode("AWS:never-issued");
    let corrupted = minted_token(&router, case, Some(&forged)).await;
    for (row, token, expected) in [
        ("a token minted for no credential at all", &anonymous, 401),
        (
            "a token minted for a password this registry never issued",
            &corrupted,
            400,
        ),
    ] {
        let presented = format!("Bearer {token}");
        let (status, _fields, body) = registry_request(
            &router,
            row,
            "POST",
            &format!("/v2/{repository_path}/blobs/uploads/"),
            &[("authorization", presented.as_str())],
        )
        .await;
        assert_eq!(
            status, expected,
            "case {row:?}: expected a push with a token that authorizes none to answer \
             {expected}, got {status}"
        );
        let answered: Value = serde_json::from_slice(&body)
            .unwrap_or_else(|error| panic!("case {row:?}: expected an error document ({error})"));
        assert_eq!(
            answered["errors"][0]["code"].as_str(),
            Some("DENIED"),
            "case {row:?}: expected the registry API's own code for a push it will not serve, \
             got {answered}"
        );
    }

    // The token a `docker login` credential this registry issued mints DOES push. The credential
    // is the one `GetAuthorizationToken` minted, presented as the registry API takes it: Basic,
    // over the `user:password` the token decodes to.
    let issued = ok(&router, "GetAuthorizationToken", json!({}), case).await;
    let authorization_token = issued["authorizationData"]["authorizationToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an authorization token, got {issued}"))
        .to_string();
    let logged_in = minted_token(&router, case, Some(&authorization_token)).await;
    let bearer = format!("Bearer {logged_in}");
    let authorized: [(&str, &str); 1] = [("authorization", bearer.as_str())];

    // The blob: the session is opened, the bytes are appended, and the session is closed with
    // the digest the client claims for them.
    let (status, fields, _body) = registry_request(
        &router,
        case,
        "POST",
        &format!("/v2/{repository_path}/blobs/uploads/"),
        &authorized,
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected the session to be opened, got {status} with {fields:?}"
    );
    let session = field(&fields, "location")
        .unwrap_or_else(|| panic!("case {case:?}: expected the session's address, got {fields:?}"));
    assert!(
        field(&fields, "docker-upload-uuid").is_some_and(|id| session.ends_with(&id)),
        "case {case:?}: expected the session id to address the session, got {fields:?}"
    );

    let layer = b"the blob a push uploads".to_vec();
    let layer_digest = format!("sha256:{:x}", Sha256::digest(&layer));
    let (status, fields, _body) =
        registry_request_with_body(&router, case, "PATCH", &session, &authorized, layer.clone())
            .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected the bytes to be accepted, got {status} with {fields:?}"
    );
    assert_eq!(
        field(&fields, "range").as_deref(),
        Some(format!("0-{}", layer.len() - 1).as_str()),
        "case {case:?}: expected the range of what arrived, got {fields:?}"
    );

    // A digest that does not address the bytes stores nothing.
    let (status, _fields, _body) = registry_request_with_body(
        &router,
        "a digest that does not address the bytes",
        "PUT",
        &format!("{session}?digest=sha256:{}", "0".repeat(64)),
        &authorized,
        Vec::new(),
    )
    .await;
    assert_eq!(
        status, 400,
        "case: expected a digest that does not address the content to be refused, got {status}"
    );

    let (status, fields, _body) = registry_request_with_body(
        &router,
        case,
        "PUT",
        &format!("{session}?digest={layer_digest}"),
        &authorized,
        Vec::new(),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected the blob to be committed, got {status} with {fields:?}"
    );
    assert_eq!(
        field(&fields, "docker-content-digest").as_deref(),
        Some(layer_digest.as_str()),
        "case {case:?}: expected the blob's own digest on the answer, got {fields:?}"
    );

    // The CONTROL plane sees the blob the registry API committed: one store, two addresses.
    let availability = ok(
        &router,
        "BatchCheckLayerAvailability",
        json!({"repositoryName": repository, "layerDigests": [layer_digest]}),
        case,
    )
    .await;
    assert_eq!(
        availability["layers"][0]["layerAvailability"].as_str(),
        Some("AVAILABLE"),
        "case {case:?}: expected the control plane to hold the blob, got {availability}"
    );
    assert_eq!(
        availability["layers"][0]["layerSize"].as_u64(),
        Some(layer.len() as u64),
        "case {case:?}: expected the size the registry API counted, got {availability}"
    );

    // Then the manifest, which is what creates the image.
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": MANIFEST_MEDIA_TYPE,
        "config": {"digest": layer_digest, "size": layer.len()},
        "layers": [{"digest": layer_digest, "size": layer.len()}],
    })
    .to_string();
    let manifest_digest = format!("sha256:{:x}", Sha256::digest(manifest.as_bytes()));
    let pushed_tag = "pushed";
    let (status, fields, _body) = registry_request_with_body(
        &router,
        case,
        "PUT",
        &format!("/v2/{repository_path}/manifests/{pushed_tag}"),
        &[
            ("authorization", bearer.as_str()),
            ("content-type", MANIFEST_MEDIA_TYPE),
        ],
        manifest.clone().into_bytes(),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected the manifest to be stored, got {status} with {fields:?}"
    );
    assert_eq!(
        field(&fields, "docker-content-digest").as_deref(),
        Some(manifest_digest.as_str()),
        "case {case:?}: expected the digest this registry computed, got {fields:?}"
    );

    // And the control plane reports the very image the push created.
    let images = ok(
        &router,
        "DescribeImages",
        json!({"repositoryName": repository}),
        case,
    )
    .await;
    assert_eq!(
        images["imageDetails"][0]["imageDigest"].as_str(),
        Some(manifest_digest.as_str()),
        "case {case:?}: expected the pushed manifest's digest, got {images}"
    );
    assert_eq!(
        images["imageDetails"][0]["imageTags"],
        json!([pushed_tag]),
        "case {case:?}: expected the tag the push applied, got {images}"
    );

    // A manifest naming a blob this repository does not hold is refused: a manifest is committed
    // over content the registry already holds.
    let dangling = json!({
        "schemaVersion": 2,
        "mediaType": MANIFEST_MEDIA_TYPE,
        "layers": [{"digest": format!("sha256:{}", "1".repeat(64)), "size": 7}],
    })
    .to_string();
    let (status, _fields, _body) = registry_request_with_body(
        &router,
        "a manifest naming a blob this repository does not hold",
        "PUT",
        &format!("/v2/{repository_path}/manifests/dangling"),
        &authorized,
        dangling.into_bytes(),
    )
    .await;
    assert_eq!(
        status, 400,
        "case: expected a manifest over content this registry does not hold to be refused, got \
         {status}"
    );
}
