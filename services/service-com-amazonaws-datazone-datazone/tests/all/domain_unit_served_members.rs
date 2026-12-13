// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what every DataZone domain-unit answer reports about the
//! unit's identity, its place in the hierarchy and when it was last written.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router — and uses only the response body as evidence, so a handler that
//! answered from a hardcoded value instead of from the store would fail here. The
//! harness (`Emulator`, `Answer`) is the one the other suites already define.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. Every answer that reports a domain unit carries that unit's id under
//!    `domainUnitId` as well as under the modelled `id` — the create, the read, the
//!    update, and every entry of the parent listing.
//! 2. An answer that reports ONE unit carries the chain of its ancestors, ROOT FIRST and
//!    the unit's own parent last, so element 0 is the domain's root unit; the chain is
//!    empty for the root unit itself, which has no ancestor.
//! 3. A unit reports the instant it was last written from the moment it is stored: its
//!    creation until an update moves it, never nothing.
//! 4. `UpdateDomainUnit` persists the name and the description it carries, leaves a
//!    member it omits at the stored value, and both the read and the parent listing
//!    report what it wrote.
//! 5. A domain's root unit is the service's own, carrying the fixed description the
//!    service gives every one of them.
//! 6. A create naming a parent the domain holds no unit under is denied, not reported as
//!    bad input: the service will not separate "not permitted" from "does not exist".

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};

