// SPDX-License-Identifier: CC0-1.0

//! What a profile projection reports for `Attributes`, driven end to end over the real HTTP
//! surface.
//!
//! The rule under test: `Profile$Attributes` is "a key value pair of attributes of a customer
//! profile" and the member is OPTIONAL
//! (`smithy_query(query="shape", shape="Profile")`), so a projection reports the map the
//! profile was WRITTEN with and nothing else — the entries a write supplied, the EMPTY map for
//! a profile a write handed one that holds nothing, and no member at all for a profile no
//! write ever carried the member for. Nothing synthesises a map the profile does not hold, and
//! nothing drops one it does.
//!
//! The rows span what the rule generalises over:
//!
//! * what the WRITE carried: no member at all, an explicitly empty map, one entry, several;
//! * the write that carried it: the create, and an update that adds an entry, empties the map
//!   or carries no `Attributes` member at all;
//! * the READER: both projections that serve a whole profile, so one stored map is read the
//!   same way through each;
//! * and `MergeProfiles`, which RECOMPUTES the map from the profiles it folds together, so the
//!   profile it leaves behind carries one whatever its sources held.
//!
//! The HTTP plumbing and the create helpers are this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::Emulator;

/// The domain every row addresses.
const DOMAIN: &str = "attrsaswritten";

/// Both readers that serve a whole profile, as `(projection, the Attributes it reports)`.
async fn reported(emulator: &Emulator, profile_id: &str, phone: &str) -> Vec<(&'static str, Option<Value>)> {
    let (status, batch) = emulator
        .post(
            &format!("/domains/{DOMAIN}/batch-get-profiles"),
            json!({ "ProfileIds": [profile_id] }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {profile_id}: expected BatchGetProfile 200, got {status} {batch:?}"
    );
    let from_batch = batch
        .get("Profiles")
        .and_then(Value::as_array)
        .and_then(|profiles| profiles.first())
        .unwrap_or_else(|| panic!("case {profile_id}: no profile in {batch:?}"))
        .get("Attributes")
        .cloned();

    let (status, searched) = emulator
        .search(DOMAIN, json!({ "KeyName": "_phone", "Values": [phone] }), "")
        .await;
    assert_eq!(
        status, 200,
        "case {profile_id}: expected SearchProfiles 200, got {status} {searched:?}"
    );
    let from_search = searched
        .get("Items")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .unwrap_or_else(|| panic!("case {profile_id}: no profile in {searched:?}"))
        .get("Attributes")
        .cloned();

    vec![
        ("BatchGetProfile", from_batch),
        ("SearchProfiles", from_search),
    ]
}

/// RULE: a profile reports the attribute map its writes gave it — the entries supplied, the
/// empty map a write that carried the member left behind, and no member for a profile no write
/// carried one for.
#[tokio::test]
async fn a_profile_reports_the_attribute_map_its_writes_gave_it() {
    let emulator = Emulator::new();
    emulator.create_domain(DOMAIN, 90).await;

    // (case, the create, the update to apply afterwards, the map both readers must report)
    let rows: Vec<(&str, Value, Option<Value>, Option<Value>)> = vec![
        (
            "a create carrying no Attributes member",
            json!({ "PhoneNumber": "+15550000301", "FirstName": "Ada" }),
            None,
            None,
        ),
        (
            "a create carrying an empty map",
            json!({ "PhoneNumber": "+15550000302", "Attributes": {} }),
            None,
            Some(json!({})),
        ),
        (
            "a create carrying one entry",
            json!({ "PhoneNumber": "+15550000303", "Attributes": { "tier": "gold" } }),
            None,
            Some(json!({ "tier": "gold" })),
        ),
        (
            "a create carrying several",
            json!({
                "PhoneNumber": "+15550000304",
                "Attributes": { "tier": "silver", "segment": "eu" },
            }),
            None,
            Some(json!({ "tier": "silver", "segment": "eu" })),
        ),
        (
            "an update that gives a map to a profile created without one",
            json!({ "PhoneNumber": "+15550000305" }),
            Some(json!({ "Attributes": { "channel": "web" } })),
            Some(json!({ "channel": "web" })),
        ),
        (
            "an update that removes the last entry a profile held",
            json!({ "PhoneNumber": "+15550000306", "Attributes": { "tier": "gold" } }),
            Some(json!({ "Attributes": { "tier": "" } })),
            Some(json!({})),
        ),
        (
            "an update that carries no Attributes member at all",
            json!({ "PhoneNumber": "+15550000307" }),
            Some(json!({ "FirstName": "Grace" })),
            None,
        ),
    ];

    for (case, create, update, expected) in rows {
        let phone = create
            .get("PhoneNumber")
            .and_then(Value::as_str)
            .expect("every row addresses its profile by a phone number")
            .to_string();
        let profile_id = emulator.create_profile(DOMAIN, create.clone()).await;

        if let Some(patch) = update {
            let mut body = patch.clone();
            body["ProfileId"] = json!(profile_id);
            let (status, answered) = emulator
                .send("PUT", &format!("/domains/{DOMAIN}/profiles"), Some(body))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateProfile 200, got {status} {answered:?}"
            );
        }

        for (projection, carried) in reported(&emulator, &profile_id, &phone).await {
            assert_eq!(
                carried, expected,
                "case {case:?}: expected {projection} to report Attributes {expected:?}, got \
                 {carried:?}"
            );
        }
    }
}

