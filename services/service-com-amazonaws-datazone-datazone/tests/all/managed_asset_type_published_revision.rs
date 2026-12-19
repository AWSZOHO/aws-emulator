// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the REVISION an asset type the SERVICE publishes stands at.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the responses as evidence, so a handler answering from a
//! hardcoded value instead of from the domain's type registry fails here.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one request: a domain
//! registers each asset type the service publishes at the revision that type's published
//! schema stands at, which is past the first revision, and a create that names an asset type
//! takes the revision the domain's registry CURRENTLY holds for it — echoed as
//! `typeRevision`, reported back by `GetAssetType` and `GetAsset`, accepted when the request
//! pins exactly that revision and refused with `ValidationException` when it pins one the
//! registry does not hold. A type a CALLER creates stands at its own first revision, which is
//! the same rule read off a registry that holds a different value.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::MANAGED_ASSET_TYPES;

/// One asset type the service publishes, as the catalog every domain is born holding records
/// it (`crate::state::MANAGED_ASSET_TYPES`): the rows are READ from that catalog rather than
/// written out here, so every case asserts the registry rather than a literal, and the table
/// spans the whole class — both published types, including the one this issue did not cite.
struct PublishedCase {
    /// The `AssetTypeIdentifier` a request names it by.
    name: &'static str,
    /// The revision the catalog publishes it at, as the modelled `Revision` string.
    revision: String,
    /// The revision one past it: a revision the registry does not hold.
    beyond: String,
}

fn published_cases() -> Vec<PublishedCase> {
    MANAGED_ASSET_TYPES
        .iter()
        .map(|managed| PublishedCase {
            name: managed.name,
            revision: managed.revision.to_string(),
            beyond: (managed.revision + 1).to_string(),
        })
        .collect()
}

/// One row of the pin table: what the case is called, the `typeRevision` the request pins
/// (if any), and either the revision the asset must report or the (status, error code) the
/// pin is refused with.
type PinnedRow<'a> = (&'a str, Option<&'a str>, Result<String, (u16, &'a str)>);

/// `GetAssetType`, optionally at one `revision`.
async fn read_type(dz: &Emulator, domain: &str, name: &str, revision: Option<&str>) -> Answer {
    let query = revision.map_or_else(String::new, |revision| format!("?revision={revision}"));
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/asset-types/{name}{query}"),
        None,
    )
    .await
}

/// One `CreateAsset` of the type `type_identifier`, pinning `type_revision` when given.
async fn create_asset(
    dz: &Emulator,
    domain: &str,
    project: &str,
    name: &str,
    type_identifier: &str,
    type_revision: Option<&str>,
) -> Answer {
    let mut body = json!({
        "name": name,
        "typeIdentifier": type_identifier,
        "owningProjectIdentifier": project,
        "formsInput": [],
    });
    if let Some(revision) = type_revision {
        body["typeRevision"] = json!(revision);
    }
    dz.call("POST", &format!("/v2/domains/{domain}/assets"), Some(body))
        .await
}

#[tokio::test]
async fn a_published_asset_type_is_registered_at_the_revision_it_is_published_at() {
    let dz = Emulator::new();
    let domain = dz.available_domain("published-type-revision-domain").await;

    for case in published_cases() {
        // The catalog is a snapshot of types the service has revised over time, so a domain
        // registers one past the first revision — the whole point of resolving the registry
        // rather than answering the first revision.
        assert!(
            case.revision != "1",
            "case {:?}: a type the service publishes is registered past the first revision, \
             got {:?}",
            case.name,
            case.revision
        );
        let got = read_type(&dz, &domain, case.name, None).await;
        assert_eq!(
            (got.status, got.s("revision")),
            (200, case.revision.clone()),
            "case {:?}: expected the published revision {:?}, got {} {:?}",
            case.name,
            case.revision,
            got.status,
            got.body
        );
        // The registry holds that revision and nothing before it: a read addressing the
        // published revision answers it, and one addressing a revision the registry never
        // held is a miss.
        let pinned = read_type(&dz, &domain, case.name, Some(&case.revision)).await;
        assert_eq!(
            (pinned.status, pinned.s("revision")),
            (200, case.revision.clone()),
            "case {:?}: a read at revision {:?} must answer it, got {} {:?}",
            case.name,
            case.revision,
            pinned.status,
            pinned.body
        );
        for absent in ["1", case.beyond.as_str()] {
            let missed = read_type(&dz, &domain, case.name, Some(absent)).await;
            assert_eq!(
                (missed.status, missed.error_code.as_str()),
                (404, "ResourceNotFoundException"),
                "case {:?}: revision {absent:?} is not one the registry holds, got {} {:?}",
                case.name,
                missed.status,
                missed.body
            );
        }
    }
}

