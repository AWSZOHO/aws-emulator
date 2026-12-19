// SPDX-License-Identifier: CC0-1.0

//! Which SENTENCE a refused `CreatePromptRouter` reports, and which fault settles it.
//!
//! RULE under test, asserted over a SET of refused creates rather than over one request: every
//! refused create of this operation is answered 400 `ValidationException` — the class the
//! recorded answers report both a value the service cannot READ and a `promptRouterName`
//! another LIVE router of the account and region already holds in — and the SENTENCE is the
//! one the fault that was settled belongs to: a taken name reports the already-exists sentence
//! naming the name the request asked for, and a value fault reports its own requirement. The
//! value fault is settled FIRST — a request whose parameters the service cannot read never
//! reaches the router the name would collide with — so a create carrying both faults reports
//! the value requirement and never the already-exists sentence. Either way the refusal writes
//! nothing: the router holding the name reports exactly what it was created with, and no
//! refused create leaves a router behind.
//!
//! Grounding: `smithy_query(query="operation",operation="CreatePromptRouter")` declares both
//! `ValidationException` ("Input validation failed. Check your request parameters and retry
//! the request.") and `ConflictException` ("Error occurred because of a conflict while
//! performing an operation") with `@httpError 400`, and the recorded answer for a taken name
//! is the validation class rather than the conflict one; `promptRouterName` is documented "The
//! name must be unique within your Amazon Web Services account in the current region"
//! (`smithy_query(query="doc",shape="CreatePromptRouterRequest",member="promptRouterName")`),
//! which is the uniqueness a second create breaks.
//!
//! The crate's collision suite ([`crate::prompt_router_name_collision_is_a_conflict`]) holds
//! that refusal over the shape of the NAME, and [`crate::prompt_routers`] holds the value
//! refusals over the routing criteria's whole modelled range; what is held HERE is that the
//! two faults are not interchangeable — each keeps its own sentence, including when ONE create
//! carries both, which is how a collision reported in the wrong sentence slips through. The
//! rows are one per fault and one per combination, no more, because this crate's single
//! integration-test target has to stay inside the link budget.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator};

/// Foundation-model ARNs `PromptRouterTargetModel$modelArn` admits
/// (`smithy_query(query="shape",shape="PromptRouterTargetModel")`).
const MODEL_ARNS: &[&str] = &[
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-pro-v1:0",
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0",
];

/// The name the router every collision row runs into holds, in a form `PromptRouterName`
/// admits (length 1..64, pattern `^([0-9a-zA-Z][ _-]?)+$`).
const HELD: &str = "class routing router";

/// A `routingCriteria.responseQualityDifference` the service reads: a multiple of the step it
/// accepts inside the modelled `@range(0..100)`.
const READABLE_QUALITY: f64 = 5.0;

/// One the service does not: a value inside that range which is not such a multiple.
const UNREADABLE_QUALITY: f64 = 2.5;

/// Which fault a row expects the refusal to report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The request carries a value the service cannot read, so the refusal states that
    /// value's own requirement and never the already-exists sentence.
    Validation,
    /// Every value is readable and the name is one another live router holds, so the refusal
    /// states the already-exists sentence naming the name the request asked for.
    TakenName,
}

/// One refused create: the fault (or faults) it carries, and the sentence that fault belongs
/// to.
struct Row {
    /// The fault, as the assertions name it.
    case: &'static str,
    /// Whether the create asks for the name the holder already has.
    held_name: bool,
    /// The `responseQualityDifference` the create carries.
    quality_difference: f64,
    /// Whether the create carries a target model at all — `PromptRouterTargetModels`
    /// declares no `@length`, and the member documents "At least one model must be
    /// specified".
    carries_a_model: bool,
    expected: Expected,
}

/// A create body carrying only the required members.
fn create_body(name: &str, quality_difference: f64, carries_a_model: bool) -> Value {
    let models = if carries_a_model {
        json!([{ "modelArn": MODEL_ARNS[0] }])
    } else {
        json!([])
    };
    json!({
        "promptRouterName": name,
        "models": models,
        "fallbackModel": { "modelArn": MODEL_ARNS[1] },
        "routingCriteria": { "responseQualityDifference": quality_difference },
    })
}

/// The sentence Amazon Bedrock answers for a name another prompt router already holds. The
/// fixed text is `Failed to create the resource because the prompt router with name ` and
/// ` already exists.`; the one variable part is the name THE REQUEST asked for.
fn already_exists(prompt_router_name: &str) -> String {
    format!(
        "Failed to create the resource because the prompt router with name \
         {prompt_router_name} already exists."
    )
}

