// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetSegmentMembership`.
//!
//! The rule under test: a segment is its CRITERIA, so membership is derived on every read
//! from the segment definition and the profiles the domain stores — the answer for one
//! requested profile is `PRESENT` when the definition's criteria hold of that stored
//! profile and `ABSENT` when they do not, with the groups combined by `Include`, a group's
//! dimensions and source segments by its `Type` and `SourceType`, and each dimension
//! comparing what the profile carries for the member it names against its `Values` under its
//! `DimensionType`. A requested id the domain holds no profile for is a per-item entry in
//! `Failures` carrying the status that lookup would be refused with on its own, and criteria
//! the service cannot evaluate from a stored profile leave that profile's membership
//! reported as a failure rather than guessed. The read changes nothing.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::segment_membership::{
    MAX_MEMBERSHIP_CRITERIA, MAX_SOURCE_SEGMENT_DEPTH,
};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The two profiles every criteria case is answered over, each a distinct row along the
/// members the dimensions below segment on.
const ADA: &str = "ada";
const ALAN: &str = "alan";

/// `GetSegmentMembership` over the wire:
/// `POST /domains/{DomainName}/segments/{SegmentDefinitionName}/membership`.
async fn membership(
    emulator: &Emulator,
    domain: &str,
    name: &str,
    profile_ids: &[&str],
) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/segments/{name}/membership"),
            json!({ "ProfileIds": profile_ids }),
        )
        .await
}

/// `CreateSegmentDefinition` over the wire, asserting it succeeded:
/// `POST /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn define_segment(emulator: &Emulator, domain: &str, name: &str, criteria: Value) {
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}/segment-definitions/{name}"),
            json!({ "DisplayName": name, "SegmentGroups": criteria }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected CreateSegmentDefinition 200, got {status} {body:?}"
    );
}

/// `SegmentGroups` holding ONE group of dimensions, with the two combining options of the
/// group and the one of the structure stated.
fn one_group(include: &str, group_type: &str, dimensions: Vec<Value>) -> Value {
    json!({
        "Include": include,
        "Groups": [{ "Type": group_type, "SourceType": "ALL", "Dimensions": dimensions }],
    })
}

/// One `Dimension` on the profile's own members: `ProfileAttributes` carrying the members
/// `body` names.
fn profile_dimension(body: Value) -> Value {
    json!({ "ProfileAttributes": body })
}

/// One condition: a `DimensionType` out of the modelled enum and the values it applies to.
fn condition(dimension_type: &str, values: &[&str]) -> Value {
    json!({ "DimensionType": dimension_type, "Values": values })
}

/// The two profiles the criteria cases are answered over, created in `domain`: their ids,
/// keyed by the names this suite refers to them by.
///
/// They differ along every member the cases segment on — the name members, the email
/// address, the birth date, the address and three entries of the `Attributes` map (a label, a
/// number and a list) — so a case's expectation is a statement about the criteria and not
/// about which profile was written first.
async fn create_profiles(emulator: &Emulator, domain: &str) -> Vec<(&'static str, String)> {
    let ada = emulator
        .create_profile(
            domain,
            json!({
                "FirstName": "Ada",
                "LastName": "Lovelace",
                "EmailAddress": "ada@example.com",
                "BirthDate": "1815-12-10",
                "PartyTypeString": "INDIVIDUAL",
                "Address": { "City": "London", "Country": "UK" },
                "Attributes": {
                    "LoyaltyTier": "GOLD",
                    "LifetimeSpend": "1200",
                    "Interests": "books,math",
                    "Nickname": "Ada",
                },
            }),
        )
        .await;
    let alan = emulator
        .create_profile(
            domain,
            json!({
                "FirstName": "Alan",
                "LastName": "Turing",
                "EmailAddress": "alan@example.net",
                "BirthDate": "1912-06-23",
                "PartyTypeString": "INDIVIDUAL",
                "Address": { "City": "Wilmslow", "Country": "UK" },
                "Attributes": {
                    "LoyaltyTier": "SILVER",
                    "LifetimeSpend": "80",
                    "Interests": "codes",
                },
            }),
        )
        .await;
    vec![(ADA, ada), (ALAN, alan)]
}

