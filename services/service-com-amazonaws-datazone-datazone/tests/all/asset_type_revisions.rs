// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the REVISION history of a DataZone custom asset type.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router — and uses only the responses as evidence, so a handler that
//! answered from a hardcoded value instead of from the store fails here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. An asset type is a named, REVISIONED schema: the model gives `CreateAssetType` no
//!    companion update operation and makes `revision` a required output of it and of
//!    `GetAssetType` (smithy_query operation="CreateAssetType,GetAssetType"), so a create
//!    under a name a domain already holds publishes the NEXT revision of that name,
//!    numbered from 1, carrying the description and the forms that create supplied.
//! 2. A read that names no `revision` reports the LATEST one; one that names an earlier
//!    revision reports that revision exactly as it was recorded; one that names a
//!    revision the history does not hold is a `ResourceNotFoundException`. The same
//!    latest-revision projection is what a types search reports.
//! 3. An asset created against the type is bound to the revision the type is CURRENTLY
//!    at, and a `typeRevision` the request pins is valid when the type's history holds it
//!    — any recorded revision, not only the newest — and refused with
//!    `ValidationException` otherwise.
//! 4. Only the project that owns the name may add to it: a create naming another owning
//!    project is refused with `ConflictException` and records nothing.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Map, Value};

/// The fixed `ResourceNotFoundException` message the service answers for an asset type it
/// cannot find (`crate::state::ASSET_TYPE_NOT_FOUND_MESSAGE`).
const ASSET_TYPE_NOT_FOUND: &str =
    "The given AssetType doesn't exist. Try creating AssetType before accessing it.";

/// The calls these cases drive, on the shared [`Emulator`] harness.
impl Emulator {
    /// One `CreateAssetType` carrying `forms` metadata forms and the description given.
    async fn create_type_revision(
        &self,
        domain: &str,
        project: &str,
        name: &str,
        description: Option<&str>,
        forms: usize,
    ) -> Answer {
        let forms: Map<String, Value> = (0..forms)
            .map(|index| {
                (
                    format!("Form{index}"),
                    json!({
                        "typeIdentifier": format!("FormType{index}"),
                        "typeRevision": format!("{}", index + 1),
                        "required": index % 2 == 0,
                    }),
                )
            })
            .collect();
        let mut body = json!({
            "name": name,
            "owningProjectIdentifier": project,
            "formsInput": Value::Object(forms),
        });
        if let Some(description) = description {
            body["description"] = json!(description);
        }
        self.call(
            "POST",
            &format!("/v2/domains/{domain}/asset-types"),
            Some(body),
        )
        .await
    }

    async fn read_type(&self, domain: &str, identifier: &str, query: &str) -> Answer {
        self.call(
            "GET",
            &format!("/v2/domains/{domain}/asset-types/{identifier}{query}"),
            None,
        )
        .await
    }

    /// One asset of the type `type_identifier`, pinning `type_revision` when given.
    async fn asset_of(
        &self,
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
        self.call("POST", &format!("/v2/domains/{domain}/assets"), Some(body))
            .await
    }
}

