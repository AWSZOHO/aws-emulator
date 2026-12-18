// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the canonical ALIASED LEX BOT estate deploys: the bot,
//! the locale and intents inside it, the immutable VERSION cut from that locale, and the ALIAS
//! that points at the version — each created in the Amazon Lex V2 model-building plane that
//! owns it, and each published under the identity that service assigned.
//!
//! The rule under test: **a resource type's `Fn::GetAtt` surface is the set of return values
//! AWS publishes for that type, and the "does not exist in schema for" attribute error is
//! the answer only for an attribute OUTSIDE that set** — so `Fn::GetAtt` on an
//! `AWS::Lex::BotVersion`'s `BotVersion` resolves to the numeric version Amazon Lex assigned
//! when it cut the version, which is exactly what the `botVersion` of the alias beside it
//! takes, and the stack reaches `CREATE_COMPLETE`. Two crates have to agree for that to hold
//! (CloudFormation submits the template and makes the calls, the Lex V2 model-building plane
//! serves them, and IAM serves the role the bot runs as), so the suite lives here.
//!
//! The rows differ along what the rule generalises over: the template spelling (JSON with
//! long-form intrinsics, YAML with the short-form tags), how many locales the bot carries and
//! how many of them the version is cut over, whether the locales are built as they are
//! created, whether the alias carries a description and per-locale settings, and where the
//! resolved version is read — a resource PROPERTY of the alias and an `Outputs` entry.
//!
//! The second rule the suite pins is the one a client reads the deployment through: **a stack
//! that reached `CREATE_COMPLETE` reports every declared `Output` as a COMPLETE pair — an
//! `OutputKey` and the `OutputValue` its expression resolved to — and the value a `Ref` output
//! carries is the resource's own physical identity**, which for a type whose schema declares a
//! composite primary identifier is the halves of that identifier joined, each half as the
//! owning service minted it (`BotId|BotVersion` for a version, `BotAliasId|BotId` for an
//! alias). Those halves are what `DescribeBotVersion` and `DescribeBotAlias` are then addressed
//! with, so the read-backs are part of the same row.
//!
//! The third rule, over the ALIAS alone: **an `AWS::Lex::BotAlias` declaration is created by
//! that service's own `CreateBotAlias`, with every property value the declaration states
//! resolved first** — so the resource reaches `CREATE_COMPLETE` rather than failing the stack
//! however the declaration states the version the alias points at (read off the sibling version
//! resource, stated as the number that service assigns a bot's first version, or not stated at
//! all, in which case the alias points at the bot's working copy), and the alias that service
//! then resolves carries the name, the version, the description and the sentiment setting the
//! declaration stated.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, opt_element, outputs_of, physical_ids_of};

/// The region every request here is signed for, and so the region the stack and its bot
/// belong to.
const REGION: &str = "us-east-1";

/// How long the suite is willing to wait for a stack operation or a bot locale's build to
/// settle, and how often it looks again. Generous: each is a transition the owning service's
/// own clock owes, and the suite waits for the CONDITION rather than for a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// The signing name the Amazon Lex V2 model-building plane publishes (`sigv4Name: lex`).
const LEX: &str = "lex";

/// The resource types under test, spelled as the "AWS resource and property types reference"
/// spells them.
const BOT: &str = "AWS::Lex::Bot";
const BOT_VERSION: &str = "AWS::Lex::BotVersion";
const BOT_ALIAS: &str = "AWS::Lex::BotAlias";

/// The attribute of an `AWS::Lex::BotVersion` the canonical aliased-bot template reads, and
/// one that type does NOT publish — the negative control.
const VERSION_ATTRIBUTE: &str = "BotVersion";
const UNPUBLISHED_ATTRIBUTE: &str = "Status";

/// The `BotLocaleStatus` a locale an `AutoBuildBotLocales` deployment built reaches ("the bot
/// is ready for use and can be tested using any utterance"), and the one a locale that was
/// "saved but not built" rests in.
const BUILT: &str = "Built";
const NOT_BUILT: &str = "NotBuilt";

