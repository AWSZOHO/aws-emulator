// SPDX-License-Identifier: CC0-1.0

//! Which actions a statement's `Action` covers, driven end to end through
//! `PutOriginEndpointPolicy` and an anonymous egress fetch.
//!
//! The rule: an `Action` entry is a pattern compared against the action a request needs
//! without regard to case, taking the same two wildcards any policy pattern takes — `*`
//! for any run of characters (including none) and `?` for exactly one, anywhere in the
//! entry — anchored at both ends. So the case a document spells an action in decides
//! nothing, and adding a wildcard to an entry can only WIDEN what it covers: it never
//! turns a grant off, and it never turns a `Deny` off either.
//!
//! Both effects are driven over the same table, because one matcher decides both: a
//! covering `Allow` authorizes the fetch and a covering `Deny` refuses it, while an entry
//! that covers nothing withholds the grant on the `Allow` side and is ruled out of the
//! request on the `Deny` side.
//!
//! The patterns are built FROM the action each method is authorized against, so every row
//! is driven against both of the egress actions rather than against one spelled-out name.
//! The client and the URL splitter are the ones `rejection_rule_and_negative_paths` owns,
//! and the egress methods, their actions and the manifest-URL reader are
//! `inverted_deny_statements`', both reached through `pub(crate)`.

use serde_json::json;

use crate::inverted_deny_statements::{manifest_url, other_action_for, METHODS};
use crate::rejection_rule_and_negative_paths::{split_url, Emulator};

/// The resources every row shares. Nothing in the rule depends on their names.
const GROUP: &str = "action-group";
const CHANNEL: &str = "action-channel";
const ENDPOINT: &str = "action-ep";

/// One row: an `Action` entry built from the action the request needs, and whether that
/// entry covers it.
struct ActionRow {
    label: &'static str,
    /// The entry to write, given the action this request is authorized against.
    pattern: fn(&str) -> String,
    covers: bool,
}

/// The namespace and the operation half of an action name (`<namespace>:<operation>`).
fn halves(action: &str) -> (&str, &str) {
    action
        .split_once(':')
        .unwrap_or_else(|| panic!("an action names its service, got {action:?}"))
}

/// The entries a policy writes an `Action` as, and whether each covers the action the
/// fetch needs: the case it is spelled in, where its wildcards sit, and how much of the
/// name it states.
const ACTION_ROWS: &[ActionRow] = &[
    ActionRow {
        label: "the action as the service spells it",
        pattern: |action| action.to_string(),
        covers: true,
    },
    ActionRow {
        label: "the same name in lower case",
        pattern: |action| action.to_lowercase(),
        covers: true,
    },
    ActionRow {
        label: "the same name in upper case",
        pattern: |action| action.to_uppercase(),
        covers: true,
    },
    ActionRow {
        label: "lower case with a trailing wildcard",
        pattern: |action| format!("{}*", action.to_lowercase()),
        covers: true,
    },
    ActionRow {
        label: "upper case with a trailing wildcard",
        pattern: |action| format!("{}*", action.to_uppercase()),
        covers: true,
    },
    ActionRow {
        label: "a wildcard after the first three characters of the operation",
        pattern: |action| {
            let (namespace, operation) = halves(action);
            format!(
                "{}:{}*",
                namespace.to_uppercase(),
                operation[..3].to_lowercase()
            )
        },
        covers: true,
    },
    ActionRow {
        label: "a leading wildcard before the tail of the operation",
        pattern: |action| {
            let (namespace, operation) = halves(action);
            format!(
                "{namespace}:*{}",
                operation[operation.len() - 6..].to_lowercase()
            )
        },
        covers: true,
    },
    ActionRow {
        label: "a `?` standing for the operation's first character",
        pattern: |action| {
            let (namespace, operation) = halves(action);
            format!("{namespace}:?{}", operation[1..].to_lowercase())
        },
        covers: true,
    },
    ActionRow {
        label: "every action of the service",
        pattern: |action| format!("{}:*", halves(action).0),
        covers: true,
    },
    ActionRow {
        label: "every action there is",
        pattern: |_action| "*".to_string(),
        covers: true,
    },
    ActionRow {
        label: "one character too many before the wildcard",
        pattern: |action| format!("{}x*", action.to_lowercase()),
        covers: false,
    },
    ActionRow {
        label: "the name one character short, with no wildcard",
        pattern: |action| {
            let folded = action.to_lowercase();
            folded[..folded.len() - 1].to_string()
        },
        covers: false,
    },
    ActionRow {
        label: "a `?` where the name has already ended",
        pattern: |action| format!("{}?", action.to_lowercase()),
        covers: false,
    },
    ActionRow {
        label: "a `?` standing for the whole operation",
        pattern: |action| format!("{}:?", halves(action).0),
        covers: false,
    },
    ActionRow {
        label: "the other egress action, in lower case with a trailing wildcard",
        pattern: |action| format!("{}*", other_action_for(action).to_lowercase()),
        covers: false,
    },
    ActionRow {
        label: "every action of another service",
        pattern: |_action| "s3:*".to_string(),
        covers: false,
    },
];