/// The names of the profiles a response reports `PRESENT`, in the order the answers came
/// back, read through `ids` so a failure names the profile rather than its generated id.
fn present(case: &str, body: &Value, ids: &[(&'static str, String)]) -> Vec<&'static str> {
    let answers = body
        .get("Profiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no Profiles in {body:?}"));
    let mut present = Vec::new();
    for answer in answers {
        let profile_id = answer
            .get("ProfileId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no ProfileId in {answer:?}"));
        let name = ids
            .iter()
            .find(|(_, id)| id == profile_id)
            .map(|(name, _)| *name)
            .unwrap_or_else(|| panic!("case {case:?}: unrequested id {profile_id} in {body:?}"));
        let result = answer.get("QueryResult").and_then(Value::as_str);
        // The profile the domain stores is reported beside the answer either way, so a
        // caller reads which profile a result is about off the same entry.
        assert_eq!(
            answer
                .get("Profile")
                .and_then(|profile| profile.get("ProfileId"))
                .and_then(Value::as_str),
            Some(profile_id),
            "case {case:?}: expected the profile's own record beside its answer, got {answer:?}"
        );
        match result {
            Some("PRESENT") => present.push(name),
            Some("ABSENT") => {}
            other => panic!("case {case:?}: expected PRESENT or ABSENT, got {other:?}"),
        }
    }
    present
}

/// RULE: a profile is `PRESENT` exactly when the definition's criteria hold of the profile
/// the domain stores — over a table spanning the dimension kinds (string, date, address
/// member, attribute label, attribute number, attribute list, a value referenced in
/// handlebar notation), every `StringDimensionType`, and all three combining options at both
/// levels.
#[tokio::test]
async fn membership_follows_the_segment_criteria() {
    let emulator = Emulator::new();
    let domain = "membership-criteria";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();

    // Each row: the criteria, and the profiles they hold of. The dimension types come from
    // the modelled enums `StringDimensionType`, `DateDimensionType` and
    // `AttributeDimensionType`; the combining options from `IncludeOptions`.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a name one profile carries, INCLUSIVE",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                )],
            ),
            vec![ADA],
        ),
        (
            "the same name, EXCLUSIVE",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("EXCLUSIVE", &["Ada"]) }),
                )],
            ),
            vec![ALAN],
        ),
        (
            "a last-name prefix, BEGINS_WITH",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "LastName": condition("BEGINS_WITH", &["Lov"]) }),
                )],
            ),
            vec![ADA],
        ),
        (
            "an email suffix, ENDS_WITH",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "EmailAddress": condition("ENDS_WITH", &[".net"]) }),
                )],
            ),
            vec![ALAN],
        ),
        (
            "a substring both emails carry, CONTAINS",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "EmailAddress": condition("CONTAINS", &["example"]) }),
                )],
            ),
            vec![ADA, ALAN],
        ),
        (
            "a value neither profile carries, INCLUSIVE",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Grace"]) }),
                )],
            ),
            vec![],
        ),
        (
            "either of two names, INCLUSIVE over two values",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada", "Alan"]) }),
                )],
            ),
            vec![ADA, ALAN],
        ),
        (
            "a birth date, BEFORE",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "BirthDate": condition("BEFORE", &["1900-01-01"]) }),
                )],
            ),
            vec![ADA],
        ),
        (
            "a birth date, AFTER",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "BirthDate": condition("AFTER", &["1900-01-01"]) }),
                )],
            ),
            vec![ALAN],
        ),
        (
            "a birth date, BETWEEN two bounds",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "BirthDate": condition("BETWEEN", &["1900-01-01", "2000-01-01"]),
                }))],
            ),
            vec![ALAN],
        ),
        (
            "a birth date, NOT_BETWEEN the same bounds",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "BirthDate": condition("NOT_BETWEEN", &["1900-01-01", "2000-01-01"]),
                }))],
            ),
            vec![ADA],
        ),
        (
            "a birth date, ON the day one profile carries",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "BirthDate": condition("ON", &["1912-06-23"]) }),
                )],
            ),
            vec![ALAN],
        ),
        (
            "a city, on the profile's address",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Address": { "City": condition("INCLUSIVE", &["London"]) },
                }))],
            ),
            vec![ADA],
        ),
        (
            "a country both addresses carry",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Address": { "Country": condition("INCLUSIVE", &["UK"]) },
                }))],
            ),
            vec![ADA, ALAN],
        ),
        (
            "an attribute label, INCLUSIVE",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Attributes": { "LoyaltyTier": condition("INCLUSIVE", &["GOLD"]) },
                }))],
            ),
            vec![ADA],
        ),
        (
            "an attribute number, GREATER_THAN",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Attributes": { "LifetimeSpend": condition("GREATER_THAN", &["100"]) },
                }))],
            ),
            vec![ADA],
        ),
        (
            "an attribute number, LESS_THAN_OR_EQUAL",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Attributes": { "LifetimeSpend": condition("LESS_THAN_OR_EQUAL", &["80"]) },
                }))],
            ),
            vec![ALAN],
        ),
        (
            "an attribute list, LIST_CONTAINS one item",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Attributes": { "Interests": condition("LIST_CONTAINS", &["math"]) },
                }))],
            ),
            vec![ADA],
        ),
        (
            "an attribute list, LIST_CONTAINS_ALL of two items",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Attributes": {
                        "Interests": condition("LIST_CONTAINS_ALL", &["math", "books"]),
                    },
                }))],
            ),
            vec![ADA],
        ),
        (
            "an attribute compared with a member of the same profile, in handlebar notation",
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(json!({
                    "Attributes": {
                        "Nickname": condition("INCLUSIVE", &["{{_profile.FirstName}}"]),
                    },
                }))],
            ),
            vec![ADA],
        ),
        (
            "two dimensions of one group, Type ANY",
            one_group(
                "ALL",
                "ANY",
                vec![
                    profile_dimension(json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) })),
                    profile_dimension(json!({ "LastName": condition("INCLUSIVE", &["Turing"]) })),
                ],
            ),
            vec![ADA, ALAN],
        ),
        (
            "two dimensions of one group, Type ALL",
            one_group(
                "ALL",
                "ALL",
                vec![
                    profile_dimension(json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) })),
                    profile_dimension(json!({ "LastName": condition("INCLUSIVE", &["Turing"]) })),
                ],
            ),
            vec![],
        ),
        (
            "one dimension of one group, Type NONE",
            one_group(
                "ALL",
                "NONE",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                )],
            ),
            vec![ALAN],
        ),
        (
            "two groups, Include ALL",
            json!({
                "Include": "ALL",
                "Groups": [
                    {
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [profile_dimension(
                            json!({ "Address": { "Country": condition("INCLUSIVE", &["UK"]) } }),
                        )],
                    },
                    {
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [profile_dimension(
                            json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                        )],
                    },
                ],
            }),
            vec![ADA],
        ),
        (
            "two groups, Include ANY",
            json!({
                "Include": "ANY",
                "Groups": [
                    {
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [profile_dimension(
                            json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                        )],
                    },
                    {
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [profile_dimension(
                            json!({ "LastName": condition("INCLUSIVE", &["Turing"]) }),
                        )],
                    },
                ],
            }),
            vec![ADA, ALAN],
        ),
        (
            "one group, Include NONE",
            one_group(
                "NONE",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                )],
            ),
            vec![ALAN],
        ),
    ];

    for (index, (case, criteria, expected)) in cases.iter().enumerate() {
        let name = format!("criteria-{index}");
        define_segment(&emulator, domain, &name, criteria.clone()).await;
        let (status, body) = membership(&emulator, domain, &name, &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentMembership 200, got {status} {body:?}"
        );
        assert_eq!(
            body.get("SegmentDefinitionName").and_then(Value::as_str),
            Some(name.as_str()),
            "case {case:?}: expected the addressed definition reported, got {body:?}"
        );
        assert_eq!(
            body.get("Failures").and_then(Value::as_array),
            Some(&Vec::new()),
            "case {case:?}: expected no failures, got {body:?}"
        );
        assert!(
            body.get("LastComputedAt").is_none(),
            "case {case:?}: expected no LastComputedAt before any computation, got {body:?}"
        );
        let answered = present(case, &body, &ids);
        assert_eq!(
            answered, *expected,
            "case {case:?}: expected {expected:?} PRESENT, got {answered:?}"
        );
    }
}

