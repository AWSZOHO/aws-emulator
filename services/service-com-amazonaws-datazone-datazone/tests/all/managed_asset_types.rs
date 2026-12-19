// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the asset types the SERVICE defines.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response as evidence, so a handler answering from a
//! hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A domain holds Amazon DataZone's own catalog of asset types from the moment it is
//!    created, so a types search for the MANAGED provenance answers them in a domain nothing
//!    has written to, and `GetAssetType` resolves one there with no `CreateAssetType` ever
//!    called for it — reporting the same record the search projects.
//! 2. Such a type belongs to the service's catalog rather than to the caller's domain: it is
//!    attributed to the service, carries the catalog's own origin and owning project, and
//!    declares exactly the metadata form the catalog publishes for it (no common details
//!    form is attached to it, unlike a type a caller creates).
//! 3. A caller can neither create nor delete one, and a managed type is not among the types
//!    a caller's own search reports. A name that merely sits in the service's namespace
//!    without being one of them is an ordinary, absent asset type.

use crate::harness::Emulator;
use serde_json::{json, Map, Value};

/// The user a type the SERVICE defines is attributed to.
const SYSTEM: &str = "SYSTEM";

/// The domain and project Amazon DataZone's own type catalog lives in, which every managed
/// asset type reports as where it originated and which project owns it
/// (`crate::state::MANAGED_CATALOG_DOMAIN_ID` and `MANAGED_CATALOG_PROJECT_ID`).
const CATALOG_DOMAIN: &str = "dzd_amazon_datazone_domain";
const CATALOG_PROJECT: &str = "dzd_amazon_datazone_domain_project";

/// One asset type the service defines, as a client that never created it expects to read
/// it. The rows span the catalog the emulator registers (`crate::state::MANAGED_ASSET_TYPES`)
/// — the type of an asset imported from the Glue Data Catalog and the one of an asset
/// imported from a collection of S3 objects — so the rules are asserted over the whole
/// class rather than over one name.
struct ManagedCase {
    /// The `AssetTypeIdentifier` a read addresses it by.
    name: &'static str,
    /// The revision the catalog publishes it at, which is the revision the domain's registry
    /// holds it at. Read from the catalog itself, so a case asserts the registry rather than
    /// a literal.
    revision: String,
    /// The `formName` its one metadata form is reported under.
    form_name: &'static str,
    /// The `FormTypeName` that form must satisfy, itself a form type the service defines.
    form_type_name: &'static str,
}

fn managed_cases() -> Vec<ManagedCase> {
    service_com_amazonaws_datazone_datazone::state::MANAGED_ASSET_TYPES
        .iter()
        .map(|managed| ManagedCase {
            name: managed.name,
            revision: managed.revision.to_string(),
            form_name: managed.form_name,
            form_type_name: managed.form_type_name,
        })
        .collect()
}

impl ManagedCase {
    /// The whole `formsOutput` a read of this type must carry: its one published form,
    /// required of an asset of the type, bound to the first revision of the form type the
    /// domain holds — and nothing else.
    fn expected_forms_output(&self) -> Value {
        let mut forms = Map::new();
        forms.insert(
            self.form_name.to_string(),
            json!({
                "typeName": self.form_type_name,
                "typeRevision": "1",
                "required": true,
            }),
        );
        Value::Object(forms)
    }
}

/// Where `SearchTypes` is bound: `POST /v2/domains/{domainIdentifier}/types-search`.
fn types_search_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/types-search")
}

/// Where `GetAssetType`/`DeleteAssetType` address one asset type.
fn asset_type_uri(domain: &str, name: &str) -> String {
    format!("/v2/domains/{domain}/asset-types/{name}")
}

/// The `assetTypeItem` bodies a types search answered, keyed by the type's name.
fn asset_type_items(answer: &crate::harness::Answer) -> Map<String, Value> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let body = item.get("assetTypeItem")?.clone();
            let name = body.get("name")?.as_str()?.to_string();
            Some((name, body))
        })
        .collect()
}