async fn create(emu: &Emulator, body: Value) -> crate::support::Reply {
    emu.call("POST", "/prompt-routers", Some(body)).await
}

async fn get(emu: &Emulator, arn: &str) -> crate::support::Reply {
    emu.call("GET", &format!("/prompt-routers/{}", label(arn)), None)
        .await
}

/// The ARNs `ListPromptRouters` reports for the routers this account created (`type=custom`,
/// the other member of `PromptRouterType`).
async fn custom_arns(emu: &Emulator) -> Vec<String> {
    let reply = emu.call("GET", "/prompt-routers?type=custom", None).await;
    assert_eq!(
        reply.status, 200,
        "ListPromptRouters(type=custom) must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("promptRouterSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "promptRouterSummaries must be a present array, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|summary| {
            summary
                .get("promptRouterArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn each_refused_create_states_the_sentence_its_fault_belongs_to() {
    // One row per fault the operation refuses a well-formed create for, then one per
    // combination of a value fault with the collision — the rows that say which class wins
    // when a request carries both.
    let rows = [
        Row {
            case: "a value the step does not admit",
            held_name: false,
            quality_difference: UNREADABLE_QUALITY,
            carries_a_model: true,
            expected: Expected::Validation,
        },
        Row {
            case: "no target model at all",
            held_name: false,
            quality_difference: READABLE_QUALITY,
            carries_a_model: false,
            expected: Expected::Validation,
        },
        Row {
            case: "a name another live router holds",
            held_name: true,
            quality_difference: READABLE_QUALITY,
            carries_a_model: true,
            expected: Expected::TakenName,
        },
        Row {
            case: "a held name beside a value the step does not admit",
            held_name: true,
            quality_difference: UNREADABLE_QUALITY,
            carries_a_model: true,
            expected: Expected::Validation,
        },
        Row {
            case: "a held name beside an empty model list",
            held_name: true,
            quality_difference: READABLE_QUALITY,
            carries_a_model: false,
            expected: Expected::Validation,
        },
    ];

    let emu = emulator();
    let holder = create(&emu, create_body(HELD, READABLE_QUALITY, true)).await;
    assert_eq!(
        holder.status, 200,
        "the create holding {HELD:?} must be admitted, got {} {:?}",
        holder.status, holder.body
    );
    let held_arn = holder.text("promptRouterArn");
    let before = get(&emu, &held_arn).await;
    assert_eq!(
        before.status, 200,
        "the router holding {HELD:?} must be readable, got {} {:?}",
        before.status, before.body
    );

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = if row.held_name {
            HELD.to_string()
        } else {
            format!("fresh class router {index}")
        };

        let reply = create(
            &emu,
            create_body(&name, row.quality_difference, row.carries_a_model),
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: the create must be refused, got {} {:?}",
            reply.status, reply.body
        );
        // Both faults are reported in the validation class the recorded answers carry.
        assert_eq!(
            reply.error.as_deref(),
            Some("ValidationException"),
            "case {case:?}: the refusal belongs to ValidationException, got {:?} in {:?}",
            reply.error,
            reply.body
        );

        // What tells the two faults apart is the SENTENCE: only a create whose values are all
        // readable reports the taken name, so a create carrying a value fault as well states
        // that value's requirement instead.
        let stated = reply
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let taken = already_exists(&name);
        match row.expected {
            Expected::TakenName => assert_eq!(
                stated, taken,
                "case {case:?}: expected the message {taken:?}, got {:?}",
                reply.body
            ),
            Expected::Validation => assert_ne!(
                stated, taken,
                "case {case:?}: the value fault is settled first, so the refusal must not \
                 report the taken name, got {:?}",
                reply.body
            ),
        }

        // Whichever class it was, the refusal wrote nothing: the router holding the name
        // reports exactly what it was created with, member for member.
        let after = get(&emu, &held_arn).await;
        assert_eq!(
            after.body, before.body,
            "case {case:?}: the refused create must leave the router holding {HELD:?} \
             untouched, it was {:?} and is now {:?}",
            before.body, after.body
        );
    }

    // And no refused create left a router behind: the account holds the one the admitted
    // create minted, and nothing else.
    let listed = custom_arns(&emu).await;
    assert_eq!(
        listed,
        vec![held_arn.clone()],
        "no refused create may mint a router, the listing reported {listed:?}"
    );
}