/// RULE: a group's `SourceSegments` are the definitions the group's data comes from, so the
/// profiles it selects are those the referenced definitions hold of — combined by
/// `SourceType` and then filtered by the group's own dimensions. A reference to a definition
/// the domain does not hold selects no profile.
#[tokio::test]
async fn membership_follows_source_segments() {
    let emulator = Emulator::new();
    let domain = "membership-sources";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();

    define_segment(
        &emulator,
        domain,
        "uk",
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(json!({
                "Address": { "Country": condition("INCLUSIVE", &["UK"]) },
            }))],
        ),
    )
    .await;
    define_segment(
        &emulator,
        domain,
        "named-ada",
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(
                json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
            )],
        ),
    )
    .await;

    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a source segment alone",
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ALL",
                    "SourceSegments": [{ "SegmentDefinitionName": "named-ada" }],
                }],
            }),
            vec![ADA],
        ),
        (
            "a source segment narrowed by the group's own dimension",
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ALL",
                    "SourceSegments": [{ "SegmentDefinitionName": "uk" }],
                    "Dimensions": [profile_dimension(
                        json!({ "LastName": condition("INCLUSIVE", &["Turing"]) }),
                    )],
                }],
            }),
            vec![ALAN],
        ),
        (
            "two source segments, SourceType ALL",
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ALL",
                    "SourceSegments": [
                        { "SegmentDefinitionName": "uk" },
                        { "SegmentDefinitionName": "named-ada" },
                    ],
                }],
            }),
            vec![ADA],
        ),
        (
            "two source segments, SourceType ANY",
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ANY",
                    "SourceSegments": [
                        { "SegmentDefinitionName": "uk" },
                        { "SegmentDefinitionName": "named-ada" },
                    ],
                }],
            }),
            vec![ADA, ALAN],
        ),
        (
            "a source segment, SourceType NONE",
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "NONE",
                    "SourceSegments": [{ "SegmentDefinitionName": "named-ada" }],
                }],
            }),
            vec![ALAN],
        ),
        (
            "a source segment the domain does not hold",
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ALL",
                    "SourceSegments": [{ "SegmentDefinitionName": "no-such-segment" }],
                }],
            }),
            vec![],
        ),
    ];

    for (index, (case, criteria, expected)) in cases.iter().enumerate() {
        let name = format!("sourced-{index}");
        define_segment(&emulator, domain, &name, criteria.clone()).await;
        let (status, body) = membership(&emulator, domain, &name, &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentMembership 200, got {status} {body:?}"
        );
        let answered = present(case, &body, &ids);
        assert_eq!(
            answered, *expected,
            "case {case:?}: expected {expected:?} PRESENT, got {answered:?}"
        );
    }
}