/// One asset type whose name is created several times over. The rows differ along what
/// the rule generalises over: how MANY revisions are published, how the name is spelled,
/// whether a revision carries a description, and how many forms each revision attaches —
/// including a revision that drops forms the previous one declared.
struct HistoryCase {
    label: &'static str,
    name: &'static str,
    /// One entry per create, in order: the description and the number of forms that
    /// create supplies.
    revisions: Vec<(Option<&'static str>, usize)>,
}

fn history_cases() -> Vec<HistoryCase> {
    vec![
        HistoryCase {
            label: "one create only: the name stands at its first revision",
            name: "SingleRevisionType",
            revisions: vec![(Some("the only revision"), 1)],
        },
        HistoryCase {
            label: "a second create adds a description and a form",
            name: "InvoiceType",
            revisions: vec![(None, 0), (Some("invoice records with currency"), 2)],
        },
        HistoryCase {
            label: "three creates, the last dropping every form the second declared",
            name: "Three_Revision_Type3",
            revisions: vec![
                (Some("first"), 3),
                (Some("second"), 10),
                (Some("third, no forms"), 0),
            ],
        },
        HistoryCase {
            // `TypeName` admits the dots a qualified name carries, so the whole dotted
            // string is the name the revisions are published under.
            label: "a dotted, qualified name revised twice",
            name: "mydomain.sub.LeafType",
            revisions: vec![(None, 1), (None, 1)],
        },
        HistoryCase {
            label: "an underscore-led name whose second revision drops its description",
            name: "_private_type1",
            revisions: vec![(Some("described"), 2), (None, 1)],
        },
    ]
}

/// The `formsOutput` a revision that supplied `forms` forms must report: each form the
/// create named, plus the common details form the service attaches to every asset type
/// (`crate::state::asset_type_forms_output`) when the modelled ten-entry `FormsOutputMap`
/// has room for it.
fn expected_forms_output(forms: usize) -> Value {
    let mut expected: Map<String, Value> = (0..forms)
        .map(|index| {
            (
                format!("Form{index}"),
                json!({
                    "typeName": format!("FormType{index}"),
                    "typeRevision": format!("{}", index + 1),
                    "required": index % 2 == 0,
                }),
            )
        })
        .collect();
    if forms < 10 {
        expected.insert(
            "AssetCommonDetailsForm".to_string(),
            json!({
                "typeName": "amazon.datazone.AssetCommonDetailsFormType",
                "typeRevision": "1",
                "required": false,
            }),
        );
    }
    Value::Object(expected)
}

#[tokio::test]
async fn re_creating_an_asset_type_publishes_the_next_revision() {
    let dz = Emulator::new();
    let domain = dz.available_domain("asset-type-revision-domain").await;
    let project = dz.project(&domain, "revision owner").await;

    for case in history_cases() {
        let label = case.label;
        let mut published: Vec<Answer> = Vec::new();
        for (index, (description, forms)) in case.revisions.iter().enumerate() {
            let expected_revision = (index + 1).to_string();
            let created = dz
                .create_type_revision(&domain, &project, case.name, *description, *forms)
                .await;
            assert_eq!(
                (created.status, created.s("revision").as_str()),
                (201, expected_revision.as_str()),
                "case {label:?}: create {} of {:?} must answer 201 at revision \
                 {expected_revision}, got {} {:?}",
                index + 1,
                case.name,
                created.status,
                created.body
            );
            assert_eq!(
                created.body.get("description").and_then(Value::as_str),
                *description,
                "case {label:?}: revision {expected_revision} must report the description \
                 its own create supplied, got {:?}",
                created.body.get("description")
            );
            assert_eq!(
                created.body.get("formsOutput"),
                Some(&expected_forms_output(*forms)),
                "case {label:?}: revision {expected_revision} must report the forms its own \
                 create supplied, got {:?}",
                created.body.get("formsOutput")
            );
            assert_eq!(
                created.s("name"),
                case.name,
                "case {label:?}: every revision is published under the one name, got {:?}",
                created.s("name")
            );
            published.push(created);
        }

        // A read that names no revision reports the LATEST; the earlier revisions read
        // back by number exactly as they were recorded.
        let latest = published.last().expect("every case publishes a revision");
        let read = dz.read_type(&domain, case.name, "").await;
        assert_eq!(
            (read.status, &read.body),
            (200, &latest.body),
            "case {label:?}: a read naming no revision must report the newest revision, got \
             {} {:?}",
            read.status,
            read.body
        );
        for (index, expected) in published.iter().enumerate() {
            let number = index + 1;
            let at = dz
                .read_type(&domain, case.name, &format!("?revision={number}"))
                .await;
            assert_eq!(
                (at.status, &at.body),
                (200, &expected.body),
                "case {label:?}: revision {number} must read back as it was recorded, got {} \
                 {:?}",
                at.status,
                at.body
            );
        }
        // One past the history is a resource that is not there.
        let past_end = published.len() + 1;
        let missing = dz
            .read_type(&domain, case.name, &format!("?revision={past_end}"))
            .await;
        assert_eq!(
            (
                missing.status,
                missing.error_code.as_str(),
                missing.s("message")
            ),
            (
                404,
                "ResourceNotFoundException",
                ASSET_TYPE_NOT_FOUND.to_string()
            ),
            "case {label:?}: revision {past_end} was never recorded, got {} {:?}",
            missing.status,
            missing.body
        );
    }

    // The one projection every reader shares: a types search reports each type at the
    // revision its read reports.
    let searched = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/types-search"),
            Some(json!({ "searchScope": "ASSET_TYPE", "managed": false })),
        )
        .await;
    assert_eq!(
        searched.status, 200,
        "SearchTypes: expected 200, got {} {:?}",
        searched.status, searched.body
    );
    let items = searched
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for case in history_cases() {
        let expected = case.revisions.len().to_string();
        let found = items.iter().find_map(|item| {
            let item = item.get("assetTypeItem")?;
            (item.get("name").and_then(Value::as_str) == Some(case.name)).then(|| item.clone())
        });
        let found = found.unwrap_or_else(|| panic!("case {:?}: the search must report the stored asset type, got {items:?}", case.label));
        assert_eq!(
            found.get("revision").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {:?}: the search must report the latest revision, got {found:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn an_asset_takes_the_current_revision_and_pins_any_recorded_one() {
    let dz = Emulator::new();
    let domain = dz.available_domain("asset-type-pin-domain").await;
    let project = dz.project(&domain, "pin owner").await;
    let name = "PinnedType";
    // Three revisions of one name, so a pin can name an earlier revision, the current
    // one, and one that was never recorded.
    for revision in 0..3 {
        let created = dz
            .create_type_revision(&domain, &project, name, None, revision)
            .await;
        assert_eq!(
            created.status, 201,
            "publishing revision {}: expected 201, got {} {:?}",
            revision + 1,
            created.status,
            created.body
        );
    }

    // An asset that pins nothing is bound to the revision the type is CURRENTLY at.
    let unpinned = dz
        .asset_of(&domain, &project, "unpinned-asset", name, None)
        .await;
    assert_eq!(
        (unpinned.status, unpinned.s("typeRevision").as_str()),
        (201, "3"),
        "an asset naming no typeRevision must take the type's current revision, got {} {:?}",
        unpinned.status,
        unpinned.body
    );

    // Each row pins one revision: every revision the history holds is valid, and one it
    // does not hold is refused.
    let cases: [(&str, &str, u16, &str); 4] = [
        ("the first revision", "1", 201, ""),
        ("a middle revision", "2", 201, ""),
        ("the current revision", "3", 201, ""),
        (
            "a revision the history does not hold",
            "4",
            400,
            "ValidationException",
        ),
    ];
    for (label, pinned, status, code) in cases {
        let asset = dz
            .asset_of(
                &domain,
                &project,
                &format!("asset-pinned-at-{pinned}"),
                name,
                Some(pinned),
            )
            .await;
        assert_eq!(
            (asset.status, asset.error_code.as_str()),
            (status, code),
            "case {label:?}: expected {status} {code:?}, got {} {:?}",
            asset.status,
            asset.body
        );
        if status == 201 {
            assert_eq!(
                asset.s("typeRevision"),
                pinned,
                "case {label:?}: the asset must report the revision it pinned, got {:?}",
                asset.body
            );
        }
    }
}

#[tokio::test]
async fn only_the_owning_project_may_publish_a_further_revision() {
    let dz = Emulator::new();
    let domain = dz.available_domain("asset-type-owner-domain").await;
    let owner = dz.project(&domain, "the owner").await;
    let other = dz.project(&domain, "another project").await;
    let name = "OwnedType";
    let created = dz
        .create_type_revision(&domain, &owner, name, Some("owned"), 1)
        .await;
    assert_eq!(
        created.status, 201,
        "the first create: expected 201, got {} {:?}",
        created.status, created.body
    );

    let refused = dz
        .create_type_revision(&domain, &other, name, Some("taken over"), 0)
        .await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (409, "ConflictException"),
        "a create naming another owning project must be refused, got {} {:?}",
        refused.status,
        refused.body
    );

    // The refusal recorded nothing: the name still stands at the revision its owner
    // published, with that revision's own description and forms.
    let read = dz.read_type(&domain, name, "").await;
    assert_eq!(
        (read.status, &read.body),
        (200, &created.body),
        "a refused create must leave the stored history alone, got {} {:?}",
        read.status,
        read.body
    );
    assert_eq!(
        read.s("owningProjectId"),
        owner,
        "the name must still be owned by the project that created it, got {:?}",
        read.body
    );
}
