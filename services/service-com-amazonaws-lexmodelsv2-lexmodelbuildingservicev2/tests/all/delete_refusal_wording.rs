// SPDX-License-Identifier: CC0-1.0

//! How this control plane WORDS the two refusals a delete or an update of a bot answers,
//! each asserted over a TABLE of inputs rather than over one recorded case:
//!
//! * a delete refused because another resource still uses the one it addresses states the
//!   service's in-use sentence — the resource the REQUEST named and the KIND of resource
//!   using it, with no identifier of a referencing resource and no remediation advice;
//! * a call that names a bot this service does not hold states the service's one not-found
//!   sentence, whichever call it is and however the identifier misses, so the sentence
//!   carries no part of the request at all.
//!
//! The rows differ along what each rule generalises over: the version number the delete
//! addresses and how many aliases serve it, and — for the not-found sentence — the operation,
//! the method and the shape of the identifier that resolves to nothing.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_aliases::{alias_uri, aliases_uri, bot_with_a_version};
use crate::bot_lifecycle::{call, create_body, create_bot, emulator, error_code, text};

/// `DeleteBotVersion`'s URI: `DELETE /bots/{botId}/botversions/{botVersion}`.
fn version_uri(bot_id: &str, bot_version: &str) -> String {
    format!("/bots/{bot_id}/botversions/{bot_version}")
}

/// Cut one more numbered version of the bot's working copy and answer the number
/// `CreateBotVersion` assigned, so no case writes a version number of its own.
async fn next_version(router: &MultiServiceRouter, bot_id: &str) -> String {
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

/// Point one newly created alias at `bot_version` and answer its minted id.
async fn alias_on(
    router: &MultiServiceRouter,
    bot_id: &str,
    alias_name: &str,
    bot_version: &str,
) -> String {
    let (status, created) = call(
        router,
        "PUT",
        &aliases_uri(bot_id),
        Some(json!({ "botAliasName": alias_name, "botVersion": bot_version })),
    )
    .await;
    assert_eq!(
        status, 202,
        "CreateBotAlias {alias_name}: expected 202, got {status} {created:?}"
    );
    text(&created, "botAliasId")
}

#[tokio::test]
async fn a_version_in_use_is_refused_with_the_services_in_use_sentence() {
    let router = emulator();
    let (bot_id, first_version) = bot_with_a_version(&router, "InUseWordingBot").await;
    let second_version = next_version(&router, &bot_id).await;

    // (case, the version the delete addresses, the aliases serving it)
    let rows: Vec<(&str, &str, Vec<&str>)> = vec![
        (
            "one alias serving the first version cut",
            first_version.as_str(),
            vec!["Prod"],
        ),
        (
            "two aliases serving a later version",
            second_version.as_str(),
            vec!["Staging", "Canary"],
        ),
    ];

    for (case, bot_version, alias_names) in rows {
        let mut alias_ids = Vec::new();
        for alias_name in &alias_names {
            alias_ids.push(alias_on(&router, &bot_id, alias_name, bot_version).await);
        }

        let (status, refused) = call(&router, "DELETE", &version_uri(&bot_id, bot_version), None).await;
        let message = text(&refused, "message");
        assert_eq!(
            (status, error_code(&refused), message.as_str()),
            (
                409,
                "ConflictException",
                state::resource_in_use(
                    state::IN_USE_BOT_VERSION_LABEL,
                    bot_version,
                    state::IN_USE_BOT_ALIAS_LABEL,
                )
                .as_str(),
            ),
            "case {case:?}: expected the in-use sentence naming only the version and the kind \
             of resource using it, got {status} {refused:?}"
        );
        // Only the version the request named is interpolated: neither the bot nor any of the
        // aliases serving it is part of the sentence, and nothing tells the caller what to do.
        assert!(
            !message.contains(&bot_id)
                && alias_ids.iter().all(|alias_id| !message.contains(alias_id))
                && !message.contains("skipResourceInUseCheck"),
            "case {case:?}: the sentence names no bot, no alias and no remediation, got \
             {message:?}"
        );

        // The refusal left the version there, and the delete that asks for the check to be
        // skipped removes it — so the wording above is the refusal of a check, not of a
        // delete this service cannot perform.
        let (status, deleted) = call(
            &router,
            "DELETE",
            &format!("{}?skipResourceInUseCheck=true", version_uri(&bot_id, bot_version)),
            None,
        )
        .await;
        assert_eq!(
            (status, text(&deleted, "botVersion")),
            (202, bot_version.to_string()),
            "case {case:?}: expected the skipped-check delete to remove the version, got \
             {status} {deleted:?}"
        );
        for alias_id in alias_ids {
            let (status, _) = call(&router, "DELETE", &alias_uri(&bot_id, &alias_id), None).await;
            assert_eq!(
                status, 202,
                "case {case:?}: the aliases of the row are cleared before the next one"
            );
        }
    }
}

#[tokio::test]
async fn a_bot_this_service_does_not_hold_is_refused_with_one_sentence() {
    let router = emulator();
    // A bot that DOES exist, so the rows refuse a lookup rather than the request itself.
    let bot_id = create_bot(&router, &create_body("NotFoundWordingHost", 300, json!({}))).await;
    let update = create_body("Renamed", 300, json!({}));

    // Ids in the shape the modelled `Id` fixes (len 10..10, `^[0-9a-zA-Z]+$`) that name no
    // record: minting draws from the upper-case alphanumerics, so each of these is well
    // formed and resolves to nothing.
    // (case, method, uri, body, the status the operation's modelled error carries)
    let rows: Vec<(&str, &str, String, Value, u16)> = vec![
        (
            "UpdateBot on a lower-case id nothing was minted under",
            "PUT",
            "/bots/nosuchid00".to_string(),
            update.clone(),
            412,
        ),
        (
            "UpdateBot on an id of digits only",
            "PUT",
            "/bots/0123456789".to_string(),
            update.clone(),
            412,
        ),
        (
            "DeleteBot on an id nothing was minted under",
            "DELETE",
            "/bots/ABCDEFGHIJ".to_string(),
            Value::Null,
            412,
        ),
        (
            "DescribeBot on an id nothing was minted under",
            "GET",
            "/bots/ABCDEFGHIJ".to_string(),
            Value::Null,
            404,
        ),
    ];

    for (case, method, uri, body, expected_status) in rows {
        let request = (!body.is_null()).then_some(body);
        let (status, refused) = call(&router, method, &uri, request).await;
        let message = text(&refused, "message");
        assert_eq!(
            (status, message.as_str()),
            (expected_status, state::RESOURCE_NOT_FOUND_MESSAGE),
            "case {case:?}: expected the service's one not-found sentence, got {status} \
             {refused:?}"
        );
        // The sentence has no variable part: no identifier of the request reaches it, and
        // neither does the word this service uses for a missing PARENT, because the bot the
        // call addresses is the resource that is missing.
        assert!(
            !message.contains("nosuchid00")
                && !message.contains("0123456789")
                && !message.contains("ABCDEFGHIJ")
                && !message.contains("parent"),
            "case {case:?}: the sentence names no identifier and no parent, got {message:?}"
        );
    }

    // The same calls ARE served for the bot that exists, so the rows above refuse the lookup.
    let (status, updated) = call(
        &router,
        "PUT",
        &format!("/bots/{bot_id}"),
        Some(create_body("NotFoundWordingHostRenamed", 300, json!({}))),
    )
    .await;
    assert_eq!(
        (status, text(&updated, "botName")),
        (202, "NotFoundWordingHostRenamed".to_string()),
        "an update naming a bot that resolves must be served, got {status} {updated:?}"
    );
}
