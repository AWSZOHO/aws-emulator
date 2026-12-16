// SPDX-License-Identifier: CC0-1.0

//! The Region a scope's targets are held to is the Region the SCOPE lives in, not
//! the Region the editing request is signed for.
//!
//! A scope is a per-account/Region resource: the record carries the Region its
//! create was made in, which is the Region its `scopeArn` names and the Region its
//! quota slot is counted in. So `UpdateScope` decides `resourcesToAdd` against that
//! Region whichever credential scope the call arrives under — a target naming the
//! scope's own Region is accepted from any Region, a target naming any other Region
//! (the caller's included) is the modelled `ValidationException` (400), and one
//! record can therefore never hold a pair for a Region it does not live in.
//!
//! The table below spans what the rule generalizes over: the Region the scope lives
//! in, the Region the request is signed for (another one, a third one, and the
//! scope's own as the control), and the Region the added target names (the scope's,
//! the caller's, a third).

use serde_json::{json, Value};

use crate::harness::{extra_region, targets, Answer, Emulator, ACCOUNT_ID, EXTRA_REGIONS, REGION};

/// Accounts that are NOT the emulator's own, so a row is about the target and never
/// about the scope's owner account.
const OTHER_ACCOUNTS: [&str; 4] = [
    "111111111111",
    "222222222222",
    "333333333333",
    "444444444444",
];

/// The one sentence a target naming a Region other than the scope's is refused with
/// — the same one `CreateScope` answers with (`scope_create_target_rules.rs`).
const CROSS_REGION: &str = "invalid input -> (invalid targets -> (The target region must match \
                            the service region -> (for the specified target resource)))";

/// The message an `UpdateScope` carries when `resourcesToAdd` names pairs the scope
/// already holds: the pairs as `<accountId>#<region>`, in the request's order.
fn already_in_scope_message(pairs: &[(&str, &str)]) -> String {
    let rendered: Vec<String> = pairs
        .iter()
        .map(|(account, region)| format!("{account}#{region}"))
        .collect();
    format!(
        "invalid input -> (cannot add account/region pairs=[[{}]] as they are already in scope.)",
        rendered.join(", ")
    )
}

/// Assert `answer` is the modelled 400 `ValidationException` worded `sentence`.
fn assert_validation(case: &str, answer: &Answer, sentence: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} with body {}",
        answer.status, answer.body
    );
    assert!(
        answer.is_error("ValidationException"),
        "case {case:?}: expected ValidationException, got {:?} / body {}",
        answer.error_type,
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        sentence,
        "case {case:?}: expected {sentence:?}, got {:?}",
        answer.sentence()
    );
}

/// A scope's `targets` as order-independent `<accountId>@<region>` keys.
fn target_keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|target| {
            format!(
                "{}@{}",
                target
                    .pointer("/targetIdentifier/targetId/accountId")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                target
                    .get("region")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            )
        })
        .collect();
    keys.sort();
    keys
}

/// The same keys for a row's (account, Region) pairs.
fn expected_keys(pairs: &[(&str, &str)]) -> Vec<String> {
    let mut keys: Vec<String> = pairs
        .iter()
        .map(|(account, region)| format!("{account}@{region}"))
        .collect();
    keys.sort();
    keys
}

/// One row: a scope living in `scope_region`, edited by a caller signing for
/// `signed`.
struct RegionRow {
    case: &'static str,
    scope_region: &'static str,
    signed: &'static str,
}

/// The rows, differing along the Region the record lives in and the Region the
/// editing credential scope names — including the control row where they are the
/// same Region.
fn region_rows() -> Vec<RegionRow> {
    vec![
        RegionRow {
            case: "a scope in the harness Region, edited from another Region",
            scope_region: REGION,
            signed: extra_region(0),
        },
        RegionRow {
            case: "a scope in another Region, edited from the harness Region",
            scope_region: extra_region(4),
            signed: REGION,
        },
        RegionRow {
            case: "a scope and a caller in two Regions that are neither the harness one",
            scope_region: extra_region(16),
            signed: extra_region(9),
        },
        RegionRow {
            case: "the control: the caller signs for the scope's own Region",
            scope_region: extra_region(27),
            signed: extra_region(27),
        },
    ]
}

/// A Region that is neither `scope_region` nor `signed`: the "third Region" a row
/// adds a target for.
fn third_region(scope_region: &str, signed: &str) -> &'static str {
    EXTRA_REGIONS
        .iter()
        .copied()
        .find(|region| *region != scope_region && *region != signed && *region != REGION)
        .expect("a Region the catalog holds that is neither the scope's nor the caller's")
}

/// The scope of `pairs`, created in `region`, and the `scopeId` and `scopeArn` it
/// was minted with.
async fn scope_in(emulator: &Emulator, region: &str, pairs: &[(&str, &str)]) -> (String, String) {
    let created = emulator
        .create_scope_in(region, json!({ "targets": targets(pairs) }))
        .await;
    assert_eq!(
        created.status, 200,
        "the scope in {region:?} must be created, got {} with body {}",
        created.status, created.body
    );
    (created.text("scopeId"), created.text("scopeArn"))
}

