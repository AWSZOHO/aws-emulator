// SPDX-License-Identifier: CC0-1.0

//! Which of the TWO 400 classes `CreatePromptRouter` models a refused create is answered in.
//!
//! RULE under test, asserted over a SET of refused creates rather than over one request: a
//! create carrying a value the service cannot READ is refused `ValidationException`, while a
//! create whose values are all readable but whose `promptRouterName` another LIVE router of
//! the account and region already holds is refused `ConflictException` naming the name the
//! request asked for and the id of the router holding it. The value fault is settled FIRST —
//! a request whose parameters the service cannot read never reaches the router the name would
//! collide with — so a create carrying both faults is the validation refusal, and a name
//! collision is never reported in the validation class. Either way the refusal writes
//! nothing: the router holding the name reports exactly what it was created with, and no
//! refused create leaves a router behind.
//!
//! Grounding: `smithy_query(query="operation",operation="CreatePromptRouter")` declares both
//! shapes for this operation with `@httpError 400`, documenting `ValidationException` as
//! "Input validation failed. Check your request parameters and retry the request." against
//! `ConflictException`'s "Error occurred because of a conflict while performing an
//! operation"; `promptRouterName` is documented "The name must be unique within your Amazon
//! Web Services account in the current region"
//! (`smithy_query(query="doc",shape="CreatePromptRouterRequest",member="promptRouterName")`),
//! which is the uniqueness a second create conflicts with.
//!
//! The crate's conflict suites ([`crate::prompt_router_name_conflict`] and
//! [`crate::prompt_router_name_collision_is_a_conflict`]) hold the conflict class over the
//! shape of the NAME, and [`crate::prompt_routers`] holds the validation class over the
//! routing criteria's whole modelled range; what is held HERE is that the two classes are not
//! interchangeable — each fault keeps its own class, including when ONE create carries both,
//! which is how a collision reclassified from one 400 into the other slips through. The rows
//! are one per fault and one per combination, no more, because this crate's single
//! integration-test target has to stay inside the link budget.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, job_id_of, label, Emulator};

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

/// The class a row expects, of the two this operation models with `@httpError 400`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The request carries a value the service cannot read.
    Validation,
    /// Every value is readable and the name is one another live router holds.
    Conflict,
}

/// One refused create: the fault (or faults) it carries, and the class that fault belongs to.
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
async fn each_refused_create_is_answered_in_the_class_its_fault_belongs_to() {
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
            expected: Expected::Conflict,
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
        let expected_class = match row.expected {
            Expected::Validation => "ValidationException",
            Expected::Conflict => "ConflictException",
        };
        assert_eq!(
            reply.error.as_deref(),
            Some(expected_class),
            "case {case:?}: the fault belongs to {expected_class}, got {:?} in {:?}",
            reply.error,
            reply.body
        );

        if row.expected == Expected::Conflict {
            // The sentence names the name THE REQUEST asked for and the id of the router
            // that HOLDS it, read out of that router's own ARN.
            let expected = format!(
                "A router named {name} already exists: {}.",
                job_id_of(&held_arn)
            );
            let stated = reply
                .body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                reply.body
            );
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