/// RULE (the merge): `MergeProfiles` recomputes the attribute map from the profiles it folds
/// together, so the profile it leaves behind carries one — holding every attribute the sources
/// held, and empty when none of them held any.
#[tokio::test]
async fn a_merged_profile_carries_the_map_the_merge_recomputed() {
    // (case, the main profile, the profile folded into it, the map the merged profile reports)
    let rows: Vec<(&str, Value, Value, Value)> = vec![
        (
            "neither participant holds an attribute",
            json!({ "PhoneNumber": "+15550000401", "FirstName": "Ada" }),
            json!({ "PhoneNumber": "+15550000402", "LastName": "Lovelace" }),
            json!({}),
        ),
        (
            "only the folded profile holds one",
            json!({ "PhoneNumber": "+15550000403" }),
            json!({ "PhoneNumber": "+15550000404", "Attributes": { "tier": "gold" } }),
            json!({ "tier": "gold" }),
        ),
        (
            "both hold attributes, the main one winning the key they share",
            json!({ "PhoneNumber": "+15550000405", "Attributes": { "tier": "gold" } }),
            json!({
                "PhoneNumber": "+15550000406",
                "Attributes": { "tier": "silver", "segment": "eu" },
            }),
            json!({ "tier": "gold", "segment": "eu" }),
        ),
    ];

    for (case, main, folded, expected) in rows {
        // One domain per row, so a row's merge cannot reach another row's profiles.
        let emulator = Emulator::new();
        emulator.create_domain(DOMAIN, 90).await;
        let main_phone = main
            .get("PhoneNumber")
            .and_then(Value::as_str)
            .expect("the main profile is addressed by a phone number")
            .to_string();
        let main_id = emulator.create_profile(DOMAIN, main.clone()).await;
        let folded_id = emulator.create_profile(DOMAIN, folded.clone()).await;

        let (status, merged) = emulator
            .post(
                &format!("/domains/{DOMAIN}/profiles/objects/merge"),
                json!({ "MainProfileId": main_id, "ProfileIdsToBeMerged": [folded_id] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected MergeProfiles 200, got {status} {merged:?}"
        );

        for (projection, carried) in reported(&emulator, &main_id, &main_phone).await {
            assert_eq!(
                carried,
                Some(expected.clone()),
                "case {case:?}: expected {projection} to report Attributes {expected:?}, got \
                 {carried:?}"
            );
        }
    }
}