/// The entries of a response member that is a list of domain unit ids.
fn id_list(answer: &Answer, member: &str) -> Vec<String> {
    answer
        .body
        .get(member)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap_or("<not a string>").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The `(id, domainUnitId, name)` of every `items` entry of a parent listing, in the
/// order it reported them.
fn listed(answer: &Answer) -> Vec<(String, String, String)> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let member = |name: &str| {
                        item.get(name)
                            .and_then(Value::as_str)
                            .unwrap_or("<absent>")
                            .to_string()
                    };
                    (member("id"), member("domainUnitId"), member("name"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A timestamp member as a whole number of epoch seconds, or `None` when the body carries
/// no such member.
fn seconds(answer: &Answer, member: &str) -> Option<i64> {
    answer.body.get(member).and_then(Value::as_i64)
}

/// One domain unit to create and then read, update and list. The rows differ along what
/// the rules generalise over: how deep under the root unit the unit hangs, the form and
/// length of its name, whether it is created with a description, and what the update
/// carries.
struct UnitCase {
    label: &'static str,
    /// 0 = created directly under the domain's root unit, so the ancestor chain is
    /// `[root]`; 3 = three intermediate units are created first.
    depth_under_root: usize,
    name: String,
    description: Option<String>,
    /// The `name` the update carries, when it carries one.
    renamed: Option<String>,
    /// The `description` the update carries, when it carries one.
    redescribed: Option<String>,
}

fn unit_cases() -> Vec<UnitCase> {
    vec![
        UnitCase {
            label: "directly under the root unit, renamed and redescribed",
            depth_under_root: 0,
            name: "sales".to_string(),
            description: Some("original description".to_string()),
            renamed: Some("sales renamed".to_string()),
            redescribed: Some("updated description".to_string()),
        },
        UnitCase {
            label: "one level down, renamed only",
            depth_under_root: 1,
            name: "Sales Unit 42".to_string(),
            description: Some("kept through the rename".to_string()),
            renamed: Some("Sales Unit 43".to_string()),
            redescribed: None,
        },
        UnitCase {
            label: "two levels down, described for the first time by the update",
            depth_under_root: 2,
            name: "eu-west_sub 1".to_string(),
            description: None,
            renamed: None,
            redescribed: Some("described after the fact".to_string()),
        },
        UnitCase {
            // `DomainUnitName` is len 1..128 and `DomainUnitDescription` len ..2048
            // (smithy_query operation="UpdateDomainUnit"): both bounds, exactly.
            label: "three levels down, renamed to the modelled maximum length",
            depth_under_root: 3,
            name: "a".to_string(),
            description: Some("d".repeat(2048)),
            renamed: Some("n".repeat(128)),
            redescribed: Some(String::new()),
        },
        UnitCase {
            label: "an update that carries neither member",
            depth_under_root: 0,
            name: "untouched".to_string(),
            description: Some("untouched description".to_string()),
            renamed: None,
            redescribed: None,
        },
    ]
}

/// Create a domain unit under `parent`, asserting the create itself succeeded.
async fn create_unit(dz: &Emulator, domain: &str, parent: &str, name: &str, label: &str) -> Answer {
    let answer = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/domain-units"),
            Some(json!({ "name": name, "parentDomainUnitIdentifier": parent })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case {label:?}: expected 201 creating {name:?} under {parent:?}, got {} {:?}",
        answer.status, answer.body
    );
    answer
}

/// The root unit of a domain this emulator has settled.
async fn root_unit(dz: &Emulator, domain: &str) -> String {
    dz.call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId")
}

#[tokio::test]
async fn every_domain_unit_answer_reports_its_id_ancestors_and_last_written_instant() {
    let dz = Emulator::new();
    let domain = dz.available_domain("served-unit-members").await;
    let root = root_unit(&dz, &domain).await;

    for (row, case) in unit_cases().into_iter().enumerate() {
        // The chain this case hangs under: `depth_under_root` intermediate units, each
        // the child of the one before, root first. The row number is part of every
        // intermediate name, because a name is unique among ONE parent's children.
        let mut chain: Vec<String> = vec![root.clone()];
        for step in 0..case.depth_under_root {
            let parent = chain.last().expect("the chain holds the root").clone();
            let name = format!("ancestor {row} {step}");
            chain.push(create_unit(&dz, &domain, &parent, &name, case.label).await.s("id"));
        }
        let parent = chain.last().expect("the chain holds the root").clone();

        let mut body = json!({ "name": case.name, "parentDomainUnitIdentifier": parent });
        if let Some(description) = &case.description {
            body["description"] = json!(description);
        }
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/domain-units"),
                Some(body),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let id = created.s("id");

        // RULE 1 and 2 on the CREATE.
        assert_eq!(
            created.s("domainUnitId"),
            id,
            "case {:?}: the create must report the unit's id under domainUnitId too, got {:?}",
            case.label,
            created.body
        );
        assert_eq!(
            id_list(&created, "ancestorDomainUnitIds"),
            chain,
            "case {:?}: expected the ancestor chain root-first, got {:?}",
            case.label,
            id_list(&created, "ancestorDomainUnitIds")
        );

        // RULE 1, 2 and 3 on the READ.
        let got = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/domain-units/{id}"),
                None,
            )
            .await;
        assert_eq!(
            got.status, 200,
            "case {:?}: expected 200 from GetDomainUnit, got {} {:?}",
            case.label, got.status, got.body
        );
        assert_eq!(
            (got.s("id"), got.s("domainUnitId")),
            (id.clone(), id.clone()),
            "case {:?}: the read must report the unit's id under both names, got {:?}",
            case.label,
            got.body
        );
        assert_eq!(
            id_list(&got, "ancestorDomainUnitIds"),
            chain,
            "case {:?}: the read must report the same chain root-first, got {:?}",
            case.label,
            id_list(&got, "ancestorDomainUnitIds")
        );
        let created_at = seconds(&got, "createdAt").unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a createdAt in epoch seconds, got {:?}",
                case.label, got.body
            )
        });
        assert_eq!(
            seconds(&got, "lastUpdatedAt"),
            Some(created_at),
            "case {:?}: nothing has updated the unit, so it was last written when it was \
             created, got {:?}",
            case.label,
            got.body
        );

        // RULE 4: the update writes what it carries and leaves out what it does not.
        let mut patch = json!({});
        if let Some(renamed) = &case.renamed {
            patch["name"] = json!(renamed);
        }
        if let Some(redescribed) = &case.redescribed {
            patch["description"] = json!(redescribed);
        }
        let updated = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/domain-units/{id}"),
                Some(patch),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateDomainUnit, got {} {:?}",
            case.label, updated.status, updated.body
        );
        let expected_name = case.renamed.clone().unwrap_or_else(|| case.name.clone());
        let expected_description = case.redescribed.clone().or_else(|| case.description.clone());
        let read_back = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/domain-units/{id}"),
                None,
            )
            .await;
        for (source, answer) in [("UpdateDomainUnit", &updated), ("GetDomainUnit", &read_back)] {
            assert_eq!(
                answer.s("name"),
                expected_name,
                "case {:?} ({source}): expected the updated name, got {:?}",
                case.label,
                answer.body
            );
            assert_eq!(
                answer.body.get("description").and_then(Value::as_str),
                expected_description.as_deref(),
                "case {:?} ({source}): expected the updated description, got {:?}",
                case.label,
                answer.body
            );
            assert_eq!(
                (answer.s("id"), answer.s("domainUnitId")),
                (id.clone(), id.clone()),
                "case {:?} ({source}): expected the unit's id under both names, got {:?}",
                case.label,
                answer.body
            );
            assert_eq!(
                id_list(answer, "ancestorDomainUnitIds"),
                chain,
                "case {:?} ({source}): expected the ancestor chain root-first, got {:?}",
                case.label,
                id_list(answer, "ancestorDomainUnitIds")
            );
            // RULE 3: the write moved the instant the unit was last written to no earlier
            // than its creation. The wire reports whole seconds, so an update inside the
            // same second as the create reports that same second.
            let last_written = seconds(answer, "lastUpdatedAt").unwrap_or_else(|| {
                panic!(
                    "case {:?} ({source}): expected a lastUpdatedAt, got {:?}",
                    case.label, answer.body
                )
            });
            assert!(
                last_written >= created_at,
                "case {:?} ({source}): lastUpdatedAt {last_written} is earlier than createdAt \
                 {created_at}",
                case.label
            );
        }

        // RULE 1 and 4 on the LISTING: the entry reports the unit's id under both names
        // and the name the update wrote.
        let page = dz
            .call(
                "GET",
                &format!(
                    "/v2/domains/{domain}/domain-units?parentDomainUnitIdentifier={parent}"
                ),
                None,
            )
            .await;
        assert_eq!(
            page.status, 200,
            "case {:?}: expected 200 from ListDomainUnitsForParent, got {} {:?}",
            case.label, page.status, page.body
        );
        assert!(
            listed(&page).contains(&(id.clone(), id.clone(), expected_name.clone())),
            "case {:?}: the listing must report the unit under both id names with the updated \
             name, got {:?}",
            case.label,
            page.body
        );
    }
}