/// A chain of `hops` definitions in `domain`, named `<prefix>-0` .. `<prefix>-<hops>`: the
/// far end states the criteria (the first name), and every link before it names the next one
/// as its source segment, so reading `<prefix>-0` resolves exactly `hops` references.
async fn define_chain(emulator: &Emulator, domain: &str, prefix: &str, hops: usize) {
    define_segment(
        emulator,
        domain,
        &format!("{prefix}-{hops}"),
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(
                json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
            )],
        ),
    )
    .await;
    for link in (0..hops).rev() {
        let next = format!("{prefix}-{}", link + 1);
        define_segment(
            emulator,
            domain,
            &format!("{prefix}-{link}"),
            json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "SourceType": "ALL",
                    "SourceSegments": [{ "SegmentDefinitionName": next }],
                }],
            }),
        )
        .await;
    }
}

/// Every requested profile reported as a failure, with the status of a service-side failure.
fn assert_all_failed(case: &str, body: &Value, requested: &[&str]) {
    assert_eq!(
        body.get("Profiles").and_then(Value::as_array),
        Some(&Vec::new()),
        "case {case:?}: expected no profile answered, got {body:?}"
    );
    let failures = body
        .get("Failures")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no Failures in {body:?}"));
    assert_eq!(
        failures.len(),
        requested.len(),
        "case {case:?}: expected one failure per requested id, got {failures:?}"
    );
    for failure in failures {
        assert_eq!(
            failure.get("Status").and_then(Value::as_i64),
            Some(500),
            "case {case:?}: expected the status of a service-side failure, got {failure:?}"
        );
    }
}

