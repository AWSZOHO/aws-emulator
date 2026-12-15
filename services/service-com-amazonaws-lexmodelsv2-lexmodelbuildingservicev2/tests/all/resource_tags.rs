// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Lex Models V2 tagging slice: `ListTagsForResource`,
//! `TagResource` and `UntagResource`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the `{resourceARN}` path label, the `tagKeys` query
//! member and the error envelopes are exercised exactly as a client sees them. The harness
//! and the bot setup are the other suites', reused rather than copied.
//!
//! THE RULE UNDER TEST: the tags of a resource of this control plane are held ON that
//! resource, so a read reports what the create supplied as the edits have left it — a
//! `TagResource` adds its entries and replaces the value of a key already carried, an
//! `UntagResource` removes the keys it names and ignores a key the resource does not carry —
//! and an `AmazonResourceName` naming no bot or bot alias of this control plane is refused
//! with the modelled `ResourceNotFoundException`.
//!
//! The tables span what the rule generalises over: the KIND of resource (a bot, and the alias
//! Amazon Lex keeps for testing it, which carries the `testBotAliasTags` the bot was created
//! with), the tag set a resource starts from (none at all, one entry, several), and the EDIT
//! (adding a new key, replacing a carried one, doing both at once, removing a carried key,
//! removing a key that was never there, removing every key).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, create_bot, create_body, emulator, error_code, member};

/// The Region the suite's credential scope names, and so the Region the ARNs it builds carry
/// (`crate::bot_lifecycle::AUTHORIZATION`).
const REGION: &str = "us-east-1";