#[tokio::test]
async fn a_domains_root_unit_reports_the_services_own_description_and_no_ancestor() {
    let dz = Emulator::new();
    // The rows differ along the domain the root unit belongs to: its name is the domain's,
    // while the description is the service's own for every one of them.
    for domain_name in ["root served members", "another.domain!", "A_b-9"] {
        let domain = dz.available_domain(domain_name).await;
        let root = root_unit(&dz, &domain).await;
        let got = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/domain-units/{root}"),
                None,
            )
            .await;
        assert_eq!(
            got.status, 200,
            "case {domain_name:?}: the root unit must be readable, got {} {:?}",
            got.status, got.body
        );
        assert_eq!(
            (got.s("id"), got.s("domainUnitId")),
            (root.clone(), root.clone()),
            "case {domain_name:?}: expected the root unit's id under both names, got {:?}",
            got.body
        );
        assert_eq!(
            got.s("description"),
            service_com_amazonaws_datazone_datazone::state::ROOT_DOMAIN_UNIT_DESCRIPTION,
            "case {domain_name:?}: expected the service's own root description, got {:?}",
            got.body
        );
        assert_eq!(
            id_list(&got, "ancestorDomainUnitIds"),
            Vec::<String>::new(),
            "case {domain_name:?}: the root unit has no ancestor, got {:?}",
            got.body
        );
        assert!(
            got.body
                .get("ancestorDomainUnitIds")
                .is_some_and(Value::is_array),
            "case {domain_name:?}: the empty chain is still on the wire, got {:?}",
            got.body
        );
        assert_eq!(
            seconds(&got, "lastUpdatedAt"),
            seconds(&got, "createdAt"),
            "case {domain_name:?}: nothing has updated the root unit, got {:?}",
            got.body
        );
    }
}