#[tokio::test]
async fn an_asset_takes_the_revision_the_registry_holds_for_the_type_it_names() {
    let dz = Emulator::new();
    let domain = dz.available_domain("published-type-asset-domain").await;
    let project = dz.project(&domain, "asset owner").await;

    for case in published_cases() {
        // The registry is what the asset's revision comes from, so the two are read in the
        // same test rather than compared with a constant.
        let registered = read_type(&dz, &domain, case.name, None).await.s("revision");

        // Each row: what the request pins, and either the revision the asset must report or
        // the refusal the pin earns.
        let rows: Vec<PinnedRow<'_>> = vec![
            (
                "no pinned revision, so the registry decides",
                None,
                Ok(registered.clone()),
            ),
            (
                "pinning exactly the revision the registry holds",
                Some(case.revision.as_str()),
                Ok(registered.clone()),
            ),
            (
                "pinning the first revision, which this type never stood at",
                Some("1"),
                Err((400, "ValidationException")),
            ),
            (
                "pinning a revision past the published one",
                Some(case.beyond.as_str()),
                Err((400, "ValidationException")),
            ),
        ];

        for (label, pinned, expect) in rows {
            let created = create_asset(
                &dz,
                &domain,
                &project,
                &format!("{} for {label}", case.name),
                case.name,
                pinned,
            )
            .await;
            let expected = match expect {
                Err((status, code)) => {
                    assert_eq!(
                        (created.status, created.error_code.as_str()),
                        (status, code),
                        "case {:?} / {label:?}: expected {status} {code:?}, got {} {:?}",
                        case.name,
                        created.status,
                        created.body
                    );
                    continue;
                }
                Ok(revision) => revision,
            };
            assert_eq!(
                (created.status, created.s("typeRevision")),
                (201, expected.clone()),
                "case {:?} / {label:?}: expected typeRevision {expected:?}, got {} {:?}",
                case.name,
                created.status,
                created.body
            );
            // The stored asset reports the same revision on the way back out, and so does a
            // further revision of it that pins nothing.
            let id = created.s("id");
            let got = dz
                .call("GET", &format!("/v2/domains/{domain}/assets/{id}"), None)
                .await;
            assert_eq!(
                (got.status, got.s("typeRevision")),
                (200, expected.clone()),
                "case {:?} / {label:?}: GetAsset must report the stored typeRevision, got {} \
                 {:?}",
                case.name,
                got.status,
                got.body
            );
            let revised = dz
                .call(
                    "POST",
                    &format!("/v2/domains/{domain}/assets/{id}/revisions"),
                    Some(json!({ "name": format!("{} revised", case.name) })),
                )
                .await;
            assert_eq!(
                (revised.status, revised.s("typeRevision")),
                (200, expected),
                "case {:?} / {label:?}: a further revision keeps the bound typeRevision, got \
                 {} {:?}",
                case.name,
                revised.status,
                revised.body
            );
        }
    }
}

#[tokio::test]
async fn a_type_a_caller_creates_stands_at_its_own_first_revision() {
    let dz = Emulator::new();
    let domain = dz.available_domain("caller-type-revision-domain").await;
    let project = dz.project(&domain, "type owner").await;

    // The contrast row for the same rule: the revision an asset takes is whatever the
    // registry holds for the named type, which for a type a caller just created is its first.
    let name = "CallerOwnedType";
    let created_type = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/asset-types"),
            Some(json!({
                "name": name,
                "owningProjectIdentifier": project,
                "formsInput": {},
            })),
        )
        .await;
    assert_eq!(
        (created_type.status, created_type.s("revision")),
        (201, "1".to_string()),
        "a type a caller creates stands at its first revision, got {} {:?}",
        created_type.status,
        created_type.body
    );

    let asset = create_asset(&dz, &domain, &project, "caller type asset", name, None).await;
    assert_eq!(
        (asset.status, asset.s("typeRevision")),
        (201, created_type.s("revision")),
        "an asset of a caller's own type takes the revision that type stands at, got {} {:?}",
        asset.status,
        asset.body
    );

    // And the registries of the two provenances are read by the one rule: a published type in
    // the SAME domain still answers its published revision.
    for case in published_cases() {
        let served = create_asset(
            &dz,
            &domain,
            &project,
            &format!("published {} beside a caller type", case.name),
            case.name,
            None,
        )
        .await;
        assert_eq!(
            (served.status, served.s("typeRevision")),
            (201, case.revision.clone()),
            "case {:?}: expected the published revision beside a caller's own type, got {} {:?}",
            case.name,
            served.status,
            served.body
        );
        assert_ne!(
            served.s("typeRevision"),
            asset.s("typeRevision"),
            "case {:?}: the two provenances stand at different revisions, so an asset of each \
             must report its own, got {:?}",
            case.name,
            served.body.get("typeRevision").cloned().unwrap_or(Value::Null)
        );
    }
}