/// The working copy every locale, intent and slot is defined in, and the version a snapshot is
/// taken from: the modelled `DraftBotVersion` is `^DRAFT$`.
const DRAFT: &str = "DRAFT";

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one operation of the Lex V2 model-building plane over its restJson1 wire.
async fn lex(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(&value).expect("the request body serializes"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("models-v2-lex.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(LEX))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `DescribeStacks` answer once the stack rests in a status that is not in progress — or
/// once it is GONE, which a delete leaves it — or the last one read when the deadline passes.
async fn settled_stack(router: &MultiServiceRouter, stack_name: &str) -> (u16, String) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        let settled = status != 200
            || opt_element(&body, "StackStatus")
                .is_some_and(|stack_status| !stack_status.ends_with("_IN_PROGRESS"));
        if settled || Instant::now() >= deadline {
            return (status, body);
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Create the stack and answer its settled `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", template),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (status, body) = settled_stack(router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
    );
    body
}

/// Every reason the stack's own events carry for a resource that did not come up, which is
/// what a failed deployment has to be diagnosed from.
async fn failure_reasons(router: &MultiServiceRouter, stack_name: &str) -> Vec<String> {
    let (_, events) = cloudformation(
        router,
        "DescribeStackEvents",
        &[("StackName", stack_name)],
    )
    .await;
    elements(&events, "ResourceStatusReason")
}

/// The role a Lex bot runs as, declared in every template here so the bot's `RoleArn` is read
/// off a role the SAME stack creates — which is how the canonical template states it.
fn role_declaration() -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "lexv2.amazonaws.com" },
                    "Action": "sts:AssumeRole",
                }],
            },
        },
    })
}

/// One locale of a declared bot, carrying one intent with a sample utterance — which is what a
/// build of the locale needs to succeed — and, for the first locale, a custom slot type and a
/// slot of that type ordered by the intent's `SlotPriorities`.
fn locale_declaration(locale_id: &str, with_a_slot: bool) -> Value {
    let mut intent = json!({
        "Name": format!("Order{}", locale_id.replace('_', "")),
        "Description": "the intent the stack declares",
        "SampleUtterances": [
            { "Utterance": "I want to order a pizza" },
            { "Utterance": "order a pizza" },
        ],
    });
    let mut locale = json!({
        "LocaleId": locale_id,
        "NluConfidenceThreshold": 0.4,
        "Description": format!("the {locale_id} locale"),
    });
    if with_a_slot {
        intent["Slots"] = json!([{
            "Name": "Size",
            "SlotTypeName": "PizzaSize",
            "ValueElicitationSetting": {
                "SlotConstraint": "Required",
                "PromptSpecification": {
                    "MaxRetries": 2,
                    "MessageGroupsList": [{
                        "Message": { "PlainTextMessage": { "Value": "What size?" } },
                    }],
                },
            },
        }]);
        intent["SlotPriorities"] = json!([{ "Priority": 1, "SlotName": "Size" }]);
        locale["SlotTypes"] = json!([{
            "Name": "PizzaSize",
            "Description": "the sizes a pizza comes in",
            "SlotTypeValues": [
                { "SampleValue": { "Value": "large" } },
                { "SampleValue": { "Value": "small" } },
            ],
            "ValueSelectionSetting": { "ResolutionStrategy": "OriginalValue" },
        }]);
    }
    locale["Intents"] = json!([intent]);
    locale
}

/// What one row expects of the estate its stack declares.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The locales the bot carries, in the order the declaration states them.
    locales: Vec<&'static str>,
    /// Whether the declaration asked for every locale to be BUILT as it was created.
    auto_built: bool,
    /// The alias name the declaration states.
    alias_name: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        // The canonical aliased-bot estate: one locale, built as it is created, a version cut
        // from it, and an alias whose `BotVersion` property is an `Fn::GetAtt` of that version
        // — the wiring the whole rule is about. Every published value is read back through the
        // stack's outputs as well.
        Row {
            case: "one built locale, the alias's version read through Fn::GetAtt",
            stack_name: "lex-aliased-bot",
            template: json!({
                "Resources": {
                    "BotRole": role_declaration(),
                    "Bot": {
                        "Type": BOT,
                        "Properties": {
                            "Name": "BookTripBotWithCFN",
                            "RoleArn": { "Fn::GetAtt": ["BotRole", "Arn"] },
                            "DataPrivacy": { "ChildDirected": false },
                            "IdleSessionTTLInSeconds": 300,
                            "AutoBuildBotLocales": true,
                            "BotLocales": [locale_declaration("en_US", true)],
                            "BotTags": [{ "Key": "team", "Value": "voice" }],
                        },
                    },
                    "BookTripBotVersionWithCFN": {
                        "Type": BOT_VERSION,
                        "Properties": {
                            "BotId": { "Ref": "Bot" },
                            "BotVersionLocaleSpecification": [{
                                "LocaleId": "en_US",
                                "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT },
                            }],
                        },
                    },
                    "FirstBotAliasWithCFN": {
                        "Type": BOT_ALIAS,
                        "Properties": {
                            "BotId": { "Ref": "Bot" },
                            "BotAliasName": "FirstBotAlias",
                            "BotVersion": {
                                "Fn::GetAtt": ["BookTripBotVersionWithCFN", VERSION_ATTRIBUTE],
                            },
                        },
                    },
                },
                "Outputs": {
                    "BotRef": { "Value": { "Ref": "Bot" } },
                    "BotId": { "Value": { "Fn::GetAtt": ["Bot", "Id"] } },
                    "BotArn": { "Value": { "Fn::GetAtt": ["Bot", "Arn"] } },
                    "Version": {
                        "Value": {
                            "Fn::GetAtt": ["BookTripBotVersionWithCFN", VERSION_ATTRIBUTE],
                        },
                    },
                    "AliasId": {
                        "Value": { "Fn::GetAtt": ["FirstBotAliasWithCFN", "BotAliasId"] },
                    },
                    "AliasArn": { "Value": { "Fn::GetAtt": ["FirstBotAliasWithCFN", "Arn"] } },
                },
            })
            .to_string(),
            locales: vec!["en_US"],
            auto_built: true,
            alias_name: "FirstBotAlias",
        },
        // The YAML spelling with the short-form tags: two locales, neither built as it is
        // created, the version cut over both of them, and an alias carrying a description and
        // per-locale settings beside the version it reads the same way.
        Row {
            case: "two unbuilt locales, an alias carrying locale settings, YAML spelling",
            stack_name: "lex-two-locale-bot",
            template: format!(
                "\
Resources:
  BotRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: lexv2.amazonaws.com
            Action: sts:AssumeRole
  Bot:
    Type: {BOT}
    Properties:
      Name: TwoLocaleBotWithCFN
      RoleArn: !GetAtt BotRole.Arn
      DataPrivacy:
        ChildDirected: false
      IdleSessionTTLInSeconds: 600
      BotLocales: {locales}
  Version:
    Type: {BOT_VERSION}
    Properties:
      BotId: !Ref Bot
      Description: the version both locales were cut into
      BotVersionLocaleSpecification: {specification}
  Alias:
    Type: {BOT_ALIAS}
    Properties:
      BotId: !Ref Bot
      BotAliasName: Production
      Description: the alias the stack publishes
      BotVersion: !GetAtt Version.{VERSION_ATTRIBUTE}
      BotAliasLocaleSettings:
        - LocaleId: en_US
          BotAliasLocaleSetting:
            Enabled: true
Outputs:
  BotRef:
    Value: !Ref Bot
  BotId:
    Value: !GetAtt Bot.Id
  Version:
    Value: !GetAtt Version.{VERSION_ATTRIBUTE}
  AliasId:
    Value: !GetAtt Alias.BotAliasId
",
                locales = serde_json::to_string(&json!([
                    locale_declaration("en_US", false),
                    locale_declaration("de_DE", false),
                ]))
                .expect("the locales serialize"),
                specification = serde_json::to_string(&json!([
                    { "LocaleId": "en_US", "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT } },
                    { "LocaleId": "de_DE", "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT } },
                ]))
                .expect("the specification serializes"),
            ),
            locales: vec!["en_US", "de_DE"],
            auto_built: false,
            alias_name: "Production",
        },
    ]
}

/// One output of the settled stack, by key.
fn output(outputs: &BTreeMap<String, String>, case: &str, key: &str, body: &str) -> String {
    outputs
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// Whether `id` has the form Amazon Lex mints an `Id` in: the modelled `Id` and `BotAliasId`
/// are both `[0-9a-zA-Z]{10}`.
fn is_a_minted_lex_id(id: &str) -> bool {
    id.len() == 10 && id.chars().all(|character| character.is_ascii_alphanumeric())
}

/// Whether `version` has the form of a `NumericalBotVersion`: `^[0-9]+$`, length 1 to 5.
fn is_a_numeric_bot_version(version: &str) -> bool {
    (1..=5).contains(&version.len()) && version.chars().all(|digit| digit.is_ascii_digit())
}

/// The locale the deadline waits for, read again until its status is one a build has settled
/// on — or the generous deadline passes. Waits for the CONDITION, not for a fixed time.
async fn settled_locale(
    router: &MultiServiceRouter,
    bot_id: &str,
    locale_id: &str,
) -> (u16, Value) {
    let path = format!("/bots/{bot_id}/botversions/{DRAFT}/botlocales/{locale_id}");
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, locale) = lex(router, "GET", &path, None).await;
        let status_text = locale
            .get("botLocaleStatus")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status != 200
            || matches!(status_text.as_str(), BUILT | NOT_BUILT | "Failed")
            || Instant::now() >= deadline
        {
            return (status, locale);
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_version_amazon_lex_assigned_and_the_alias_on_it() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &row.template).await;
        assert!(
            !body.contains("does not exist in schema for"),
            "case {case:?}: expected Fn::GetAtt on a published return value to resolve, got \
             {body}"
        );
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {:?} with reasons {:?}",
            opt_element(&body, "StackStatusReason"),
            failure_reasons(&router, row.stack_name).await
        );
        let outputs = outputs_of(&body);

        // "Ref returns the bot Id": the identity Amazon Lex minted, which every bot-addressed
        // call takes — and the bot that id names is the one the template declared.
        let bot_id = output(&outputs, case, "BotId", &body);
        assert!(
            is_a_minted_lex_id(&bot_id),
            "case {case:?}: expected the published Id to have the minted \
             ^[0-9a-zA-Z]{{10}}$ form, got {bot_id:?}"
        );
        assert_eq!(
            output(&outputs, case, "BotRef", &body),
            bot_id,
            "case {case:?}: expected Ref to publish the bot id, got {body}"
        );
        let (status, bot) = lex(&router, "GET", &format!("/bots/{bot_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the model-building plane to resolve the published bot id \
             {bot_id:?}, got {status} with {bot}"
        );
        let role = bot
            .get("roleArn")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            role.contains(":role/"),
            "case {case:?}: expected the bot to run as the role the stack created, got {bot}"
        );

        // Every locale the declaration states was created inside the bot, and each carries the
        // status the declaration earned it: a BUILT locale is one whose intents and their
        // sample utterances really reached Amazon Lex, a build having nothing to build without
        // them.
        for locale_id in &row.locales {
            let (status, locale) = settled_locale(&router, &bot_id, locale_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the {locale_id} locale to exist, got {status} with \
                 {locale}"
            );
            assert_eq!(
                locale.get("botLocaleStatus").and_then(Value::as_str),
                Some(if row.auto_built { BUILT } else { NOT_BUILT }),
                "case {case:?}: expected the {locale_id} locale's status, got {locale}"
            );
        }

        // The attribute the whole rule is about: `Fn::GetAtt` on the version resource resolves
        // to the number Amazon Lex assigned, which is a `NumericalBotVersion` and is the
        // version that service holds for the bot.
        let version = output(&outputs, case, "Version", &body);
        assert!(
            is_a_numeric_bot_version(&version),
            "case {case:?}: expected the published BotVersion to be a NumericalBotVersion, got \
             {version:?}"
        );
        let (status, reported) = lex(
            &router,
            "GET",
            &format!("/bots/{bot_id}/botversions/{version}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Lex to hold the published version {version:?}, got \
             {status} with {reported}"
        );
        assert_eq!(
            reported.get("botVersion").and_then(Value::as_str),
            Some(version.as_str()),
            "case {case:?}: expected the version to report the number the stack published, got \
             {reported}"
        );

        // And the alias was created with that resolved version as its `botVersion`, which is
        // what the alias's property read off the version resource carries.
        let alias_id = output(&outputs, case, "AliasId", &body);
        assert!(
            is_a_minted_lex_id(&alias_id),
            "case {case:?}: expected a minted botAliasId, got {alias_id:?}"
        );
        let (status, alias) = lex(
            &router,
            "GET",
            &format!("/bots/{bot_id}/botaliases/{alias_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Lex to resolve the published alias {alias_id:?}, \
             got {status} with {alias}"
        );
        assert_eq!(
            (
                alias.get("botVersion").and_then(Value::as_str),
                alias.get("botAliasName").and_then(Value::as_str),
                alias.get("botId").and_then(Value::as_str),
            ),
            (
                Some(version.as_str()),
                Some(row.alias_name),
                Some(bot_id.as_str()),
            ),
            "case {case:?}: expected the alias to point at the version the stack published, got \
             {alias}"
        );
        if let Some(published) = outputs.get("AliasArn") {
            assert_eq!(
                published,
                &format!("arn:aws:lex:{REGION}:000000000000:bot-alias/{bot_id}/{alias_id}"),
                "case {case:?}: expected the alias ARN around the minted ids, got {body}"
            );
        }
    }
}

/// The same estate deployed the way `cdk deploy` deploys one — `CreateChangeSet` followed by
/// `ExecuteChangeSet` rather than `CreateStack` — resolves the version attribute identically:
/// which operation submitted the template is no part of what `Fn::GetAtt` resolves.
#[tokio::test]
async fn the_change_set_path_resolves_the_version_attribute_too() {
    let router = build_router();
    let case = "the canonical estate deployed through a change set";
    let stack_name = "lex-change-set-bot";
    let change_set = "deploy-the-lex-estate";
    let row = rows().remove(0);

    let (status, created) = cloudformation(
        &router,
        "CreateChangeSet",
        &[
            ("StackName", stack_name),
            ("ChangeSetName", change_set),
            ("ChangeSetType", "CREATE"),
            ("TemplateBody", &row.template),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateChangeSet, got {status} with {created}"
    );

    // The change set is ready once it rests in CREATE_COMPLETE, which is the status
    // `CreateChangeSet` answers `CREATE_PENDING` and settles to — the condition a client waits
    // for before executing one. A terminal FAILED ends the wait too.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let described = loop {
        let (status, body) = cloudformation(
            &router,
            "DescribeChangeSet",
            &[("StackName", stack_name), ("ChangeSetName", change_set)],
        )
        .await;
        let settled = status != 200
            || opt_element(&body, "Status").is_some_and(|change_set_status| {
                matches!(change_set_status.as_str(), "CREATE_COMPLETE" | "FAILED")
            });
        if settled || Instant::now() >= deadline {
            break body;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };
    assert_eq!(
        opt_element(&described, "Status").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the change set to be ready to execute, got {described}"
    );

    let (status, executed) = cloudformation(
        &router,
        "ExecuteChangeSet",
        &[("StackName", stack_name), ("ChangeSetName", change_set)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ExecuteChangeSet, got {status} with {executed}"
    );
    let (status, body) = settled_stack(&router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
    );
    assert!(
        !body.contains("does not exist in schema for"),
        "case {case:?}: expected Fn::GetAtt on a published return value to resolve, got {body}"
    );
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the executed change set to complete, got {:?} with reasons {:?}",
        opt_element(&body, "StackStatusReason"),
        failure_reasons(&router, stack_name).await
    );

    // And the version the stack published is the one Amazon Lex holds for the bot.
    let outputs = outputs_of(&body);
    let bot_id = output(&outputs, case, "BotId", &body);
    let version = output(&outputs, case, "Version", &body);
    assert!(
        is_a_numeric_bot_version(&version),
        "case {case:?}: expected a NumericalBotVersion, got {version:?}"
    );
    let (status, reported) = lex(
        &router,
        "GET",
        &format!("/bots/{bot_id}/botversions/{version}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon Lex to hold the published version {version:?}, got \
         {status} with {reported}"
    );
}

/// The negative control: `Fn::GetAtt` on an attribute the type genuinely does NOT publish is
/// still refused with AWS's own schema error, naming the attribute requested and the TYPE of
/// the resource whose schema has no such member — the refusal the published `BotVersion` must
/// never get.
#[tokio::test]
async fn an_attribute_the_type_does_not_publish_is_still_refused_as_a_template_error() {
    let router = build_router();
    let case = "an unpublished attribute of a bot version";
    let stack_name = "lex-unpublished-attribute";
    let template = json!({
        "Resources": {
            "BotRole": role_declaration(),
            "Bot": {
                "Type": BOT,
                "Properties": {
                    "Name": "UnpublishedAttributeBot",
                    "RoleArn": { "Fn::GetAtt": ["BotRole", "Arn"] },
                    "DataPrivacy": { "ChildDirected": false },
                    "IdleSessionTTLInSeconds": 300,
                    "BotLocales": [locale_declaration("en_US", false)],
                },
            },
            "BookTripBotVersionWithCFN": {
                "Type": BOT_VERSION,
                "Properties": {
                    "BotId": { "Ref": "Bot" },
                    "BotVersionLocaleSpecification": [{
                        "LocaleId": "en_US",
                        "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT },
                    }],
                },
            },
            "FirstBotAliasWithCFN": {
                "Type": BOT_ALIAS,
                "Properties": {
                    "BotId": { "Ref": "Bot" },
                    "BotAliasName": "FirstBotAlias",
                    "BotVersion": {
                        "Fn::GetAtt": ["BookTripBotVersionWithCFN", VERSION_ATTRIBUTE],
                    },
                    "Description": {
                        "Fn::GetAtt": ["BookTripBotVersionWithCFN", UNPUBLISHED_ATTRIBUTE],
                    },
                },
            },
        },
    })
    .to_string();

    let body = create_and_settle(&router, case, stack_name, &template).await;
    let stack_status = opt_element(&body, "StackStatus").unwrap_or_default();
    assert!(
        stack_status != "CREATE_COMPLETE",
        "case {case:?}: expected the stack to fail on an attribute the type does not publish, \
         got {body}"
    );

    // The reason the failing resource carries is AWS's own fixed text around the two names the
    // error is about: the attribute requested and the type whose schema does not declare it.
    let (status, events) = cloudformation(
        &router,
        "DescribeStackEvents",
        &[("StackName", stack_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with {events}"
    );
    let expected = format!(
        "Requested attribute {UNPUBLISHED_ATTRIBUTE} does not exist in schema for {BOT_VERSION}"
    );
    assert!(
        events.contains(&expected),
        "case {case:?}: expected the failing resource to report {expected:?}, got {events}"
    );
}

/// Deleting the stack deletes the estate it created: the alias, the version and the bot all
/// stop resolving in the owning service, which is the other half of the rule.
#[tokio::test]
async fn deleting_the_stack_deletes_the_bot_estate_it_created() {
    let router = build_router();
    let case = "a Lex estate deleted with its stack";
    let stack_name = "lex-deleted-bot";
    let row = rows().remove(0);
    let body = create_and_settle(&router, case, stack_name, &row.template).await;
    let outputs = outputs_of(&body);
    let bot_id = output(&outputs, case, "BotId", &body);
    let version = output(&outputs, case, "Version", &body);
    let alias_id = output(&outputs, case, "AliasId", &body);

    let (status, deleted) =
        cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    let (status, settled) = settled_stack(&router, stack_name).await;
    assert!(
        status != 200
            || opt_element(&settled, "StackStatus")
                .is_none_or(|stack_status| stack_status == "DELETE_COMPLETE"),
        "case {case:?}: expected the delete to complete, got {status} with {settled}"
    );

    for (path, what) in [
        (format!("/bots/{bot_id}/botaliases/{alias_id}"), "alias"),
        (format!("/bots/{bot_id}/botversions/{version}"), "version"),
        (format!("/bots/{bot_id}"), "bot"),
    ] {
        let (status, gone) = lex(&router, "GET", &path, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the {what} to be gone with its stack, got {status} with \
             {gone}"
        );
    }
}

/// The keys the `Ref` rows below declare, each of which the settled stack must report WITH a
/// value.
const REF_OUTPUT_KEYS: &[&str] = &[
    "BotId",
    "BotVersionNumber",
    "VersionRef",
    "BotAliasId",
    "AliasArn",
];

/// One row of the `Ref` table: a template reading each Lex resource's own identity, and what
/// the owning service must then report for the halves of those identities.
struct IdentityRow {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The logical ids the version and the alias are declared under, which is what their
    /// `PhysicalResourceId` is read back by.
    version_logical_id: &'static str,
    alias_logical_id: &'static str,
    /// The `Description` the version declaration states, or `None` where it states none — the
    /// value `DescribeBotVersion` must then report, or not report at all.
    version_description: Option<&'static str>,
    /// The `DetectSentiment` the alias declaration states, which `DescribeBotAlias` reports
    /// under `sentimentAnalysisSettings`.
    detect_sentiment: bool,
    alias_name: &'static str,
}

/// The rows differ along what the rule generalises over: the template spelling, the logical ids
/// the resources are declared under, whether the bot's locale is built as it is created,
/// whether the version states a description, and the value the alias's sentiment setting
/// carries.
fn identity_rows() -> Vec<IdentityRow> {
    vec![
        IdentityRow {
            case: "json, long-form intrinsics: a built locale, a described version, sentiment on",
            stack_name: "lex-ref-outputs-json",
            template: json!({
                "Resources": {
                    "BotRole": role_declaration(),
                    "Bot": {
                        "Type": BOT,
                        "Properties": {
                            "Name": "RefOutputsBotWithCFN",
                            "Description": "the bot the stack declares",
                            "RoleArn": { "Fn::GetAtt": ["BotRole", "Arn"] },
                            "DataPrivacy": { "ChildDirected": false },
                            "IdleSessionTTLInSeconds": 300,
                            "AutoBuildBotLocales": true,
                            "BotLocales": [locale_declaration("en_US", false)],
                        },
                    },
                    "BotVersion": {
                        "Type": BOT_VERSION,
                        "Properties": {
                            "BotId": { "Ref": "Bot" },
                            "Description": "the version the stack cut",
                            "BotVersionLocaleSpecification": [{
                                "LocaleId": "en_US",
                                "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT },
                            }],
                        },
                    },
                    "BotAlias": {
                        "Type": BOT_ALIAS,
                        "Properties": {
                            "BotId": { "Ref": "Bot" },
                            "BotAliasName": "live",
                            "BotVersion": { "Fn::GetAtt": ["BotVersion", VERSION_ATTRIBUTE] },
                            "SentimentAnalysisSettings": { "DetectSentiment": true },
                        },
                    },
                },
                "Outputs": {
                    "BotId": { "Value": { "Ref": "Bot" } },
                    "BotVersionNumber": {
                        "Value": { "Fn::GetAtt": ["BotVersion", VERSION_ATTRIBUTE] },
                    },
                    "VersionRef": { "Value": { "Ref": "BotVersion" } },
                    "BotAliasId": { "Value": { "Ref": "BotAlias" } },
                    "AliasArn": { "Value": { "Fn::GetAtt": ["BotAlias", "Arn"] } },
                },
            })
            .to_string(),
            version_logical_id: "BotVersion",
            alias_logical_id: "BotAlias",
            version_description: Some("the version the stack cut"),
            detect_sentiment: true,
            alias_name: "live",
        },
        IdentityRow {
            case: "yaml, short-form tags: an unbuilt locale, no version description, \
                   sentiment off",
            stack_name: "lex-ref-outputs-yaml",
            template: format!(
                "\
Resources:
  BotRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: lexv2.amazonaws.com
            Action: sts:AssumeRole
  Bot:
    Type: {BOT}
    Properties:
      Name: RefOutputsYamlBotWithCFN
      RoleArn: !GetAtt BotRole.Arn
      DataPrivacy:
        ChildDirected: false
      IdleSessionTTLInSeconds: 600
      BotLocales: {locales}
  Snapshot:
    Type: {BOT_VERSION}
    Properties:
      BotId: !Ref Bot
      BotVersionLocaleSpecification: {specification}
  Live:
    Type: {BOT_ALIAS}
    Properties:
      BotId: !Ref Bot
      BotAliasName: Staging
      BotVersion: !GetAtt Snapshot.{VERSION_ATTRIBUTE}
      SentimentAnalysisSettings:
        DetectSentiment: false
Outputs:
  BotId:
    Value: !Ref Bot
  BotVersionNumber:
    Value: !GetAtt Snapshot.{VERSION_ATTRIBUTE}
  VersionRef:
    Value: !Ref Snapshot
  BotAliasId:
    Value: !Ref Live
  AliasArn:
    Value: !GetAtt Live.Arn
",
                locales = serde_json::to_string(&json!([locale_declaration("en_US", false)]))
                    .expect("the locales serialize"),
                specification = serde_json::to_string(&json!([
                    { "LocaleId": "en_US", "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT } },
                ]))
                .expect("the specification serializes"),
            ),
            version_logical_id: "Snapshot",
            alias_logical_id: "Live",
            version_description: None,
            detect_sentiment: false,
            alias_name: "Staging",
        },
    ]
}

/// The two halves of a composite primary identifier, which is what `Ref` returns for a type
/// whose schema declares two properties as its identifier; `None` for a value that is not such
/// a pair.
fn identity_parts(identity: &str) -> Option<(String, String)> {
    let (first, second) = identity.split_once('|')?;
    (!first.is_empty() && !second.is_empty()).then(|| (first.to_string(), second.to_string()))
}

/// A stack that reached `CREATE_COMPLETE` reports every declared `Output` as a COMPLETE pair —
/// an `OutputKey` AND the `OutputValue` the expression resolved to — and the value a `Ref`
/// output carries is the resource's own physical identity: for a type whose schema declares a
/// COMPOSITE primary identifier, the halves of that identifier joined, each half the value the
/// owning service minted. So a client reads the version number and the alias id off the stack it
/// just deployed and addresses the owning service with them.
#[tokio::test]
async fn a_completed_lex_stack_publishes_every_output_with_its_resolved_value() {
    for row in identity_rows() {
        let router = build_router();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &row.template).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {:?} with reasons {:?}",
            opt_element(&body, "StackStatusReason"),
            failure_reasons(&router, row.stack_name).await
        );

        // Every output the answer names is an output it carries a VALUE for: the keys the
        // document holds and the pairs a client reads off it are the same set, so no declared
        // output is served as a key with no `OutputValue`.
        let outputs = outputs_of(&body);
        let keys = elements(&body, "OutputKey");
        assert_eq!(
            keys.len(),
            outputs.len(),
            "case {case:?}: every reported OutputKey must carry an OutputValue, got keys \
             {keys:?} against pairs {outputs:?} in {body}"
        );
        for key in REF_OUTPUT_KEYS {
            assert!(
                outputs.get(*key).is_some_and(|value| !value.is_empty()),
                "case {case:?}: output {key:?} must carry its resolved value, got {outputs:?}"
            );
        }

        let bot_id = output(&outputs, case, "BotId", &body);
        assert!(
            is_a_minted_lex_id(&bot_id),
            "case {case:?}: expected Ref on the bot to publish the minted \
             ^[0-9a-zA-Z]{{10}}$ id, got {bot_id:?}"
        );
        let version = output(&outputs, case, "BotVersionNumber", &body);
        assert!(
            is_a_numeric_bot_version(&version),
            "case {case:?}: expected the published version to be a NumericalBotVersion, got \
             {version:?}"
        );

        // `Ref` on the VERSION: the `(BotId, BotVersion)` pair its schema declares as the
        // type's primary identifier, whose second half is the number Amazon Lex assigned.
        let version_ref = output(&outputs, case, "VersionRef", &body);
        assert_eq!(
            identity_parts(&version_ref),
            Some((bot_id.clone(), version.clone())),
            "case {case:?}: expected Ref on the version to publish <botId>|<botVersion>, got \
             {version_ref:?}"
        );

        // `Ref` on the ALIAS: the `(BotAliasId, BotId)` pair ITS schema declares, whose first
        // half Amazon Lex minted as it created the alias.
        let alias_ref = output(&outputs, case, "BotAliasId", &body);
        let (alias_id, alias_bot_id) = identity_parts(&alias_ref).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected Ref on the alias to publish <botAliasId>|<botId>, got \
                 {alias_ref:?}"
            )
        });
        assert!(
            is_a_minted_lex_id(&alias_id) && alias_bot_id == bot_id,
            "case {case:?}: expected the alias identity to pair a minted botAliasId with the \
             bot {bot_id:?}, got {alias_ref:?}"
        );
        assert_eq!(
            output(&outputs, case, "AliasArn", &body),
            format!("arn:aws:lex:{REGION}:000000000000:bot-alias/{bot_id}/{alias_id}"),
            "case {case:?}: expected the alias ARN around the minted ids, got {body}"
        );

        // The identity an output publishes is the identity the stack RECORDS for the resource:
        // `Ref` and `PhysicalResourceId` are one value, not two readings.
        let (status, resources) = cloudformation(
            &router,
            "DescribeStackResources",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with \
             {resources}"
        );
        let physical = physical_ids_of(&resources);
        assert_eq!(
            (
                physical.get(row.version_logical_id).map(String::as_str),
                physical.get(row.alias_logical_id).map(String::as_str),
            ),
            (Some(version_ref.as_str()), Some(alias_ref.as_str())),
            "case {case:?}: expected the recorded identities to be the ones the outputs \
             publish, got {physical:?}"
        );

        // ...and both halves of each published identity address the owning service, which is
        // what the outputs are read FOR: the version the stack cut carries the description the
        // declaration states, and the alias carries the sentiment setting it states.
        let (status, reported) = lex(
            &router,
            "GET",
            &format!("/bots/{bot_id}/botversions/{version}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Lex to hold the published version {version:?}, got \
             {status} with {reported}"
        );
        assert_eq!(
            reported.get("description").and_then(Value::as_str),
            row.version_description,
            "case {case:?}: expected the version's declared description, got {reported}"
        );
        let (status, alias) = lex(
            &router,
            "GET",
            &format!("/bots/{bot_id}/botaliases/{alias_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Lex to resolve the published alias {alias_id:?}, \
             got {status} with {alias}"
        );
        assert_eq!(
            (
                alias.get("botAliasName").and_then(Value::as_str),
                alias.get("botVersion").and_then(Value::as_str),
                alias
                    .get("sentimentAnalysisSettings")
                    .and_then(|settings| settings.get("detectSentiment"))
                    .and_then(Value::as_bool),
            ),
            (
                Some(row.alias_name),
                Some(version.as_str()),
                Some(row.detect_sentiment),
            ),
            "case {case:?}: expected the alias the declaration states, got {alias}"
        );
    }
}

/// The `BotAliasStatus` an alias is opened in and the one it rests in once that service has
/// finished creating it: `CreateBotAlias` documents that "the alias is first put into the
/// Creating state. When the alias is ready to be used, it is put into the Available state."
const ALIAS_CREATING: &str = "Creating";
const ALIAS_AVAILABLE: &str = "Available";

/// The logical id every template of the alias table below declares its alias under, which is
/// what the recorded `PhysicalResourceId` of the alias is read back by.
const ALIAS_LOGICAL_ID: &str = "Alias";

/// One row of the ALIAS table: how the declaration states the version its alias points at and
/// what else it carries, and what the owning service must then report for the alias the stack
/// created.
struct AliasRow {
    case: &'static str,
    stack_name: &'static str,
    /// The expression the `BotVersion` property states, or `None` where the declaration states
    /// none at all — the member is optional.
    version_property: Option<Value>,
    /// Whether the declaration orders the alias after the version with `DependsOn` rather than
    /// by referring to it, which is what a template that names no value of that resource has to
    /// do.
    depends_on_version: bool,
    /// The `BotAliasName`, the `Description` and the `SentimentAnalysisSettings`
    /// `DetectSentiment` the declaration states, each `None` where it states none.
    alias_name: &'static str,
    description: Option<&'static str>,
    detect_sentiment: Option<bool>,
    /// The version the created alias must then point at, `None` where no call assigned it
    /// one — a declaration that states no version assigns none, and the member stays absent.
    points_at: Option<&'static str>,
}

/// The rows differ along what the rule generalises over: whether the version the alias points at
/// is read off the sibling version resource with `Fn::GetAtt`, stated as the number Amazon Lex
/// assigns the first version of a bot ("When you create the first version of a bot, Amazon Lex
/// sets the version number to 1") with the dependency stated as `DependsOn` instead, or not
/// stated at all — in which case the alias is created pointing at no version, since nothing
/// assigned it one — and whether the declaration carries a description and a sentiment setting
/// beside it.
fn alias_rows() -> Vec<AliasRow> {
    vec![
        AliasRow {
            case: "the version read off the sibling version resource, sentiment on",
            stack_name: "lex-alias-version-by-getatt",
            version_property: Some(json!({ "Fn::GetAtt": ["Version", VERSION_ATTRIBUTE] })),
            depends_on_version: false,
            alias_name: "live",
            description: None,
            detect_sentiment: Some(true),
            points_at: Some("1"),
        },
        AliasRow {
            case: "the first version stated as a number, ordered by DependsOn, described",
            stack_name: "lex-alias-version-by-number",
            version_property: Some(json!("1")),
            depends_on_version: true,
            alias_name: "prod_1-blue",
            description: Some("the alias the stack publishes"),
            detect_sentiment: None,
            points_at: Some("1"),
        },
        AliasRow {
            case: "no version stated: the alias points at no version, sentiment off",
            stack_name: "lex-alias-without-a-version",
            version_property: None,
            depends_on_version: false,
            alias_name: "Beta",
            description: Some("the alias on the working copy"),
            detect_sentiment: Some(false),
            points_at: None,
        },
    ]
}

/// The stack one alias row declares: the role, the bot with one locale, the version cut from
/// that locale, and the alias the row states — reading the bot by `Ref` and publishing the
/// alias's own identity and ARN.
fn alias_template(row: &AliasRow) -> String {
    let mut properties = json!({
        "BotId": { "Ref": "Bot" },
        "BotAliasName": row.alias_name,
    });
    if let Some(version) = row.version_property.clone() {
        properties["BotVersion"] = version;
    }
    if let Some(description) = row.description {
        properties["Description"] = json!(description);
    }
    if let Some(detect_sentiment) = row.detect_sentiment {
        properties["SentimentAnalysisSettings"] = json!({ "DetectSentiment": detect_sentiment });
    }
    let mut alias = json!({ "Type": BOT_ALIAS, "Properties": properties });
    if row.depends_on_version {
        alias["DependsOn"] = json!(["Version"]);
    }
    let mut template = json!({
        "Resources": {
            "BotRole": role_declaration(),
            "Bot": {
                "Type": BOT,
                "Properties": {
                    "Name": row.stack_name.replace('-', ""),
                    "RoleArn": { "Fn::GetAtt": ["BotRole", "Arn"] },
                    "DataPrivacy": { "ChildDirected": false },
                    "IdleSessionTTLInSeconds": 300,
                    "AutoBuildBotLocales": true,
                    "BotLocales": [locale_declaration("en_US", false)],
                },
            },
            "Version": {
                "Type": BOT_VERSION,
                "Properties": {
                    "BotId": { "Ref": "Bot" },
                    "BotVersionLocaleSpecification": [{
                        "LocaleId": "en_US",
                        "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT },
                    }],
                },
            },
        },
        "Outputs": {
            "BotId": { "Value": { "Ref": "Bot" } },
            "AliasRef": { "Value": { "Ref": ALIAS_LOGICAL_ID } },
            "AliasArn": { "Value": { "Fn::GetAtt": [ALIAS_LOGICAL_ID, "Arn"] } },
        },
    });
    template["Resources"][ALIAS_LOGICAL_ID] = alias;
    template.to_string()
}

/// The alias read again until that service reports it out of the status it opens an alias in —
/// or the generous deadline passes. Waits for the CONDITION, not for a fixed time.
async fn settled_alias(
    router: &MultiServiceRouter,
    bot_id: &str,
    bot_alias_id: &str,
) -> (u16, Value) {
    let path = format!("/bots/{bot_id}/botaliases/{bot_alias_id}");
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, alias) = lex(router, "GET", &path, None).await;
        let settled = status != 200
            || alias.get("botAliasStatus").and_then(Value::as_str) != Some(ALIAS_CREATING);
        if settled || Instant::now() >= deadline {
            return (status, alias);
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The alias an `AWS::Lex::BotAlias` declares is CREATED, through the Amazon Lex V2
/// model-building plane's own `CreateBotAlias`, with every property value the declaration states
/// resolved first — whichever way the declaration states the version the alias points at, and
/// whether or not it states one at all. So the resource reaches `CREATE_COMPLETE` rather than
/// failing the stack, it is published under the composite identity its schema declares
/// (`<botAliasId>|<botId>`, with the ARN around the same two ids), and the alias the stack
/// published is the alias that service resolves: carrying the name, the version, the description
/// and the sentiment setting the declaration stated, and reaching the status that service opens
/// an alias toward.
#[tokio::test]
async fn an_alias_declaration_is_created_however_its_version_is_stated() {
    for row in alias_rows() {
        let router = build_router();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &alias_template(&row)).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the declared alias to be created and the stack to complete, \
             got {:?} with reasons {:?}",
            opt_element(&body, "StackStatusReason"),
            failure_reasons(&router, row.stack_name).await
        );
        let outputs = outputs_of(&body);
        let bot_id = output(&outputs, case, "BotId", &body);

        // `Ref` on the alias: the `(BotAliasId, BotId)` pair its schema declares as its primary
        // identifier, whose first half Amazon Lex minted as it created the alias.
        let alias_ref = output(&outputs, case, "AliasRef", &body);
        let (alias_id, alias_bot_id) = identity_parts(&alias_ref).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected Ref on the alias to publish <botAliasId>|<botId>, got \
                 {alias_ref:?}"
            )
        });
        assert!(
            is_a_minted_lex_id(&alias_id) && alias_bot_id == bot_id,
            "case {case:?}: expected the alias identity to pair a minted botAliasId with the bot \
             {bot_id:?}, got {alias_ref:?}"
        );
        assert_eq!(
            output(&outputs, case, "AliasArn", &body),
            format!("arn:aws:lex:{REGION}:000000000000:bot-alias/{bot_id}/{alias_id}"),
            "case {case:?}: expected the alias ARN around the minted ids, got {body}"
        );

        // The identity the output publishes is the identity the stack RECORDS for the resource.
        let (status, resources) = cloudformation(
            &router,
            "DescribeStackResources",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with \
             {resources}"
        );
        let physical = physical_ids_of(&resources);
        assert_eq!(
            physical.get(ALIAS_LOGICAL_ID).map(String::as_str),
            Some(alias_ref.as_str()),
            "case {case:?}: expected the recorded identity to be the one the output publishes, \
             got {physical:?}"
        );

        // And the alias that identity addresses is the one the declaration described.
        let (status, alias) = settled_alias(&router, &bot_id, &alias_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Lex to resolve the published alias {alias_id:?}, got \
             {status} with {alias}"
        );
        assert_eq!(
            (
                alias.get("botAliasName").and_then(Value::as_str),
                alias.get("botVersion").and_then(Value::as_str),
                alias.get("description").and_then(Value::as_str),
                alias
                    .get("sentimentAnalysisSettings")
                    .and_then(|settings| settings.get("detectSentiment"))
                    .and_then(Value::as_bool),
                alias.get("botAliasStatus").and_then(Value::as_str),
            ),
            (
                Some(row.alias_name),
                row.points_at,
                row.description,
                row.detect_sentiment,
                Some(ALIAS_AVAILABLE),
            ),
            "case {case:?}: expected the alias the declaration states, got {alias}"
        );
    }
}

/// The resource type the rows below declare, and the attribute of it they read: the revision
/// the owning service holds the attached document at.
const RESOURCE_POLICY: &str = "AWS::Lex::ResourcePolicy";
const REVISION_ID_ATTRIBUTE: &str = "RevisionId";

/// The logical id every template below declares its policy under, which is what the recorded
/// `PhysicalResourceId` of the policy is read back by.
const POLICY_LOGICAL_ID: &str = "Policy";

/// What a policy's published identity carries after the ARN of the resource it is attached to,
/// which is the `Id` the type's schema declares as its primary identifier.
const POLICY_IDENTITY_SUFFIX: &str = "/ResourcePolicy";

/// The URI one policy call of that service is addressed on (`/policy/{resourceArn}`), with the
/// ARN percent-encoded into the non-greedy label the way an SDK encodes one.
fn policy_path(resource_arn: &str) -> String {
    format!("/policy/{}", form_encode(resource_arn))
}

/// A resource-based policy document carrying one statement per id given: the grammar an IAM
/// JSON policy follows — a `Version`, and a statement with an `Effect`, a `Principal` and an
/// `Action` — which is what Amazon Lex requires of the `policy` a request carries ("the policy
/// must follow the IAM syntax").
fn policy_document(statement_ids: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": statement_ids
            .iter()
            .map(|statement_id| json!({
                "Sid": statement_id,
                "Effect": "Allow",
                "Principal": { "Service": "lexv2.amazonaws.com" },
                "Action": ["lex:RecognizeText", "lex:RecognizeUtterance"],
            }))
            .collect::<Vec<Value>>(),
    })
}

/// The `Sid` of every statement a reported policy document carries, which is what the document
/// the stack declared is read back by.
fn statement_ids(policy: &str) -> Vec<String> {
    serde_json::from_str::<Value>(policy)
        .ok()
        .and_then(|document| {
            Some(
                document
                    .get("Statement")?
                    .as_array()?
                    .iter()
                    .filter_map(|statement| Some(statement.get("Sid")?.as_str()?.to_string()))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

/// One row of the RESOURCE POLICY table: the stack that attaches a document to one resource of
/// the Lex V2 model-building plane, and what the owning service must then report for it.
struct PolicyRow {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The statements the declared document carries, by `Sid`.
    statements: &'static [&'static str],
}

/// The rows differ along what the rule generalises over: WHICH resource of that plane the
/// document is attached to (a bot, addressed by `bot/<botId>`, and an alias of one, addressed
/// by `bot-alias/<botId>/<botAliasId>`), the template spelling (JSON with long-form intrinsics
/// and YAML with the short-form tags), and how many statements the declared document carries.
fn policy_rows() -> Vec<PolicyRow> {
    vec![
        PolicyRow {
            case: "json, long-form intrinsics: a policy on the bot, one statement",
            stack_name: "lex-bot-resource-policy",
            template: json!({
                "Resources": {
                    "BotRole": role_declaration(),
                    "Bot": {
                        "Type": BOT,
                        "Properties": {
                            "Name": "ResourcePolicyBotWithCFN",
                            "RoleArn": { "Fn::GetAtt": ["BotRole", "Arn"] },
                            "DataPrivacy": { "ChildDirected": false },
                            "IdleSessionTTLInSeconds": 300,
                            "BotLocales": [locale_declaration("en_US", false)],
                        },
                    },
                    POLICY_LOGICAL_ID: {
                        "Type": RESOURCE_POLICY,
                        "Properties": {
                            "ResourceArn": { "Fn::GetAtt": ["Bot", "Arn"] },
                            "Policy": policy_document(&["AllowRecognize"]),
                        },
                    },
                },
                "Outputs": {
                    "BotId": { "Value": { "Ref": "Bot" } },
                    "PolicyResourceArn": { "Value": { "Fn::GetAtt": ["Bot", "Arn"] } },
                    "PolicyId": { "Value": { "Ref": POLICY_LOGICAL_ID } },
                    "PolicyRevisionId": {
                        "Value": { "Fn::GetAtt": [POLICY_LOGICAL_ID, REVISION_ID_ATTRIBUTE] },
                    },
                },
            })
            .to_string(),
            statements: &["AllowRecognize"],
        },
        PolicyRow {
            case: "yaml, short-form tags: a policy on an alias of the bot, two statements",
            stack_name: "lex-alias-resource-policy",
            template: format!(
                "\
Resources:
  BotRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: lexv2.amazonaws.com
            Action: sts:AssumeRole
  Bot:
    Type: {BOT}
    Properties:
      Name: AliasResourcePolicyBotWithCFN
      RoleArn: !GetAtt BotRole.Arn
      DataPrivacy:
        ChildDirected: false
      IdleSessionTTLInSeconds: 600
      BotLocales: {locales}
  Version:
    Type: {BOT_VERSION}
    Properties:
      BotId: !Ref Bot
      BotVersionLocaleSpecification: {specification}
  Alias:
    Type: {BOT_ALIAS}
    Properties:
      BotId: !Ref Bot
      BotAliasName: policied
      BotVersion: !GetAtt Version.{VERSION_ATTRIBUTE}
  {POLICY_LOGICAL_ID}:
    Type: {RESOURCE_POLICY}
    Properties:
      ResourceArn: !GetAtt Alias.Arn
      Policy: {policy}
Outputs:
  BotId:
    Value: !Ref Bot
  PolicyResourceArn:
    Value: !GetAtt Alias.Arn
  PolicyId:
    Value: !Ref {POLICY_LOGICAL_ID}
  PolicyRevisionId:
    Value: !GetAtt {POLICY_LOGICAL_ID}.{REVISION_ID_ATTRIBUTE}
",
                locales = serde_json::to_string(&json!([locale_declaration("en_US", false)]))
                    .expect("the locales serialize"),
                specification = serde_json::to_string(&json!([
                    { "LocaleId": "en_US", "BotVersionLocaleDetails": { "SourceBotVersion": DRAFT } },
                ]))
                .expect("the specification serializes"),
                policy = serde_json::to_string(&policy_document(&[
                    "AllowRecognize",
                    "DenyDelete",
                ]))
                .expect("the policy serializes"),
            ),
            statements: &["AllowRecognize", "DenyDelete"],
        },
    ]
}

/// An `AWS::Lex::ResourcePolicy` declaration really ATTACHES its document, through the Amazon
/// Lex V2 model-building plane's own `CreateResourcePolicy`, to the bot or the alias its
/// `ResourceArn` names — so the stack publishes the identity that type's schema declares (the
/// resource's ARN followed by the type's own segment) and the REVISION that service answered,
/// every declared `Output` carries a resolved `OutputValue`, and `DescribeResourcePolicy`
/// addressed with that ARN answers the document the template declared at that revision.
/// Deleting the stack detaches it again.
#[tokio::test]
async fn a_declared_resource_policy_is_attached_in_the_owning_service() {
    for row in policy_rows() {
        let router = build_router();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &row.template).await;
        assert!(
            !body.contains("does not exist in schema for"),
            "case {case:?}: expected Fn::GetAtt on a published return value to resolve, got \
             {body}"
        );
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {:?} with reasons {:?}",
            opt_element(&body, "StackStatusReason"),
            failure_reasons(&router, row.stack_name).await
        );

        // Every output the answer names carries a VALUE: the keys the document holds and the
        // pairs a client reads off it are the same set, so no declared output is served as a
        // key with no `OutputValue`.
        let outputs = outputs_of(&body);
        let keys = elements(&body, "OutputKey");
        assert_eq!(
            keys.len(),
            outputs.len(),
            "case {case:?}: every reported OutputKey must carry an OutputValue, got keys \
             {keys:?} against pairs {outputs:?} in {body}"
        );

        // `Ref` on the policy: the `Id` its schema declares as the type's primary identifier,
        // which is the ARN of the resource the document is on with the type's own segment after
        // it — and the identity the stack RECORDS for the resource is that same one value.
        let resource_arn = output(&outputs, case, "PolicyResourceArn", &body);
        let policy_id = output(&outputs, case, "PolicyId", &body);
        assert_eq!(
            policy_id,
            format!("{resource_arn}{POLICY_IDENTITY_SUFFIX}"),
            "case {case:?}: expected Ref on the policy to publish <resourceArn>/ResourcePolicy, \
             got {policy_id:?}"
        );
        let (status, resources) = cloudformation(
            &router,
            "DescribeStackResources",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with \
             {resources}"
        );
        let physical = physical_ids_of(&resources);
        assert_eq!(
            physical.get(POLICY_LOGICAL_ID).map(String::as_str),
            Some(policy_id.as_str()),
            "case {case:?}: expected the recorded identity to be the one the output publishes, \
             got {physical:?}"
        );

        // The REVISION is that service's to assign: the type publishes the one it answered,
        // which the modelled `RevisionId` holds as at most five digits.
        let revision_id = output(&outputs, case, "PolicyRevisionId", &body);
        assert!(
            is_a_numeric_bot_version(&revision_id),
            "case {case:?}: expected the published RevisionId to be a decimal revision, got \
             {revision_id:?}"
        );

        // ...and the ARN the stack published addresses the policy in the owning service, which
        // is what the outputs are read FOR: that service answers the document the template
        // declared, at the revision the stack published.
        let (status, reported) = lex(&router, "GET", &policy_path(&resource_arn), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Lex to hold the policy on {resource_arn:?}, got \
             {status} with {reported}"
        );
        assert_eq!(
            (
                reported.get("revisionId").and_then(Value::as_str),
                reported.get("resourceArn").and_then(Value::as_str),
            ),
            (Some(revision_id.as_str()), Some(resource_arn.as_str())),
            "case {case:?}: expected the policy the stack published, got {reported}"
        );
        assert_eq!(
            statement_ids(
                reported
                    .get("policy")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            ),
            row.statements
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {case:?}: expected the statements the declaration states, got {reported}"
        );

        // Deleting the stack detaches the document again: nothing the stack attached is left
        // behind in the owning service.
        let (status, deleted) =
            cloudformation(&router, "DeleteStack", &[("StackName", row.stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleted}"
        );
        let (status, settled) = settled_stack(&router, row.stack_name).await;
        assert!(
            status != 200
                || opt_element(&settled, "StackStatus")
                    .is_none_or(|stack_status| stack_status == "DELETE_COMPLETE"),
            "case {case:?}: expected the delete to complete, got {status} with {settled}"
        );
        let (status, gone) = lex(&router, "GET", &policy_path(&resource_arn), None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the policy to be gone with its stack, got {status} with \
             {gone}"
        );
    }
}

/// A CHANGED `Policy` document reaches the policy the stack attached, through that service's own
/// `UpdateResourcePolicy` — which "replaces the existing resource policy for a bot or bot alias
/// with a new one" — rather than being reported as applied and never sent: the stack publishes
/// the NEXT revision that service minted, on the same identity, and `DescribeResourcePolicy`
/// answers the statements the new declaration states.
#[tokio::test]
async fn a_changed_policy_document_is_applied_to_the_attached_policy() {
    let router = build_router();
    let case = "the declared policy document replaced by an update";
    let row = policy_rows().remove(0);
    let stack_name = "lex-resource-policy-update";
    let body = create_and_settle(&router, case, stack_name, &row.template).await;
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {:?} with reasons {:?}",
        opt_element(&body, "StackStatusReason"),
        failure_reasons(&router, stack_name).await
    );
    let created = outputs_of(&body);
    let resource_arn = output(&created, case, "PolicyResourceArn", &body);
    let created_revision = output(&created, case, "PolicyRevisionId", &body);

    // The same template with another statement in the document, which is the one property of
    // this type an update can change on the policy that exists.
    let changed = row.template.replace(
        &serde_json::to_string(&policy_document(&["AllowRecognize"]))
            .expect("the policy serializes"),
        &serde_json::to_string(&policy_document(&["AllowRecognize", "AllowText"]))
            .expect("the policy serializes"),
    );
    assert_ne!(
        changed, row.template,
        "case {case:?}: expected the update to state a different document"
    );
    let (status, updated) = cloudformation(
        &router,
        "UpdateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", &changed),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {updated}"
    );
    let (status, body) = settled_stack(&router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
    );
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to complete, got {:?} with reasons {:?}",
        opt_element(&body, "StackStatusReason"),
        failure_reasons(&router, stack_name).await
    );

    // The document that service now holds is the one the new declaration states, at the next
    // revision it minted — and the policy is still the same resource, on the same ARN.
    let (status, reported) = lex(&router, "GET", &policy_path(&resource_arn), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon Lex to hold the policy on {resource_arn:?}, got {status} \
         with {reported}"
    );
    assert_eq!(
        statement_ids(
            reported
                .get("policy")
                .and_then(Value::as_str)
                .unwrap_or_default()
        ),
        vec!["AllowRecognize".to_string(), "AllowText".to_string()],
        "case {case:?}: expected the statements the update states, got {reported}"
    );
    let reported_revision = reported
        .get("revisionId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        reported_revision.parse::<u32>().unwrap_or_default()
            > created_revision.parse::<u32>().unwrap_or_default(),
        "case {case:?}: expected the update to mint a revision past {created_revision:?}, got \
         {reported_revision:?}"
    );
    let outputs = outputs_of(&body);
    assert_eq!(
        (
            outputs.get("PolicyRevisionId").map(String::as_str),
            outputs.get("PolicyId").cloned(),
        ),
        (
            Some(reported_revision.as_str()),
            Some(format!("{resource_arn}{POLICY_IDENTITY_SUFFIX}")),
        ),
        "case {case:?}: expected the stack to publish the revision in force, got {outputs:?}"
    );
}