#[tokio::test]
async fn update_scope_holds_targets_to_the_scopes_own_region() {
    let [first, second, third, fourth] = OTHER_ACCOUNTS;
    for row in region_rows() {
        let RegionRow {
            case,
            scope_region,
            signed,
        } = row;
        let elsewhere = third_region(scope_region, signed);

        // The caller signs for `signed`; the scope is created in `scope_region`, so
        // the record's Region is the create's whatever the edits are signed for.
        let emulator = Emulator::new_in(signed);
        let (scope_id, scope_arn) = scope_in(&emulator, scope_region, &[(first, scope_region)]).await;
        assert_eq!(
            scope_arn,
            format!("arn:aws:networkflowmonitor:{scope_region}:{ACCOUNT_ID}:scope/{scope_id}"),
            "case {case:?}: the scope's ARN must name the Region it lives in, got {scope_arn:?}"
        );

        // A target naming the scope's OWN Region is accepted, whichever Region the
        // request is signed for.
        let accepted = emulator
            .update_scope(
                &scope_id,
                json!({ "resourcesToAdd": targets(&[(second, scope_region)]) }),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: a target in the scope's own Region must be accepted, got {} with \
             body {}",
            accepted.status, accepted.body
        );
        let held: Vec<(&str, &str)> = vec![(first, scope_region), (second, scope_region)];
        let read = emulator.get_scope(&scope_id).await;
        assert_eq!(
            target_keys(read.member("targets")),
            expected_keys(&held),
            "case {case:?}: expected the scope to hold {:?}, got {:?}",
            expected_keys(&held),
            target_keys(read.member("targets"))
        );

        // ...and a pair the scope now holds reaches the already-in-scope refusal
        // from that same credential scope, rather than the Region refusal.
        let replay = emulator
            .update_scope(
                &scope_id,
                json!({ "resourcesToAdd": targets(&[(second, scope_region)]) }),
            )
            .await;
        assert_validation(
            &format!("{case}: re-adding a pair the scope holds"),
            &replay,
            &already_in_scope_message(&[(second, scope_region)]),
        );

        // Every target naming any OTHER Region is refused — the caller's own Region
        // included, which is the whole point: the rule is the record's Region, not
        // the credential scope's.
        let mut refused: Vec<(String, Value)> = vec![
            (
                format!("a target in a third Region {elsewhere}"),
                json!({ "resourcesToAdd": targets(&[(third, elsewhere)]) }),
            ),
            // Position in the list must not matter: one entry outside the scope's
            // Region refuses the request.
            (
                format!("a target in {elsewhere} first, a valid one second"),
                json!({
                    "resourcesToAdd": targets(&[(fourth, elsewhere), (third, scope_region)])
                }),
            ),
        ];
        if signed != scope_region {
            refused.push((
                format!("a target in the caller's own Region {signed}"),
                json!({ "resourcesToAdd": targets(&[(third, signed)]) }),
            ));
            refused.push((
                format!("a valid target first, one in the caller's Region {signed} second"),
                json!({
                    "resourcesToAdd": targets(&[(third, scope_region), (fourth, signed)])
                }),
            ));
        }
        for (what, body) in refused {
            let what = format!("{case}: {what}");
            let answer = emulator.update_scope(&scope_id, body).await;
            assert_validation(&what, &answer, CROSS_REGION);
        }

        // Whatever was refused, the record still holds exactly the pairs of its own
        // Region: nothing a refusal carried was written, and no pair of another
        // Region ever entered the scope.
        let reread = emulator.get_scope(&scope_id).await;
        let keys = target_keys(reread.member("targets"));
        let own_region = format!("@{scope_region}");
        assert!(
            keys.iter().all(|key| key.ends_with(&own_region)),
            "case {case:?}: every target of the scope must name {scope_region:?}, got {keys:?}"
        );

        // A deletion of a pair the scope holds still lands from the foreign
        // credential scope, so the Region rule refuses additions and nothing else.
        let shrunk = emulator
            .update_scope(
                &scope_id,
                json!({ "resourcesToDelete": targets(&[(second, scope_region)]) }),
            )
            .await;
        assert_eq!(
            shrunk.status, 200,
            "case {case:?}: a deletion must be accepted, got {} with body {}",
            shrunk.status, shrunk.body
        );
        let after = emulator.get_scope(&scope_id).await;
        assert_eq!(
            target_keys(after.member("targets")),
            expected_keys(&[(first, scope_region)]),
            "case {case:?}: expected only the create's target left, got {:?}",
            target_keys(after.member("targets"))
        );
    }
}

#[tokio::test]
async fn two_scopes_of_one_store_are_each_held_to_their_own_region() {
    // One store, two scopes in two Regions, edited by ONE caller: each scope takes
    // only its own Region's targets, so the rule is read off the record addressed
    // and not off anything the caller or the store shares.
    let [first, second, _third, _fourth] = OTHER_ACCOUNTS;
    let here = REGION;
    let there = extra_region(0);
    let emulator = Emulator::new_in(extra_region(5));

    let (here_id, _) = scope_in(&emulator, here, &[(first, here)]).await;
    let (there_id, _) = scope_in(&emulator, there, &[(first, there)]).await;

    for (case, scope_id, own, other) in [
        ("the scope in the harness Region", &here_id, here, there),
        ("the scope in the other Region", &there_id, there, here),
    ] {
        let accepted = emulator
            .update_scope(scope_id, json!({ "resourcesToAdd": targets(&[(second, own)]) }))
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: a target in {own:?} must be accepted, got {} with body {}",
            accepted.status, accepted.body
        );
        let refused = emulator
            .update_scope(
                scope_id,
                json!({ "resourcesToAdd": targets(&[(second, other)]) }),
            )
            .await;
        assert_validation(
            &format!("{case}: a target in the other scope's Region {other}"),
            &refused,
            CROSS_REGION,
        );
        let read = emulator.get_scope(scope_id).await;
        assert_eq!(
            target_keys(read.member("targets")),
            expected_keys(&[(first, own), (second, own)]),
            "case {case:?}: expected the two targets of {own:?}, got {:?}",
            target_keys(read.member("targets"))
        );
    }
}