/// RULE: a reading of membership is BOUNDED — in the depth of the `SourceSegments` chain it
/// follows and in the number of criteria it reads — and a reading that runs past a bound
/// reports that profile as a failure, exactly as any other criteria the service cannot finish
/// reading. A definition reachable through many references states the same criteria about the
/// same profile each time, so it is read ONCE per profile: a layered set of definitions costs
/// the number of definitions, not the number of paths through them.
#[tokio::test]
async fn the_reading_of_membership_is_bounded() {
    let emulator = Emulator::new();
    let domain = "membership-bounds";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();

    // A chain exactly as long as the reading follows resolves to the criteria at its far end.
    let within = usize::from(MAX_SOURCE_SEGMENT_DEPTH);
    define_chain(&emulator, domain, "within", within).await;
    let (status, body) = membership(&emulator, domain, "within-0", &requested).await;
    assert_eq!(
        status, 200,
        "case {within:?} hops: expected GetSegmentMembership 200, got {status} {body:?}"
    );
    assert_eq!(
        present("a chain within the depth the reading follows", &body, &ids),
        vec![ADA],
        "case {within:?} hops: expected the criteria at the chain's far end to decide, got {body:?}"
    );

    // One hop further than it follows is reported unreadable rather than guessed.
    let beyond = within + 1;
    define_chain(&emulator, domain, "beyond", beyond).await;
    let (status, body) = membership(&emulator, domain, "beyond-0", &requested).await;
    assert_eq!(
        status, 200,
        "case {beyond:?} hops: expected GetSegmentMembership 200, got {status} {body:?}"
    );
    assert_all_failed("a chain past the depth the reading follows", &body, &requested);

    // A layered set of definitions, each layer naming the next one several times: more PATHS
    // through it than one reading may read criteria, so an answer at all is what shows a
    // definition is read once per profile rather than once per path.
    let layers: u32 = 5;
    let fan: u32 = 6;
    assert!(
        fan.pow(layers) > MAX_MEMBERSHIP_CRITERIA,
        "the layered case must describe more paths ({}) than one reading's criteria budget ({MAX_MEMBERSHIP_CRITERIA})",
        fan.pow(layers)
    );
    define_segment(
        &emulator,
        domain,
        &format!("fan-{layers}"),
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(
                json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
            )],
        ),
    )
    .await;
    for layer in (0..layers).rev() {
        let next = format!("fan-{}", layer + 1);
        let sources: Vec<Value> = (0..fan)
            .map(|_| json!({ "SegmentDefinitionName": next }))
            .collect();
        define_segment(
            &emulator,
            domain,
            &format!("fan-{layer}"),
            json!({
                "Include": "ALL",
                "Groups": [{ "Type": "ALL", "SourceType": "ANY", "SourceSegments": sources }],
            }),
        )
        .await;
    }
    let (status, body) = membership(&emulator, domain, "fan-0", &requested).await;
    assert_eq!(
        status, 200,
        "case layered definitions: expected GetSegmentMembership 200, got {status} {body:?}"
    );
    assert_eq!(
        present("layered definitions naming one another", &body, &ids),
        vec![ADA],
        "case layered definitions: expected the criteria at the far layer to decide, got {body:?}"
    );
}

/// RULE: a requested id the domain holds no profile for is a per-item entry in `Failures`
/// carrying the status that lookup would be refused with on its own, which is what makes the
/// query partial-success: the ids the domain does hold are still answered. The same id asked
/// about twice is answered once.
#[tokio::test]
async fn an_absent_profile_is_a_per_item_failure() {
    let emulator = Emulator::new();
    let domain = "membership-failures";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    define_segment(
        &emulator,
        domain,
        "named-ada",
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(
                json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
            )],
        ),
    )
    .await;

    // Two ids no profile was created with, each of them a `uuid` as the model spells one
    // (`^[a-f0-9]{32}$`), so what the request carries is well formed and what is missing is
    // the profile.
    let absent = ["0".repeat(32), "abcdef01234567890abcdef012345678".to_string()];
    let ada = ids
        .iter()
        .find(|(name, _)| *name == ADA)
        .map(|(_, id)| id.clone())
        .expect("the created profile");
    let requested: Vec<&str> = vec![
        absent[0].as_str(),
        ada.as_str(),
        absent[1].as_str(),
        // The same id twice: one answer, not two.
        ada.as_str(),
    ];

    let (status, body) = membership(&emulator, domain, "named-ada", &requested).await;
    assert_eq!(
        status, 200,
        "expected GetSegmentMembership 200, got {status} {body:?}"
    );
    let answers = body
        .get("Profiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no Profiles in {body:?}"));
    assert_eq!(
        answers.len(),
        1,
        "expected one answer for the one stored profile, got {answers:?}"
    );
    assert_eq!(
        answers[0].get("QueryResult").and_then(Value::as_str),
        Some("PRESENT"),
        "expected the stored profile answered, got {:?}",
        answers[0]
    );

    let failures = body
        .get("Failures")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no Failures in {body:?}"));
    assert_eq!(
        failures.len(),
        absent.len(),
        "expected one failure per absent id, got {failures:?}"
    );
    for (index, profile_id) in absent.iter().enumerate() {
        let failure = &failures[index];
        assert_eq!(
            failure.get("ProfileId").and_then(Value::as_str),
            Some(profile_id.as_str()),
            "case {profile_id:?}: expected the requested id reported, got {failure:?}"
        );
        assert_eq!(
            failure.get("Status").and_then(Value::as_i64),
            Some(404),
            "case {profile_id:?}: expected the status of an absent resource, got {failure:?}"
        );
        assert_eq!(
            failure.get("Message").and_then(Value::as_str),
            Some(
                service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::PROFILE_NOT_FOUND_IN_DOMAIN
            ),
            "case {profile_id:?}: expected the service's fixed sentence for an absent profile, got {failure:?}"
        );
    }
}

