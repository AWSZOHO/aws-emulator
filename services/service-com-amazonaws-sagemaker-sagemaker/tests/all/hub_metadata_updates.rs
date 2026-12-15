// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateHub`, read back through `DescribeHub`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! `Emulator` harness `inference_deployment_lifecycle` owns, so what these tests exercise
//! is what a real SDK client gets.
//!
//! The rule under test is the one every update of this service follows: a member the
//! request CARRIES replaces the stored one, a member it omits leaves the stored value
//! exactly as it was, and the reader replays what was stored. The rows differ along what
//! the rule generalises over: which of the three updatable members the request carries, the
//! size of the description (the modelled 1023-character maximum included), and the length
//! and content of the keyword list — which is REPLACED, so a shorter list really is shorter
//! afterwards.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// A `CreateHub` body carrying every member an update can later change, so each row below
/// starts from a hub that holds all three.
fn created_hub(name: &str) -> Value {
    json!({
        "HubName": name,
        "HubDescription": "the description the create stored",
        "HubDisplayName": "The Created Hub",
        // `HubSearchKeyword` is `pattern ^[^A-Z]*$`, so keywords carry no upper-case
        // letters.
        "HubSearchKeywords": ["alpha", "beta"],
    })
}

/// RULE: `UpdateHub` assigns the members the request carries to the stored hub and leaves
/// every member it does not carry exactly as it was, so `DescribeHub` reports the updated
/// hub rather than the created one.
#[tokio::test]
async fn update_hub_assigns_the_members_it_carries_and_leaves_the_rest() {
    // Rows differ along the axes the rule generalises over: which members the update
    // carries, the description's size (up to `HubDescription`'s modelled 1023-character
    // maximum), the display name's size (`HubDisplayName` is `len 0..255`) and the keyword
    // list's length — longer, shorter and empty than the stored one.
    let longest_description = "d".repeat(1023);
    let longest_display_name = "n".repeat(255);
    let rows: Vec<(&str, Value)> = vec![
        ("description-only", json!({ "HubDescription": "second" })),
        (
            "longest-description",
            json!({ "HubDescription": longest_description }),
        ),
        ("display-name-only", json!({ "HubDisplayName": "Second" })),
        (
            "longest-display-name",
            json!({ "HubDisplayName": longest_display_name }),
        ),
        (
            "keywords-longer",
            json!({ "HubSearchKeywords": ["gamma", "delta", "epsilon"] }),
        ),
        ("keywords-shorter", json!({ "HubSearchKeywords": ["gamma"] })),
        ("keywords-empty", json!({ "HubSearchKeywords": [] })),
        (
            "every-member",
            json!({
                "HubDescription": "every member replaced",
                "HubDisplayName": "Everything Replaced",
                "HubSearchKeywords": ["tabular", "regression"],
            }),
        ),
        ("no-member", json!({})),
    ];

    for (index, (case, change)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("hub{index}");
        let created = created_hub(&name);
        emulator.ok("CreateHub", &created).await;

        let mut request = change.clone();
        request["HubName"] = Value::String(name.clone());
        let updated = emulator.ok("UpdateHub", &request).await;
        assert_eq!(
            str_field(&updated, "HubArn"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:hub/{name}"),
            "case {case}: UpdateHub must answer the stored hub's ARN, got {updated:?}"
        );

        let described = emulator
            .ok("DescribeHub", &json!({ "HubName": name }))
            .await;
        // Every member the UPDATE carried is what the reader reports; every member it did
        // not carry still holds what the CREATE stored.
        for member in ["HubDescription", "HubDisplayName", "HubSearchKeywords"] {
            let expected = change.get(member).or_else(|| created.get(member));
            assert_eq!(
                described.get(member),
                expected,
                "case {case}: {member} after the update, got {described:?}"
            );
        }
        // The update changed nothing else about the hub.
        assert_eq!(
            str_field(&described, "HubName"),
            name,
            "case {case}: the update must not rename the hub, got {described:?}"
        );
    }
}

/// RULE: a second `UpdateHub` replaces what the first one left, so the stored hub is
/// whatever the LAST update said — the keyword list included, which is replaced rather than
/// merged.
#[tokio::test]
async fn successive_hub_updates_each_replace_what_the_last_one_left() {
    let emulator = Emulator::new();
    emulator.ok("CreateHub", &created_hub("serial-hub")).await;

    // Rows: a run of updates applied in order, each stating a different combination, with
    // the hub the run leaves behind asserted after every one.
    let run: Vec<(&str, Value, &str, &str, Value)> = vec![
        (
            "first",
            json!({ "HubDescription": "first update", "HubSearchKeywords": ["one", "two"] }),
            "first update",
            "The Created Hub",
            json!(["one", "two"]),
        ),
        (
            "second",
            json!({ "HubDisplayName": "Second Display" }),
            "first update",
            "Second Display",
            json!(["one", "two"]),
        ),
        (
            "third",
            json!({ "HubSearchKeywords": ["three"] }),
            "first update",
            "Second Display",
            json!(["three"]),
        ),
        (
            "fourth",
            json!({ "HubDescription": "last update", "HubSearchKeywords": [] }),
            "last update",
            "Second Display",
            json!([]),
        ),
    ];

    for (case, change, description, display_name, keywords) in run {
        let mut request = change;
        request["HubName"] = Value::String("serial-hub".to_string());
        emulator.ok("UpdateHub", &request).await;

        let described = emulator
            .ok("DescribeHub", &json!({ "HubName": "serial-hub" }))
            .await;
        assert_eq!(
            str_field(&described, "HubDescription"),
            description,
            "case {case}: HubDescription, got {described:?}"
        );
        assert_eq!(
            str_field(&described, "HubDisplayName"),
            display_name,
            "case {case}: HubDisplayName, got {described:?}"
        );
        assert_eq!(
            described.get("HubSearchKeywords"),
            Some(&keywords),
            "case {case}: HubSearchKeywords must be replaced, not merged, got {described:?}"
        );
    }
}

/// RULE: `UpdateHub` reaches the hub by either form of `HubNameOrArn`, and an update
/// naming a hub nothing is stored under is refused with the modelled `ResourceNotFound`
/// (HTTP 400) and changes nothing.
#[tokio::test]
async fn update_hub_resolves_a_name_or_an_arn_and_refuses_an_unknown_hub() {
    // Rows: each accepted reference form for a hub that exists, then the same forms for a
    // name nothing created.
    for by_arn in [false, true] {
        let emulator = Emulator::new();
        let created = emulator.ok("CreateHub", &created_hub("ref-hub")).await;
        let arn = str_field(&created, "HubArn");
        let reference = if by_arn {
            arn.clone()
        } else {
            "ref-hub".to_string()
        };

        let updated = emulator
            .ok(
                "UpdateHub",
                &json!({ "HubName": reference, "HubDescription": "reached by reference" }),
            )
            .await;
        assert_eq!(
            str_field(&updated, "HubArn"),
            arn,
            "case by-arn={by_arn}: both forms must reach the same hub, got {updated:?}"
        );
        let described = emulator
            .ok("DescribeHub", &json!({ "HubName": "ref-hub" }))
            .await;
        assert_eq!(
            str_field(&described, "HubDescription"),
            "reached by reference",
            "case by-arn={by_arn}: the update must have landed, got {described:?}"
        );

        let absent = if by_arn {
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:hub/absent")
        } else {
            "absent".to_string()
        };
        let (status, refused) = emulator
            .call(
                "UpdateHub",
                &json!({ "HubName": absent, "HubDescription": "nothing to update" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case absent/by-arn={by_arn}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case absent/by-arn={by_arn}: error code, got {refused:?}"
        );
        assert!(
            message(&refused).contains("absent"),
            "case absent/by-arn={by_arn}: the refusal must name the hub it could not find, \
             got {refused:?}"
        );

        // The hub that does exist is untouched by the refusal.
        let again = emulator
            .ok("DescribeHub", &json!({ "HubName": "ref-hub" }))
            .await;
        assert_eq!(
            again.get("HubDescription"),
            described.get("HubDescription"),
            "case absent/by-arn={by_arn}: a refused update must change nothing, got {again:?}"
        );
    }
}