/// Create the group, the channel and the endpoint, and report the manifest URL the fetches
/// address.
async fn fixtures(emulator: &Emulator) -> String {
    let group = emulator.create_group(GROUP, json!({})).await;
    assert_eq!(
        group.status, 200,
        "the channel group must be created, got {} with body {}",
        group.status, group.body
    );
    let channel = emulator.create_channel(GROUP, CHANNEL, json!({})).await;
    assert_eq!(
        channel.status, 200,
        "the channel must be created, got {} with body {}",
        channel.status, channel.body
    );
    let created = emulator
        .create_endpoint(
            GROUP,
            CHANNEL,
            ENDPOINT,
            json!({"ContainerType": "TS", "HlsManifests": [{"ManifestName": "index"}]}),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the origin endpoint must be created, got {} with body {}",
        created.status, created.body
    );
    manifest_url(&created.json)
}

/// An `Action` entry covers the action a fetch needs however it is cased and wherever its
/// wildcards sit, on the `Allow` side and on the `Deny` side alike.
#[tokio::test]
async fn an_action_entry_covers_an_action_case_folded_and_wildcarded() {
    let emulator = Emulator::new();
    let url = fixtures(&emulator).await;
    let (host, path) = split_url(&url);
    let policy_path =
        format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint/{ENDPOINT}/policy");

    for (method, action) in METHODS {
        for row in ACTION_ROWS {
            let label = row.label;
            let pattern = (row.pattern)(action);
            // The `Allow` side: the entry is the only grant, so the fetch is authorized
            // exactly when the entry covers the action (and then reaches the empty object
            // lookup, `404`).
            let granting = json!({
                "Version": "2012-10-17",
                "Statement": [{"Effect": "Allow", "Principal": "*", "Action": pattern}],
            })
            .to_string();
            let put = emulator
                .call("POST", &policy_path, Some(json!({"Policy": granting})))
                .await;
            assert_eq!(
                put.status, 200,
                "case {label:?} / {method} / Allow: the policy must be stored, got {} \
                 with body {}",
                put.status, put.body
            );
            let expected = if row.covers { 404 } else { 403 };
            let answer = emulator.send(method, &path, None, &host, false, &[]).await;
            assert_eq!(
                answer.status, expected,
                "case {label:?} / {method} / Allow: expected HTTP {expected} for an anonymous \
                 fetch under policy {granting}, got {} with body {}",
                answer.status, answer.body
            );

            // The `Deny` side: a grant of the action to everyone stands beside the row's
            // `Deny`, so a `403` is the `Deny` covering the action and a `404` is the
            // grant standing.
            let denying = json!({
                "Version": "2012-10-17",
                "Statement": [
                    {"Effect": "Allow", "Principal": "*", "Action": action},
                    {"Effect": "Deny", "Principal": "*", "Action": pattern},
                ],
            })
            .to_string();
            let put = emulator
                .call("POST", &policy_path, Some(json!({"Policy": denying})))
                .await;
            assert_eq!(
                put.status, 200,
                "case {label:?} / {method} / Deny: the policy must be stored, got {} \
                 with body {}",
                put.status, put.body
            );
            let expected = if row.covers { 403 } else { 404 };
            let answer = emulator.send(method, &path, None, &host, false, &[]).await;
            assert_eq!(
                answer.status, expected,
                "case {label:?} / {method} / Deny: expected HTTP {expected} for an anonymous \
                 fetch under policy {denying}, got {} with body {}",
                answer.status, answer.body
            );
        }
    }
}