/// RULE: criteria whose evaluation needs something this service does not compute from a
/// stored profile — a definition built from a SQL query, or a group that (through its source
/// segments) names itself — leave the asked-for profile's membership UNKNOWN, and an unknown
/// membership is reported as a per-item failure rather than guessed `PRESENT` or `ABSENT`.
#[tokio::test]
async fn criteria_that_cannot_be_evaluated_are_reported_as_failures() {
    let emulator = Emulator::new();
    let domain = "membership-unknown";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();

    // A definition created from a SQL query — the other kind of criteria
    // `GetSegmentDefinitionResponse$SegmentType` names.
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}/segment-definitions/by-query"),
            json!({
                "DisplayName": "by-query",
                "SegmentSqlQuery": "select * from profile where first_name = 'Ada'",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected CreateSegmentDefinition 200, got {status} {body:?}"
    );

    // A definition whose only group sources ITSELF, so following the references never
    // reaches criteria stated on a profile.
    define_segment(
        &emulator,
        domain,
        "self-sourced",
        json!({
            "Include": "ALL",
            "Groups": [{
                "Type": "ALL",
                "SourceType": "ALL",
                "SourceSegments": [{ "SegmentDefinitionName": "self-sourced" }],
            }],
        }),
    )
    .await;

    // A dimension on a CALCULATED attribute, whose value is an aggregate this service does
    // not compute yet.
    define_segment(
        &emulator,
        domain,
        "by-calculated",
        json!({
            "Include": "ALL",
            "Groups": [{
                "Type": "ALL",
                "SourceType": "ALL",
                "Dimensions": [{
                    "CalculatedAttributes": {
                        "_orderCount": condition("GREATER_THAN", &["3"]),
                    },
                }],
            }],
        }),
    )
    .await;

    for case in ["by-query", "self-sourced", "by-calculated"] {
        let (status, body) = membership(&emulator, domain, case, &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentMembership 200, got {status} {body:?}"
        );
        assert_all_failed(case, &body, &requested);
        let failures = body
            .get("Failures")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no Failures in {body:?}"));
        for failure in failures {
            let message = failure.get("Message").and_then(Value::as_str).unwrap_or("");
            assert!(
                message.contains(case),
                "case {case:?}: expected the definition named in the failure, got {failure:?}"
            );
        }
    }
}

/// RULE: a resource the request addresses but the service does not hold — the domain, or the
/// segment definition in it ("[n]eeds to be a valid, and existing segment Id") — is
/// `ResourceNotFoundException` (404), worded with the service's sentence for that resource.
#[tokio::test]
async fn an_absent_domain_or_definition_is_not_found() {
    let emulator = Emulator::new();
    let domain = "membership-absent";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();
    define_segment(
        &emulator,
        domain,
        "named-ada",
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(
                json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
            )],
        ),
    )
    .await;

    let cases = [
        (
            "a domain that was never created",
            "no-such-domain",
            "named-ada",
            service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::domain_not_found("no-such-domain"),
        ),
        (
            "a definition the domain does not hold",
            domain,
            "no-such-segment",
            service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::membership_segment_definition_not_found(),
        ),
    ];

    for (case, addressed_domain, name, expected) in cases {
        let (status, body) = membership(&emulator, addressed_domain, name, &requested).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the service's sentence, got {:?}",
            error_message(&body)
        );
    }
}