#[tokio::test]
async fn a_create_naming_a_parent_this_domain_does_not_hold_is_denied() {
    let dz = Emulator::new();
    let domain = dz.available_domain("denied-parent").await;
    let root = root_unit(&dz, &domain).await;
    let other = dz.available_domain("the-other-domain").await;
    let other_root = root_unit(&dz, &other).await;
    let child = create_unit(&dz, &domain, &root, "a child", "fixture")
        .await
        .s("id");
    let deleted = create_unit(&dz, &domain, &root, "about to go", "fixture")
        .await
        .s("id");
    let removed = dz
        .call(
            "DELETE",
            &format!("/v2/domains/{domain}/domain-units/{deleted}"),
            None,
        )
        .await;
    assert_eq!(
        removed.status, 204,
        "deleting the fixture unit: expected 204, got {} {:?}",
        removed.status, removed.body
    );

    // The rows differ along WHY the parent is not one of this domain's units: an id
    // nothing ever created, one at each bound of `DomainUnitId`'s length (1..256,
    // smithy_query shape="DomainUnitId"), a unit this domain deleted, and a unit that is
    // stored but in ANOTHER domain.
    let cases = [
        ("an id nothing created", "nosuchparent".to_string()),
        ("an id of one character, the modelled minimum", "x".to_string()),
        (
            "an id of 256 characters, the modelled maximum",
            "p".repeat(256),
        ),
        ("a unit this domain deleted", deleted.clone()),
        ("a unit stored in another domain", other_root.clone()),
    ];

    for (label, parent) in cases {
        let answer = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/domain-units"),
                Some(json!({ "name": "orphan", "parentDomainUnitIdentifier": parent })),
            )
            .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                403,
                "AccessDeniedException",
                "User is not permitted to perform operation: CreateDomainUnit, or the requested \
                 resource does not exist"
                    .to_string()
            ),
            "case {label:?}: expected the modelled denial, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // The refusals left the hierarchy exactly as it was: the one surviving child.
    let page = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/domain-units?parentDomainUnitIdentifier={root}"),
            None,
        )
        .await;
    assert_eq!(
        listed(&page),
        vec![(child.clone(), child, "a child".to_string())],
        "the refused creates must not have changed the stored hierarchy, got {:?}",
        page.body
    );

    // The LISTING of the same member keeps the answer every other listing of this service
    // gives an unresolvable member — bad input — because nothing recorded says a listing
    // is denied; only the CREATE's parent reference is.
    for (label, parent) in [
        ("an id nothing created", "nosuchparent".to_string()),
        ("a unit this domain deleted", deleted),
        ("a unit stored in another domain", other_root),
    ] {
        let answer = dz
            .call(
                "GET",
                &format!(
                    "/v2/domains/{domain}/domain-units?parentDomainUnitIdentifier={parent}"
                ),
                None,
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected the listing's own refusal, got {} {:?}",
            answer.status,
            answer.body
        );
    }
}

#[tokio::test]
async fn an_update_of_a_unit_this_domain_does_not_hold_is_refused() {
    let dz = Emulator::new();
    let domain = dz.available_domain("update-unit-refusals").await;
    let root = root_unit(&dz, &domain).await;
    let taken = create_unit(&dz, &domain, &root, "taken name", "fixture")
        .await
        .s("id");
    let sibling = create_unit(&dz, &domain, &root, "the sibling", "fixture")
        .await
        .s("id");
    let doomed = create_unit(&dz, &domain, &root, "doomed", "fixture")
        .await
        .s("id");
    let removed = dz
        .call(
            "DELETE",
            &format!("/v2/domains/{domain}/domain-units/{doomed}"),
            None,
        )
        .await;
    assert_eq!(
        removed.status, 204,
        "deleting the fixture unit: expected 204, got {} {:?}",
        removed.status, removed.body
    );

    // (why it is refused, the domain, the unit, the patch, the status, the error code)
    let cases = [
        (
            "a unit this domain never held",
            domain.clone(),
            "nosuchunit".to_string(),
            json!({ "name": "renamed" }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a unit this domain deleted",
            domain.clone(),
            doomed.clone(),
            json!({ "name": "renamed" }),
            403,
            "AccessDeniedException",
        ),
        (
            "a unit addressed through a domain the store serves no record of",
            "dzd_nosuchdomain000".to_string(),
            sibling.clone(),
            json!({ "name": "renamed" }),
            403,
            "AccessDeniedException",
        ),
        (
            // A name is unique among ONE parent's children, the scope the create
            // enforces, so a rename onto a sibling's name conflicts.
            "a rename onto a sibling's name",
            domain.clone(),
            sibling.clone(),
            json!({ "name": "taken name" }),
            409,
            "ConflictException",
        ),
    ];

    for (label, scope, unit, patch, status, code) in cases {
        let answer = dz
            .call(
                "PUT",
                &format!("/v2/domains/{scope}/domain-units/{unit}"),
                Some(patch),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, code),
            "case {label:?}: expected {status} {code}, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // A unit re-asserting the name it already has is NOT a self-collision, and the
    // refusals above wrote nothing.
    let same = dz
        .call(
            "PUT",
            &format!("/v2/domains/{domain}/domain-units/{sibling}"),
            Some(json!({ "name": "the sibling" })),
        )
        .await;
    assert_eq!(
        same.status, 200,
        "case \"the name it already has\": expected 200, got {} {:?}",
        same.status, same.body
    );
    let read_back = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/domain-units/{taken}"),
            None,
        )
        .await;
    assert_eq!(
        read_back.s("name"),
        "taken name",
        "the refused renames must not have touched the unit holding the name, got {:?}",
        read_back.body
    );
}
