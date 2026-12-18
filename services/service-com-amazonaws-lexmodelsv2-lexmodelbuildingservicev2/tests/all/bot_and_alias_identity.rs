// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the identity members a bot and a bot alias report back:
//! the bot's TYPE, the version an alias POINTS AT, the history of that pointer, and the
//! description of the alias Amazon Lex creates with every bot.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * a bot is recorded under the type the write that defined it named, or the ordinary
//!   type where it named none, and every read of that bot — the create's own answer, the
//!   describe, the listing summary and the describe of a version cut from it — reports
//!   that one type;
//! * an alias points at the version the call that wrote it named and at NO version where
//!   it named none: the member is absent from the answer and from every later read, and
//!   the alias reports one history episode per version it was really pointed at — none at
//!   all until a call points it;
//! * an alias's description is reported wherever an alias is reported, in the listing
//!   summary as well as the describe, for the alias Amazon Lex creates with the bot as
//!   well as one a caller created.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_aliases::{create_alias, describe_alias, list, summaries, update_alias};
use crate::bot_lifecycle::{call, create_bot, create_body, emulator, member, text};

/// One `en_US` locale on the bot's working copy, and a numbered version cut from it: the
/// version a read of `DescribeBotVersion` reports, and the one an alias can point at.
///
/// Answers the number `CreateBotVersion` really assigned, so nothing here writes a version
/// number of its own.
async fn version_of(router: &MultiServiceRouter, bot_id: &str) -> String {
    let (status, locale) = call(
        router,
        "PUT",
        &crate::bot_locale::locales_uri(bot_id, state::DRAFT_BOT_VERSION),
        Some(crate::bot_locale::locale_body("en_US", 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "CreateBotLocale for {bot_id}: expected 202, got {status} {locale:?}"
    );
    let (status, version) = call(
        router,
        "PUT",
        &format!("/bots/{bot_id}/botversions"),
        Some(json!({
            "botVersionLocaleSpecification": {
                "en_US": { "sourceBotVersion": state::DRAFT_BOT_VERSION },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "CreateBotVersion for {bot_id}: expected 202, got {status} {version:?}"
    );
    text(&version, "botVersion")
}

/// The summary `ListBots` reports for one bot, which is where the listing's projection of
/// the stored record is asserted.
async fn bot_summary(router: &MultiServiceRouter, bot_id: &str) -> Value {
    let (status, listed) = call(router, "POST", "/bots", Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "ListBots: expected 200, got {status} {listed:?}"
    );
    member(&listed, "botSummaries")
        .as_array()
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| text(summary, "botId") == bot_id)
                .cloned()
        })
        .unwrap_or_else(|| panic!("ListBots must hold the bot {bot_id}, got {listed:?}"))
}

/// A bot carries ONE type wherever it is reported, and a create that named none recorded
/// the ordinary one.
///
/// The rows differ along what the rule generalises over: whether the create names a type
/// at all, which member of the modelled enum it names, and which other optional members
/// the bot carries beside it.
#[tokio::test]
async fn every_read_of_a_bot_reports_the_type_it_was_recorded_under() {
    // (case, the create's members beyond the required ones, the type every read must
    // report). The expected values come from the modelled `BotType` enum
    // (`smithy_query(query="shape",shape="BotType")`), which is `state::BOT_TYPES`.
    let rows: Vec<(&str, Value, &str)> = vec![
        ("a create naming no type", json!({}), state::BOT_TYPE_BOT),
        (
            "a create naming the ordinary type",
            json!({ "botType": state::BOT_TYPE_BOT }),
            state::BOT_TYPE_BOT,
        ),
        (
            "a create naming a bot network with a member",
            json!({
                "botType": state::BOT_TYPE_NETWORK,
                "botMembers": [{
                    "botMemberId": "ABCDEFGHIJ",
                    "botMemberName": "MemberOne",
                    "botMemberAliasId": state::TEST_BOT_ALIAS_ID,
                    "botMemberAliasName": state::TEST_BOT_ALIAS_NAME,
                    "botMemberVersion": state::DRAFT_BOT_VERSION,
                }],
            }),
            state::BOT_TYPE_NETWORK,
        ),
        (
            "a create naming no type beside every other optional member",
            json!({
                "description": "a bot whose type the create left out",
                "botTags": { "team": "voice" },
                "testBotAliasTags": { "env": "test" },
                "errorLogSettings": { "enabled": true },
            }),
            state::BOT_TYPE_BOT,
        ),
    ];

    for (index, (case, extra, expected)) in rows.iter().enumerate() {
        let router = emulator();
        let request = create_body(&format!("BotTypeBot{index}"), 300, extra.clone());
        let (status, created) = call(&router, "PUT", "/bots", Some(request)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected CreateBot to answer 202, got {status} {created:?}"
        );
        let bot_id = text(&created, "botId");
        assert_eq!(
            text(&created, "botType"),
            *expected,
            "case {case:?}: the create must report the type it recorded, got {created:?}"
        );

        let (status, described) = call(&router, "GET", &format!("/bots/{bot_id}"), None).await;
        assert_eq!(
            (status, text(&described, "botType")),
            (200, (*expected).to_string()),
            "case {case:?}: DescribeBot must report that same type, got {status} {described:?}"
        );

        let summary = bot_summary(&router, &bot_id).await;
        assert_eq!(
            text(&summary, "botType"),
            *expected,
            "case {case:?}: the ListBots summary must report that same type, got {summary:?}"
        );

        // A version is a snapshot of the bot, so it carries the bot's type too.
        let bot_version = version_of(&router, &bot_id).await;
        let (status, version) = call(
            &router,
            "GET",
            &format!("/bots/{bot_id}/botversions/{bot_version}"),
            None,
        )
        .await;
        assert_eq!(
            (status, text(&version, "botType")),
            (200, (*expected).to_string()),
            "case {case:?}: DescribeBotVersion must report the type the bot was recorded \
             under, got {status} {version:?}"
        );

        // An update names the type of the bot it defines; one that names none defines an
        // ordinary bot, exactly as a create that names none does.
        for (update_case, update_type, updated_expected) in [
            ("an update naming the network type", Some(state::BOT_TYPE_NETWORK), state::BOT_TYPE_NETWORK),
            ("an update naming no type", None, state::BOT_TYPE_BOT),
        ] {
            let mut update = json!({
                "botName": format!("BotTypeBot{index}"),
                "roleArn": "arn:aws:iam::123456789012:role/lex-demo",
                "dataPrivacy": { "childDirected": false },
                "idleSessionTTLInSeconds": 300,
            });
            if let Some(bot_type) = update_type {
                update
                    .as_object_mut()
                    .expect("the body is a JSON object")
                    .insert("botType".to_string(), json!(bot_type));
            }
            let (status, updated) =
                call(&router, "PUT", &format!("/bots/{bot_id}"), Some(update)).await;
            assert_eq!(
                (status, text(&updated, "botType")),
                (202, updated_expected.to_string()),
                "case {case:?} / {update_case}: the update must report the type it recorded, \
                 got {status} {updated:?}"
            );
            let (_, described) = call(&router, "GET", &format!("/bots/{bot_id}"), None).await;
            assert_eq!(
                text(&described, "botType"),
                updated_expected,
                "case {case:?} / {update_case}: a read must report the type the update \
                 recorded, got {described:?}"
            );
        }
    }
}

/// What a call assigned an alias as its version: a numbered version of the bot, or
/// nothing at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assigned {
    /// The call named the numbered version the bot really has.
    Numbered,
    /// The call left `botVersion` out.
    Nothing,
}

/// An alias serves the version a call assigned it, and nothing where no call assigned one:
/// `botVersion` is absent from every answer about such an alias, and its history holds one
/// episode per version it was really pointed at.
///
/// The rows differ along what the rule generalises over: whether the create assigns a
/// version, whether the later update assigns one, and whether the update repeats the
/// version already in force.
#[tokio::test]
async fn an_alias_reports_a_version_only_where_a_call_assigned_one() {
    let rows: Vec<(&str, Assigned, Assigned)> = vec![
        (
            "created with no version and updated with none",
            Assigned::Nothing,
            Assigned::Nothing,
        ),
        (
            "created with no version and then assigned one",
            Assigned::Nothing,
            Assigned::Numbered,
        ),
        (
            "created with a version and then taken off it",
            Assigned::Numbered,
            Assigned::Nothing,
        ),
        (
            "created with a version and updated onto the same one",
            Assigned::Numbered,
            Assigned::Numbered,
        ),
    ];

    for (index, (case, created_with, updated_with)) in rows.iter().enumerate() {
        let router = emulator();
        let bot_id = create_bot(
            &router,
            &create_body(&format!("AliasVersionBot{index}"), 300, json!({})),
        )
        .await;
        let bot_version = version_of(&router, &bot_id).await;
        let expected = |assigned: &Assigned| match assigned {
            Assigned::Numbered => Value::String(bot_version.clone()),
            Assigned::Nothing => Value::Null,
        };

        let alias_name = format!("Prod-{index}");
        let mut body = json!({
            "botAliasName": alias_name,
            "description": "the alias the stack publishes",
        });
        if *created_with == Assigned::Numbered {
            body.as_object_mut()
                .expect("the body is a JSON object")
                .insert("botVersion".to_string(), json!(bot_version));
        }
        let (status, created) = create_alias(&router, &bot_id, body).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected CreateBotAlias to answer 202, got {status} {created:?}"
        );
        let bot_alias_id = text(&created, "botAliasId");
        assert_eq!(
            member(&created, "botVersion"),
            expected(created_with),
            "case {case:?}: the create must report the version it assigned and nothing \
             where it assigned none, got {created:?}"
        );

        // Every read of the alias agrees with what the create assigned: the describe, its
        // history, and the listing's summary of the same alias.
        let (status, described) = describe_alias(&router, &bot_id, &bot_alias_id).await;
        assert_eq!(
            (status, member(&described, "botVersion")),
            (200, expected(created_with)),
            "case {case:?}: the read must report the version the create assigned, got \
             {status} {described:?}"
        );
        let events = member(&described, "botAliasHistoryEvents");
        match created_with {
            Assigned::Nothing => assert_eq!(
                events,
                Value::Null,
                "case {case:?}: an alias no call pointed at a version has no episode to \
                 report, got {described:?}"
            ),
            Assigned::Numbered => assert_eq!(
                events
                    .as_array()
                    .map(|events| events.iter().map(|event| text(event, "botVersion")).collect()),
                Some(vec![bot_version.clone()]),
                "case {case:?}: the create's pointer opened one episode on that version, \
                 got {described:?}"
            ),
        }
        let (_, listed) = list(&router, &bot_id, json!({})).await;
        let summary = summaries(&listed)
            .into_iter()
            .find(|entry| text(entry, "botAliasId") == bot_alias_id)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must hold the alias"));
        assert_eq!(
            (member(&summary, "botVersion"), text(&summary, "description")),
            (
                expected(created_with),
                "the alias the stack publishes".to_string()
            ),
            "case {case:?}: the summary must report the alias's version and description as \
             stored, got {summary:?}"
        );

        // An update assigns the version it names, and assigns none where it names none.
        let mut update = json!({ "botAliasName": alias_name });
        if *updated_with == Assigned::Numbered {
            update
                .as_object_mut()
                .expect("the body is a JSON object")
                .insert("botVersion".to_string(), json!(bot_version));
        }
        let (status, updated) = update_alias(&router, &bot_id, &bot_alias_id, update).await;
        assert_eq!(
            (status, member(&updated, "botVersion")),
            (202, expected(updated_with)),
            "case {case:?}: the update must report the version it assigned, got {status} \
             {updated:?}"
        );
        let (_, described) = describe_alias(&router, &bot_id, &bot_alias_id).await;
        assert_eq!(
            member(&described, "botVersion"),
            expected(updated_with),
            "case {case:?}: a read after the update must report what the update assigned, \
             got {described:?}"
        );
        // The history records the episodes the alias really had: one per run of calls
        // pointing it at the same version, and none at all while no call ever pointed it.
        let episodes: Vec<String> = member(&described, "botAliasHistoryEvents")
            .as_array()
            .map(|events| events.iter().map(|event| text(event, "botVersion")).collect())
            .unwrap_or_default();
        let expected_episodes: Vec<String> = match (created_with, updated_with) {
            (Assigned::Nothing, Assigned::Nothing) => Vec::new(),
            _ => vec![bot_version.clone()],
        };
        assert_eq!(
            episodes, expected_episodes,
            "case {case:?}: expected one episode per version the alias was pointed at, got \
             {described:?}"
        );
    }
}

/// An alias's description is reported wherever the alias is, including for the alias
/// Amazon Lex creates with the bot, which carries a description of its own.
///
/// The rows differ along what the rule generalises over: whether the caller's alias
/// carries a description at all, and how long it is — including the published maximum of
/// the modelled `Description` shape (len 0..2000).
#[tokio::test]
async fn every_report_of_an_alias_carries_its_description() {
    let rows: Vec<(&str, Option<String>)> = vec![
        ("an alias created with no description", None),
        (
            "an alias created with a description",
            Some("the alias the stack publishes".to_string()),
        ),
        ("an alias described by one character", Some("d".to_string())),
        (
            "an alias described at the published maximum length",
            Some("d".repeat(2_000)),
        ),
    ];

    for (index, (case, description)) in rows.iter().enumerate() {
        let router = emulator();
        let bot_id = create_bot(
            &router,
            &create_body(&format!("AliasDescriptionBot{index}"), 300, json!({})),
        )
        .await;

        let mut body = json!({ "botAliasName": format!("Prod-{index}") });
        if let Some(description) = description {
            body.as_object_mut()
                .expect("the body is a JSON object")
                .insert("description".to_string(), json!(description));
        }
        let (status, created) = create_alias(&router, &bot_id, body).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected CreateBotAlias to answer 202, got {status} {created:?}"
        );
        let bot_alias_id = text(&created, "botAliasId");

        let expected = description
            .clone()
            .map_or(Value::Null, Value::String);
        let (_, listed) = list(&router, &bot_id, json!({})).await;
        for summary in summaries(&listed) {
            let id = text(&summary, "botAliasId");
            let expected = if id == state::TEST_BOT_ALIAS_ID {
                // The alias Amazon Lex creates with the bot carries the description the
                // service gives it, which no caller supplied.
                Value::String(state::TEST_BOT_ALIAS_DESCRIPTION.to_string())
            } else {
                expected.clone()
            };
            assert_eq!(
                member(&summary, "description"),
                expected,
                "case {case:?}: the summary of alias {id} must carry its stored \
                 description, got {summary:?}"
            );
            // The summary and the describe of one alias agree: both read the same record.
            let (status, described) = describe_alias(&router, &bot_id, &id).await;
            assert_eq!(
                (status, member(&described, "description")),
                (200, expected),
                "case {case:?}: the describe of alias {id} must agree with its summary, got \
                 {status} {described:?}"
            );
        }
        assert!(
            summaries(&listed)
                .iter()
                .any(|summary| text(summary, "botAliasId") == bot_alias_id),
            "case {case:?}: the listing must hold the created alias, got {listed:?}"
        );
    }
}