/// RULE: the query is a READ — it derives membership from state and changes nothing, so
/// asking twice answers the same, and a profile the criteria moved into the segment moves
/// out again when the profile is updated out of them.
#[tokio::test]
async fn the_query_reads_state_and_reflects_later_writes() {
    let emulator = Emulator::new();
    let domain = "membership-reads";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();
    define_segment(
        &emulator,
        domain,
        "gold",
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(json!({
                "Attributes": { "LoyaltyTier": condition("INCLUSIVE", &["GOLD"]) },
            }))],
        ),
    )
    .await;

    let (_, first) = membership(&emulator, domain, "gold", &requested).await;
    let (_, second) = membership(&emulator, domain, "gold", &requested).await;
    assert_eq!(
        present("read twice: the first read", &first, &ids),
        present("read twice: the second read", &second, &ids),
        "expected the same membership from two reads, got {first:?} then {second:?}"
    );
    assert_eq!(
        present("read twice", &first, &ids),
        vec![ADA],
        "expected the profile carrying the attribute, got {first:?}"
    );

    // `UpdateProfile` takes the other profile INTO the segment and the first one out of it,
    // so the next read answers from the state as it now stands.
    let ada = ids
        .iter()
        .find(|(name, _)| *name == ADA)
        .map(|(_, id)| id.clone())
        .expect("the created profile");
    let alan = ids
        .iter()
        .find(|(name, _)| *name == ALAN)
        .map(|(_, id)| id.clone())
        .expect("the created profile");
    for (profile_id, tier) in [(&ada, "SILVER"), (&alan, "GOLD")] {
        let (status, body) = emulator
            .send(
                "PUT",
                &format!("/domains/{domain}/profiles"),
                Some(json!({
                    "ProfileId": profile_id,
                    "Attributes": { "LoyaltyTier": tier },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {tier:?}: expected UpdateProfile 200, got {status} {body:?}"
        );
    }

    let (_, after) = membership(&emulator, domain, "gold", &requested).await;
    assert_eq!(
        present("after the update", &after, &ids),
        vec![ALAN],
        "expected the membership the updated attributes imply, got {after:?}"
    );
}

/// The destination and the role a snapshot create names. Nothing in this assembly answers
/// the export or the trust-policy question, so the create is served and what the assertions
/// below are about is the membership computation it performs.
const SNAPSHOT_DESTINATION: &str = "s3://segment-exports/out";
const SNAPSHOT_ROLE: &str = "arn:aws:iam::000000000000:role/segment-export";

/// `CreateSegmentSnapshot` over the wire, asserting it succeeded: the call that computes one
/// segment definition's membership over the profiles the domain holds.
async fn compute_membership(emulator: &Emulator, domain: &str, name: &str) {
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}/segments/{name}/snapshots"),
            json!({
                "DataFormat": "CSV",
                "DestinationUri": SNAPSHOT_DESTINATION,
                "RoleArn": SNAPSHOT_ROLE,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected CreateSegmentSnapshot 200, got {status} {body:?}"
    );
}

/// `CreateSegmentDefinition` over the wire with whatever criteria the row names, asserting it
/// succeeded.
async fn define_segment_with(emulator: &Emulator, domain: &str, name: &str, criteria: Value) {
    let mut body = criteria;
    body["DisplayName"] = json!(name);
    let (status, answered) = emulator
        .post(&format!("/domains/{domain}/segment-definitions/{name}"), body)
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected CreateSegmentDefinition 200, got {status} {answered:?}"
    );
}

/// RULE: `LastComputedAt` is optional and reports a computation of the segment's membership
/// the service actually recorded, so it is ABSENT from the answer for a definition no
/// computation has been performed for — deriving the answers one query asks for records no
/// computation, however many times it is asked.
///
/// The rows differ along what the rule generalises over: which criteria the definition
/// carries (criteria that hold of a requested profile, criteria that hold of none, criteria
/// this service cannot evaluate at all), how many ids the query names and whether the domain
/// holds a profile for them, and how often the query is repeated.
#[tokio::test]
async fn last_computed_at_is_absent_until_a_computation_is_recorded() {
    let emulator = Emulator::new();
    let domain = "membership-uncomputed";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();
    let first = vec![requested[0]];

    let cases: Vec<(&str, Value, Vec<&str>, usize)> = vec![
        (
            "criteria that hold of a requested profile",
            json!({
                "SegmentGroups": one_group(
                    "ALL",
                    "ALL",
                    vec![profile_dimension(json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }))],
                ),
            }),
            requested.clone(),
            1,
        ),
        (
            "criteria that hold of none of the requested profiles",
            json!({
                "SegmentGroups": one_group(
                    "ALL",
                    "ALL",
                    vec![profile_dimension(
                        json!({ "FirstName": condition("INCLUSIVE", &["Grace"]) }),
                    )],
                ),
            }),
            requested.clone(),
            1,
        ),
        (
            "one id, queried twice",
            json!({
                "SegmentGroups": one_group(
                    "ALL",
                    "ALL",
                    vec![profile_dimension(json!({ "LastName": condition("INCLUSIVE", &["Turing"]) }))],
                ),
            }),
            first.clone(),
            2,
        ),
        (
            "an id the domain holds no profile for",
            json!({
                "SegmentGroups": one_group(
                    "ALL",
                    "ALL",
                    vec![profile_dimension(json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }))],
                ),
            }),
            vec!["0123456789abcdef0123456789abcdef"],
            1,
        ),
        (
            "criteria this service cannot evaluate from a stored profile",
            json!({ "SegmentSqlQuery": "select * from profiles" }),
            requested.clone(),
            1,
        ),
    ];

    for (index, (case, criteria, queried, reads)) in cases.iter().enumerate() {
        let name = format!("uncomputed-{index}");
        define_segment_with(&emulator, domain, &name, criteria.clone()).await;
        for read in 0..*reads {
            let (status, body) = membership(&emulator, domain, &name, queried).await;
            assert_eq!(
                status, 200,
                "case {case:?} read {read}: expected GetSegmentMembership 200, got {status} {body:?}"
            );
            assert_eq!(
                body.get("LastComputedAt"),
                None,
                "case {case:?} read {read}: expected no LastComputedAt before any computation, \
                 got {body:?}"
            );
        }
    }
}