/// The ARN of a bot: `arn:aws:lex:<region>:<account>:bot/<botId>`.
fn bot_arn(bot_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot/{bot_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// The ARN of one alias of one bot:
/// `arn:aws:lex:<region>:<account>:bot-alias/<botId>/<botAliasId>`.
fn bot_alias_arn(bot_id: &str, bot_alias_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot-alias/{bot_id}/{bot_alias_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// The tagging routes' URI, `/tags/{resourceARN}`, with the ARN percent-encoded into the
/// label the way an SDK encodes an `@httpLabel` value.
fn tags_uri(resource_arn: &str) -> String {
    format!(
        "/tags/{}",
        ::percent_encoding::utf8_percent_encode(resource_arn, ::percent_encoding::NON_ALPHANUMERIC)
    )
}

/// `ListTagsForResource`: `GET /tags/{resourceARN}`.
async fn list_tags(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    call(router, "GET", &tags_uri(resource_arn), None).await
}

/// `TagResource`: `POST /tags/{resourceARN}`.
async fn tag(router: &MultiServiceRouter, resource_arn: &str, tags: &Value) -> (u16, Value) {
    call(
        router,
        "POST",
        &tags_uri(resource_arn),
        Some(json!({ "tags": tags })),
    )
    .await
}

/// `UntagResource`: `DELETE /tags/{resourceARN}?tagKeys=…`, with one `tagKeys` entry per key
/// the way an SDK writes a list bound to the query string.
async fn untag(router: &MultiServiceRouter, resource_arn: &str, keys: &[&str]) -> (u16, Value) {
    let query: Vec<String> = keys
        .iter()
        .map(|key| {
            format!(
                "tagKeys={}",
                ::percent_encoding::utf8_percent_encode(key, ::percent_encoding::NON_ALPHANUMERIC)
            )
        })
        .collect();
    let uri = format!("{}?{}", tags_uri(resource_arn), query.join("&"));
    call(router, "DELETE", &uri, None).await
}

/// The tags a read reports, as a map that compares by key whatever order the wire carried.
fn reported(body: &Value) -> BTreeMap<String, String> {
    member(body, "tags")
        .as_object()
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `pairs` as the map a read must report.
fn expected(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Read the tags of `resource_arn` and assert they are `pairs`.
async fn assert_tags(
    router: &MultiServiceRouter,
    case: &str,
    resource_arn: &str,
    pairs: &[(&str, &str)],
) {
    let (status, body) = list_tags(router, resource_arn).await;
    assert_eq!(status, 200, "case {case:?}: expected 200, got {status} {body:?}");
    let actual = reported(&body);
    assert_eq!(
        actual,
        expected(pairs),
        "case {case:?}: expected the tags {:?}, got {actual:?}",
        expected(pairs)
    );
}

#[tokio::test]
async fn the_tags_a_create_supplied_are_read_back_off_the_resource_they_were_set_on() {
    let router = emulator();

    // (case, the bot's own tags, the test alias's tags)
    let rows: [(&str, Value, Value); 4] = [
        (
            "a bot created with no tags at all",
            Value::Null,
            Value::Null,
        ),
        (
            "a bot created with one tag",
            json!({ "env": "test" }),
            Value::Null,
        ),
        (
            "a bot created with several tags",
            json!({ "env": "test", "team": "voice", "cost-centre": "4711" }),
            Value::Null,
        ),
        (
            "a bot and its test alias each created with their own tags",
            json!({ "env": "test" }),
            json!({ "env": "staging", "owner": "qa" }),
        ),
    ];

    for (index, (case, bot_tags, alias_tags)) in rows.iter().enumerate() {
        let mut extra = serde_json::Map::new();
        if !bot_tags.is_null() {
            extra.insert("botTags".to_string(), bot_tags.clone());
        }
        if !alias_tags.is_null() {
            extra.insert("testBotAliasTags".to_string(), alias_tags.clone());
        }
        let bot_id = create_bot(
            &router,
            &create_body(&format!("TagReadBot{index}"), 300, Value::Object(extra)),
        )
        .await;

        // The BOT reports the `botTags` its create supplied, and a bot created with none
        // reports an empty set rather than failing to be found.
        let on_bot: Vec<(&str, &str)> = pairs(bot_tags);
        assert_tags(&router, case, &bot_arn(&bot_id), &on_bot).await;

        // The TEST ALIAS reports the `testBotAliasTags` the same create supplied: those are
        // documented as tags of that alias, not of the bot.
        let on_alias: Vec<(&str, &str)> = pairs(alias_tags);
        assert_tags(
            &router,
            case,
            &bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID),
            &on_alias,
        )
        .await;
    }
}

/// The entries of a tag map a create supplied, as the pairs a read must report.
fn pairs(tags: &Value) -> Vec<(&str, &str)> {
    tags.as_object()
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.as_str(), value.as_str().unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn tagging_merges_and_replaces_and_untagging_removes_the_keys_it_names() {
    let router = emulator();
    let bot_id = create_bot(
        &router,
        &create_body(
            "TagEditBot",
            300,
            json!({
                "botTags": { "env": "test", "team": "voice" },
                "testBotAliasTags": { "env": "test" },
            }),
        ),
    )
    .await;
    let bot = bot_arn(&bot_id);
    let alias = bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID);

    // One edit per row, applied in order to the resource it names, and the whole tag set
    // that resource must then report.
    enum Edit {
        Add(Value),
        Remove(&'static [&'static str]),
    }
    /// One row of the table: the case, the resource the edit names, the edit itself, and the
    /// tag set that resource must report once it is applied.
    type EditRow<'a> = (&'a str, &'a str, Edit, Vec<(&'a str, &'a str)>);
    let rows: Vec<EditRow<'_>> = vec![
        (
            "adding a key the bot does not carry",
            &bot,
            Edit::Add(json!({ "owner": "qa" })),
            vec![("env", "test"), ("owner", "qa"), ("team", "voice")],
        ),
        (
            "replacing the value of a key it does carry",
            &bot,
            Edit::Add(json!({ "env": "prod" })),
            vec![("env", "prod"), ("owner", "qa"), ("team", "voice")],
        ),
        (
            "adding and replacing in one call",
            &bot,
            Edit::Add(json!({ "env": "staging", "release": "2026-01" })),
            vec![
                ("env", "staging"),
                ("owner", "qa"),
                ("release", "2026-01"),
                ("team", "voice"),
            ],
        ),
        (
            "an edit of the test alias leaves the bot's own tags alone",
            &alias,
            Edit::Add(json!({ "owner": "ops" })),
            vec![("env", "test"), ("owner", "ops")],
        ),
        (
            "removing one carried key",
            &bot,
            Edit::Remove(&["release"]),
            vec![("env", "staging"), ("owner", "qa"), ("team", "voice")],
        ),
        (
            "removing a key the resource never carried",
            &bot,
            Edit::Remove(&["nothing-here"]),
            vec![("env", "staging"), ("owner", "qa"), ("team", "voice")],
        ),
        (
            "removing several keys at once, one of them absent",
            &bot,
            Edit::Remove(&["owner", "team", "nothing-here"]),
            vec![("env", "staging")],
        ),
        (
            "removing the last key leaves an empty set",
            &bot,
            Edit::Remove(&["env"]),
            vec![],
        ),
    ];

    for (case, resource_arn, edit, carried) in &rows {
        let (status, body) = match edit {
            Edit::Add(tags) => tag(&router, resource_arn, tags).await,
            Edit::Remove(keys) => untag(&router, resource_arn, keys).await,
        };
        assert_eq!(
            status, 200,
            "case {case:?}: the edit must be served, got {status} {body:?}"
        );
        assert_tags(&router, case, resource_arn, carried).await;
    }

    // The alias keeps what its own edit left it, whatever the bot's later edits did.
    assert_tags(
        &router,
        "the alias after the bot was emptied",
        &alias,
        &[("env", "test"), ("owner", "ops")],
    )
    .await;
}

#[tokio::test]
async fn an_arn_naming_no_resource_of_this_control_plane_is_refused() {
    let router = emulator();
    let bot_id = create_bot(&router, &create_body("TagRefusalBot", 300, json!({}))).await;
    let account = ::emulator_server::emulator_account_id();

    // Every row names something this control plane does not hold: an alias id of the created
    // bot that no create minted, an alias of a bot that does not exist, a bot id nothing
    // carries, an ARN of another service, an ARN of another vendor's namespace, and a value
    // that is no ARN at all.
    let rows: Vec<(&str, String)> = vec![
        (
            "an alias of the created bot that was never created",
            bot_alias_arn(&bot_id, "NEVERMADE1"),
        ),
        (
            "an alias of a bot that was never created",
            bot_alias_arn("NOSUCHBOT1", state::TEST_BOT_ALIAS_ID),
        ),
        ("a bot that was never created", bot_arn("NOSUCHBOT1")),
        (
            "an ARN of another service",
            format!("arn:aws:s3:::a-bucket-of-{account}"),
        ),
        (
            "an ARN of this service naming no resource type it publishes",
            format!("arn:aws:lex:{REGION}:{account}:channel/CHANNEL1234"),
        ),
        ("a value that is not an ARN", "not-an-arn".to_string()),
    ];

    for (case, resource_arn) in &rows {
        for (operation, answer) in [
            ("ListTagsForResource", list_tags(&router, resource_arn).await),
            (
                "TagResource",
                tag(&router, resource_arn, &json!({ "env": "test" })).await,
            ),
            ("UntagResource", untag(&router, resource_arn, &["env"]).await),
        ] {
            let (status, body) = answer;
            assert_eq!(
                (status, error_code(&body)),
                (404, "ResourceNotFoundException"),
                "case {case:?}: {operation} must report the resource it cannot find, got \
                 {status} {body:?}"
            );
        }
    }

    // Nothing a refused call carried was recorded: the bot still reports the tags it was
    // created with.
    assert_tags(&router, "the created bot", &bot_arn(&bot_id), &[]).await;
}