/// One types search over the asset types of the provenance `managed` asks for.
async fn asset_type_search(dz: &Emulator, domain: &str, managed: bool) -> crate::harness::Answer {
    let answer = dz
        .call(
            "POST",
            &types_search_uri(domain),
            Some(json!({ "searchScope": "ASSET_TYPE", "managed": managed })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "a types search with managed={managed} must answer 200, got {} {:?}",
        answer.status, answer.body
    );
    answer
}

#[tokio::test]
async fn a_new_domain_serves_the_asset_types_the_service_defines() {
    let dz = Emulator::new();
    let domain = dz.available_domain("managed-asset-type-domain").await;
    // The domain's own creation instant: a managed asset type is registered as part of
    // creating the domain, so it reports that instant, and no caller created anything here.
    let read_domain = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
    let domain_created_at = read_domain.body.get("createdAt").cloned();

    let searched = asset_type_search(&dz, &domain, true).await;
    let items = asset_type_items(&searched);
    let own = asset_type_items(&asset_type_search(&dz, &domain, false).await);

    for case in managed_cases() {
        // No CreateAssetType is called in this test at all: the read is the first call that
        // mentions the name.
        let got = dz.call("GET", &asset_type_uri(&domain, case.name), None).await;
        assert_eq!(
            got.status, 200,
            "case {:?}: expected 200 from GetAssetType with no create, got {} {:?}",
            case.name, got.status, got.body
        );
        for (member, expected) in [
            ("domainId", domain.clone()),
            ("name", case.name.to_string()),
            ("revision", case.revision.clone()),
            ("owningProjectId", CATALOG_PROJECT.to_string()),
            ("originDomainId", CATALOG_DOMAIN.to_string()),
            ("originProjectId", CATALOG_PROJECT.to_string()),
            ("createdBy", SYSTEM.to_string()),
            ("updatedBy", SYSTEM.to_string()),
        ] {
            assert_eq!(
                got.s(member),
                expected,
                "case {:?}: expected {member} to be {expected:?}, got {:?}",
                case.name,
                got.s(member)
            );
        }
        // Registered with the domain, not minted by this read.
        assert_eq!(
            got.body.get("createdAt").cloned(),
            domain_created_at,
            "case {:?}: expected the domain's own creation instant, got {:?}",
            case.name,
            got.body.get("createdAt")
        );
        // Exactly the form the catalog publishes for it: the service attaches its common
        // details form to the types a CALLER creates, not to its own.
        assert_eq!(
            got.body.get("formsOutput").cloned(),
            Some(case.expected_forms_output()),
            "case {:?}: expected {:?}, got {:?}",
            case.name,
            case.expected_forms_output(),
            got.body.get("formsOutput")
        );

        // The managed types search reports the very same record, member for member.
        let item = items.get(case.name).unwrap_or_else(|| {
            panic!(
                "case {:?}: a managed asset-type search must report it, got {:?}",
                case.name,
                items.keys().collect::<Vec<_>>()
            )
        });
        for member in [
            "domainId",
            "name",
            "revision",
            "owningProjectId",
            "originDomainId",
            "originProjectId",
            "createdBy",
            "updatedBy",
            "createdAt",
            "updatedAt",
            "formsOutput",
        ] {
            assert_eq!(
                item.get(member),
                got.body.get(member),
                "case {:?}: the search item must report {member} as GetAssetType does, got \
                 {:?} and {:?}",
                case.name,
                item.get(member),
                got.body.get(member)
            );
        }
        // And it is NOT one of the caller's own types.
        assert!(
            !own.contains_key(case.name),
            "case {:?}: a search for a caller's own asset types must not report it, got {:?}",
            case.name,
            own.keys().collect::<Vec<_>>()
        );
    }
    assert_eq!(
        items.len(),
        managed_cases().len(),
        "a managed asset-type search must report exactly the service's catalog, got {:?}",
        items.keys().collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn every_domain_holds_them_and_a_name_outside_the_catalog_still_misses() {
    let dz = Emulator::new();
    // Two domains created independently: a service-defined asset type is in both, which is
    // what "every domain carries them" means.
    let first = dz.available_domain("managed-asset-type-everywhere-one").await;
    let second = dz.available_domain("managed-asset-type-everywhere-two").await;

    for domain in [&first, &second] {
        for case in managed_cases() {
            let got = dz.call("GET", &asset_type_uri(domain, case.name), None).await;
            assert_eq!(
                (got.status, got.s("domainId"), got.s("name")),
                (200, domain.to_string(), case.name.to_string()),
                "case {:?} in domain {domain}: expected the domain's own registration, got {} \
                 {:?}",
                case.name,
                got.status,
                got.body
            );
        }
        // A name the service does NOT define is still a miss, whether or not it sits in the
        // service's namespace: seeding registers the catalog, not a whole prefix.
        for absent in [
            "amazon.datazone.NotAnAssetTypeTheServiceDefines",
            "amazon.datazone.GlueTableAssetTypeExtended",
            "GlueTableAssetType",
            "NeverCreatedType",
        ] {
            let got = dz.call("GET", &asset_type_uri(domain, absent), None).await;
            assert_eq!(
                (got.status, got.error_code.as_str()),
                (404, "ResourceNotFoundException"),
                "case {absent:?} in domain {domain}: expected a miss, got {} {:?}",
                got.status,
                got.body
            );
        }
    }
}

#[tokio::test]
async fn an_asset_type_the_service_defines_cannot_be_created_or_deleted() {
    let dz = Emulator::new();
    let domain = dz.available_domain("managed-asset-type-ownership").await;
    let project = dz.project(&domain, "ownership owner").await;

    for case in managed_cases() {
        let expected_message = format!(
            "The asset type {} is defined by Amazon DataZone, so it cannot be created or \
             deleted.",
            case.name
        );
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/asset-types"),
                Some(json!({
                    "name": case.name,
                    "owningProjectIdentifier": project,
                    "formsInput": {},
                })),
            )
            .await;
        assert_eq!(
            (
                created.status,
                created.error_code.as_str(),
                created.s("message")
            ),
            (409, "ConflictException", expected_message.clone()),
            "case {:?}: expected a create to be refused, got {} {:?}",
            case.name,
            created.status,
            created.body
        );
        let deleted = dz
            .call("DELETE", &asset_type_uri(&domain, case.name), None)
            .await;
        assert_eq!(
            (
                deleted.status,
                deleted.error_code.as_str(),
                deleted.s("message")
            ),
            (409, "ConflictException", expected_message),
            "case {:?}: expected a delete to be refused, got {} {:?}",
            case.name,
            deleted.status,
            deleted.body
        );
        // Neither refused call changed anything: the type still reads back as it was.
        let got = dz.call("GET", &asset_type_uri(&domain, case.name), None).await;
        assert_eq!(
            (got.status, got.s("revision"), got.s("createdBy")),
            (200, case.revision.clone(), SYSTEM.to_string()),
            "case {:?}: expected the catalog entry to be untouched, got {} {:?}",
            case.name,
            got.status,
            got.body
        );

        // A name in the service's namespace the catalog does not list is an ORDINARY asset
        // type: a caller creates it, owns it, and reads it back among its own types.
        let own_name = format!("{}Extended", case.name);
        let own = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/asset-types"),
                Some(json!({
                    "name": own_name,
                    "owningProjectIdentifier": project,
                    "formsInput": {},
                })),
            )
            .await;
        assert_eq!(
            (own.status, own.s("owningProjectId")),
            (201, project.clone()),
            "case {own_name:?}: expected a caller-owned create, got {} {:?}",
            own.status,
            own.body
        );
    }
}