/// RULE: once the segment's membership HAS been computed, `LastComputedAt` reports the
/// instant of that recorded computation — the same instant to every later read, since a read
/// records none of its own, and only for the definition whose membership was computed.
#[tokio::test]
async fn last_computed_at_reports_the_recorded_computation() {
    let emulator = Emulator::new();
    let domain = "membership-computed-at";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();
    for name in ["computed", "untouched"] {
        define_segment(
            &emulator,
            domain,
            name,
            one_group(
                "ALL",
                "ALL",
                vec![profile_dimension(
                    json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
                )],
            ),
        )
        .await;
    }

    compute_membership(&emulator, domain, "computed").await;

    let (status, body) = membership(&emulator, domain, "computed", &requested).await;
    assert_eq!(
        status, 200,
        "case \"computed\": expected GetSegmentMembership 200, got {status} {body:?}"
    );
    let computed = body
        .get("LastComputedAt")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!("case \"computed\": expected the computation reported, got {body:?}")
        });
    assert!(
        computed > 0.0,
        "case \"computed\": expected an instant of the epoch, got {computed:?}"
    );

    let (_, again) = membership(&emulator, domain, "computed", &requested).await;
    assert_eq!(
        again.get("LastComputedAt").and_then(Value::as_f64),
        Some(computed),
        "case \"computed, read again\": expected the same computation, got {again:?}"
    );

    let (_, untouched) = membership(&emulator, domain, "untouched", &requested).await;
    assert_eq!(
        untouched.get("LastComputedAt"),
        None,
        "case \"untouched\": expected no computation for the other definition, got {untouched:?}"
    );

    // Computing the same segment's membership again is the computation it then reports.
    compute_membership(&emulator, domain, "computed").await;
    let (_, recomputed) = membership(&emulator, domain, "computed", &requested).await;
    let latest = recomputed
        .get("LastComputedAt")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!("case \"recomputed\": expected the computation reported, got {recomputed:?}")
        });
    assert!(
        latest >= computed,
        "case \"recomputed\": expected the later computation, got {latest:?} after {computed:?}"
    );
}

/// RULE: a membership query naming a segment definition the domain does not hold is refused
/// with this surface's one fixed sentence for that absence, which has no variable part — the
/// requested name is not interpolated into it.
///
/// The rows differ along the name the request carries: its length (the modelled 1- and
/// 64-character bounds included), its character classes, and whether it differs from a held
/// definition only in case or by one character.
#[tokio::test]
async fn an_absent_definition_is_refused_with_one_fixed_sentence() {
    let emulator = Emulator::new();
    let domain = "membership-absent-names";
    emulator.create_domain(domain, 30).await;
    let ids = create_profiles(&emulator, domain).await;
    let requested: Vec<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();
    define_segment(
        &emulator,
        domain,
        "named-ada",
        one_group(
            "ALL",
            "ALL",
            vec![profile_dimension(
                json!({ "FirstName": condition("INCLUSIVE", &["Ada"]) }),
            )],
        ),
    )
    .await;

    // The modelled `SegmentDefinitionName` is `len 1..64, pattern ^[a-zA-Z0-9_-]+$`, so the
    // longest name a request can carry is 64 characters and the shortest is one.
    let longest = "s".repeat(64);
    let expected =
        service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::membership_segment_definition_not_found();
    // The sentence the service answers this absence with, pinned here so the helper cannot
    // be reworded without this suite noticing.
    assert_eq!(
        expected, "Segment Definition not found.",
        "expected the service's sentence for an absent segment definition, got {expected:?}"
    );
    let names = [
        ("the shortest name there is", "s"),
        ("a plain absent name", "no-such-segment"),
        ("the longest name there is", longest.as_str()),
        ("digits only", "12345"),
        ("underscores", "no_such_segment"),
        ("a held name in another case", "NAMED-ADA"),
        ("one character more than a held name", "named-adam"),
    ];

    for (case, name) in names {
        let (status, body) = membership(&emulator, domain, name, &requested).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the service's fixed sentence, got {:?}",
            error_message(&body)
        );
    }
}
