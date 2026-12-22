// SPDX-License-Identifier: CC0-1.0

//! The sentence a lifecycle-action callback addressed by TOKEN is refused with when the hook
//! it names is not the hook holding that token.
//!
//! Both doors that take a lifecycle action's address — `CompleteLifecycleAction` and
//! `RecordLifecycleActionHeartbeat` — refuse a call naming no outstanding action with HTTP
//! 400 and the Query code `ValidationError`, and the SENTENCE is the discriminator a client
//! branches on. The rules under test, each asserted over a SET of inputs rather than one
//! recorded case:
//!
//! 1. A `LifecycleActionToken` names exactly one action of exactly one hook, so a call
//!    presenting a token the group IS still holding under a DIFFERENT hook is a call whose
//!    hook is the half of the address that matched nothing: the refusal quotes both halves —
//!    the request's own token and the request's own `LifecycleHookName`, verbatim — so an
//!    operator reading it can tell which hook rejected the token.
//! 2. The boundary of rule 1: a token the group holds no action under AT ALL — one already
//!    consumed, or one this service never minted — is refused for the token alone, with no
//!    hook clause, because the hook could not have been the half that matched nothing.
//! 3. A refused callback is inert: every hold the group carries is left exactly as it was,
//!    and the token goes on being completable under the hook that really holds it.
//!
//! The lifecycle-hold harness (groups, hooks, callbacks, the readers and the clock drivers)
//! is owned by `lifecycle_hook_execution.rs`; this suite drives those helpers rather than
//! keeping a second copy. Every wait here is a wait for the CONDITION, so a loaded or a fast
//! host changes nothing but how many looks it takes.

use smithy_server_runtime::MultiServiceRouter;

use crate::lifecycle_hook_execution::{
    complete, create_group, fixture, held_actions, poll_states, put_hook, refusal_of,
    reported_states, set_capacity, CONTINUE, IN_SERVICE, LAUNCHING, PENDING_WAIT, TERMINATING,
    TERMINATING_WAIT,
};
use crate::support::query;

/// The Query error code every semantic refusal of these two doors carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// The two operations that take a lifecycle action's address. Every row is driven through
/// both, so the two cannot disagree about which sentence a call is refused with.
const DOORS: &[&str] = &["CompleteLifecycleAction", "RecordLifecycleActionHeartbeat"];

/// The length of a `LifecycleActionToken`: `@length(min: 36, max: 36)`
/// (`smithy_query(query="operation",operation="CompleteLifecycleAction")`), which is the
/// shape a token this suite invents has to have to reach the lookup at all.
const TOKEN_LENGTH: usize = 36;

/// The whole sentence a call presenting a token under a hook that is not holding it is
/// refused with: fixed text and the two variable parts, both taken from the request.
///
/// Spelled out here rather than taken from the crate, so no row can pass on the handler's own
/// word for the sentence.
fn token_under_another_hook_sentence(token: &str, hook_name: &str) -> String {
    format!("No Lifecycle Action found with token {token} for hook {hook_name}")
}

/// The other form, for a token the group holds no outstanding action under at all: the same
/// kind of sentence with the token as its ONLY variable part.
fn token_only_sentence(token: &str) -> String {
    format!("No active Lifecycle Action found with token {token}")
}

/// Post one callback through `door`, addressed by `token` under `hook`, assert it was refused
/// with HTTP 400, and answer the `(code, message)` it was refused with.
async fn refusal_through(
    router: &MultiServiceRouter,
    case: &str,
    door: &str,
    (group, hook, token): (&str, &str, &str),
) -> (String, String) {
    let mut params: Vec<(&str, &str)> = vec![
        ("AutoScalingGroupName", group),
        ("LifecycleHookName", hook),
        ("LifecycleActionToken", token),
    ];
    if door == "CompleteLifecycleAction" {
        params.push(("LifecycleActionResult", CONTINUE));
    }
    let (status, body) = query(router, door, &params).await;
    assert_eq!(
        status, 400,
        "case {case:?} through {door}: expected HTTP 400, got {status} with {body:?}"
    );
    refusal_of(&body)
}

/// The token the hook `hook` of `group` is holding for its one held instance.
fn token_of(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    case: &str,
    group: &str,
    hook: &str,
) -> String {
    held_actions(engine, group)
        .into_iter()
        .find(|(_, holding, _)| holding == hook)
        .map(|(_, _, token)| token)
        .unwrap_or_else(|| panic!("case {case:?}: the hook {hook:?} must be holding an action"))
}

/// WHICH hook a refused call names, while the token it sends is held by another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NamedHook {
    /// A sibling hook of the SAME transition, holding its own action for the same instance.
    SiblingHook,
    /// The group's hook for the OTHER transition, holding nothing for this instance — the
    /// recorded shape of this refusal.
    OtherTransitionHook,
    /// A hook the group never carried at all.
    NeverCarried,
    /// A hook of the group whose own action this caller already consumed.
    OwnActionConsumed,
}

impl NamedHook {
    /// The name the row's request carries, given the names the group's hooks were put under.
    fn named<'a>(self, sibling: &'a str, other_transition: &'a str, consumed: &'a str) -> &'a str {
        match self {
            Self::SiblingHook => sibling,
            Self::OtherTransitionHook => other_transition,
            Self::NeverCarried => "no-such-hook",
            Self::OwnActionConsumed => consumed,
        }
    }
}

/// RULE 1 and 3: a token presented under a hook that is not holding it is refused with BOTH
/// halves of the address, and the hold is untouched.
///
/// The rows differ along what the rule generalises over: WHICH hook the call names while the
/// token belongs to another (a sibling hook of the same transition, the group's hook for the
/// other transition, a hook the group never carried, and a hook of the group whose own action
/// was already consumed) and the FORM of that hook's name, which the sentence quotes verbatim
/// (`LifecycleHookName` is `AsciiStringMaxLen255`, pattern `^[A-Za-z0-9\-_\/]+$`). Each row is
/// driven through both doors.
#[tokio::test]
async fn a_token_presented_under_another_hook_names_the_token_and_that_hook() {
    let rows: &[(&str, NamedHook)] = &[
        ("a sibling hook of the same transition", NamedHook::SiblingHook),
        ("the group's hook for the other transition", NamedHook::OtherTransitionHook),
        ("a hook the group never carried", NamedHook::NeverCarried),
        ("a hook whose own action was consumed", NamedHook::OwnActionConsumed),
    ];

    for (index, (case, under)) in rows.iter().enumerate() {
        let (router, engine, subnet) = fixture().await;
        let group = format!("asg-token-under-hook-{index}");
        // The hook whose token every row presents, and the hooks a row may name instead: a
        // sibling at the same transition, one using every character class the member's pattern
        // admits, and the group's hook for the terminating transition.
        let holder = "holder";
        let sibling = "Sibling-9_x/Y";
        let consumed = "consumed";
        let other_transition = "terminate-hook";
        create_group(&router, case, &group, &subnet, 0, &[]).await;
        for hook in [holder, sibling, consumed] {
            put_hook(&router, case, &group, hook, LAUNCHING, CONTINUE).await;
        }
        put_hook(&router, case, &group, other_transition, TERMINATING, CONTINUE).await;
        set_capacity(&router, case, &group, 1).await;
        let held = poll_states(&router, case, &group, PENDING_WAIT, 1).await;
        let instance = held
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the held instance must be reported"));
        let token = token_of(&engine, case, &group, holder);

        if *under == NamedHook::OwnActionConsumed {
            complete(&router, case, &group, consumed, &[
                ("InstanceId", instance.as_str()),
                ("LifecycleActionResult", CONTINUE),
            ])
            .await;
        }
        let named = under.named(sibling, other_transition, consumed);
        let held_before = held_actions(&engine, &group);
        assert!(
            held_before
                .iter()
                .any(|(_, hook, held_token)| hook == holder && held_token == &token),
            "case {case:?}: the holder hook must still hold the token, got {held_before:?}"
        );
        assert!(
            !held_before
                .iter()
                .any(|(_, hook, held_token)| hook == named && held_token == &token),
            "case {case:?}: the named hook {named:?} must not hold the token, got {held_before:?}"
        );

        let expected = token_under_another_hook_sentence(&token, named);
        for door in DOORS {
            let (code, message) =
                refusal_through(&router, case, door, (&group, named, &token)).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (VALIDATION_ERROR, expected.as_str()),
                "case {case:?} through {door}: expected {VALIDATION_ERROR} {expected:?}, got \
                 {code:?} {message:?}"
            );
            assert_eq!(
                held_actions(&engine, &group),
                held_before,
                "case {case:?} through {door}: a refused callback releases nothing"
            );
        }

        // RULE 3's other half: the same token is completable under the hook that really holds
        // it, so the refusals above cost the caller nothing but the correction.
        complete(&router, case, &group, holder, &[
            ("LifecycleActionToken", token.as_str()),
            ("LifecycleActionResult", CONTINUE),
        ])
        .await;
        assert!(
            !held_actions(&engine, &group)
                .iter()
                .any(|(_, _, held_token)| held_token == &token),
            "case {case:?}: the token must be consumed by its own hook, got {:?}",
            held_actions(&engine, &group)
        );
    }
}

/// HOW a token comes to name no outstanding action of the group at all — one row of rule 2
/// each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoSuchAction {
    /// A token this service never minted, in the shape the member is modelled in.
    NeverMinted,
    /// The token of an action a callback already consumed.
    Consumed,
    /// The token of an action ANOTHER group of the account is holding, presented against a
    /// group that holds no action under it.
    OfAnotherGroup,
}

/// RULE 2: a token naming no outstanding action of the group is refused for the token ALONE —
/// no hook clause — whatever hook the call names and however the action stopped being
/// outstanding.
///
/// The rows differ along how the token came to name nothing, and each is driven under a hook
/// the group carries AND one it never carried, through both doors: neither changes the answer,
/// which is what makes the hook clause of rule 1 evidence that the hook really was the half of
/// the address that matched nothing.
#[tokio::test]
async fn a_token_naming_no_outstanding_action_names_only_the_token() {
    let rows: &[(&str, NoSuchAction)] = &[
        ("a token this service never minted", NoSuchAction::NeverMinted),
        ("the token of an action a callback consumed", NoSuchAction::Consumed),
        ("the token of an action another group holds", NoSuchAction::OfAnotherGroup),
    ];

    for (index, (case, ended)) in rows.iter().enumerate() {
        let (router, engine, subnet) = fixture().await;
        let group = format!("asg-token-only-{index}");
        let holder = "holder";
        let keeper = "keeper";
        create_group(&router, case, &group, &subnet, 0, &[]).await;
        for hook in [holder, keeper] {
            put_hook(&router, case, &group, hook, LAUNCHING, CONTINUE).await;
        }
        set_capacity(&router, case, &group, 1).await;
        poll_states(&router, case, &group, PENDING_WAIT, 1).await;

        let token = match ended {
            NoSuchAction::NeverMinted => {
                let invented = "ffffffff-ffff-4fff-8fff-ffffffffffff".to_string();
                assert_eq!(
                    invented.len(),
                    TOKEN_LENGTH,
                    "case {case:?}: an invented token must be the modelled length"
                );
                invented
            }
            NoSuchAction::Consumed => {
                let token = token_of(&engine, case, &group, holder);
                complete(&router, case, &group, holder, &[
                    ("LifecycleActionToken", token.as_str()),
                    ("LifecycleActionResult", CONTINUE),
                ])
                .await;
                token
            }
            NoSuchAction::OfAnotherGroup => {
                let other = format!("{group}-other");
                create_group(&router, case, &other, &subnet, 0, &[]).await;
                put_hook(&router, case, &other, holder, LAUNCHING, CONTINUE).await;
                set_capacity(&router, case, &other, 1).await;
                poll_states(&router, case, &other, PENDING_WAIT, 1).await;
                token_of(&engine, case, &other, holder)
            }
        };

        let held_before = held_actions(&engine, &group);
        assert!(
            !held_before
                .iter()
                .any(|(_, _, held_token)| held_token == &token),
            "case {case:?}: no action may still be held under the token, got {held_before:?}"
        );

        let expected = token_only_sentence(&token);
        for named in [keeper, "no-such-hook"] {
            for door in DOORS {
                let (code, message) =
                    refusal_through(&router, case, door, (&group, named, &token)).await;
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (VALIDATION_ERROR, expected.as_str()),
                    "case {case:?} through {door} under hook {named:?}: expected \
                     {VALIDATION_ERROR} {expected:?}, got {code:?} {message:?}"
                );
                assert!(
                    !message.contains(named),
                    "case {case:?} through {door}: the refusal must not name the hook {named:?}, \
                     got {message:?}"
                );
                assert_eq!(
                    held_actions(&engine, &group),
                    held_before,
                    "case {case:?} through {door} under hook {named:?}: a refused callback \
                     releases nothing"
                );
            }
        }
        // The instance the keeper hook still holds is where it was: these refusals move
        // nothing, whichever row produced the token.
        let states = reported_states(&router, case, &group).await;
        assert_eq!(
            states,
            vec![PENDING_WAIT.to_string()],
            "case {case:?}: the instance must stay held by the keeper hook, got {states:?}"
        );
    }
}

/// RULE 1 at the OTHER transition: the form is selected by which hook holds the token and by
/// nothing else, so a termination the hooks hold is refused exactly as a launch is.
///
/// The group's member is taken out of service behind two terminating hooks; the token of one
/// is presented under the other, and under a hook the group never carried.
#[tokio::test]
async fn a_held_termination_names_the_token_and_the_hook_too() {
    let case = "a termination two hooks hold";
    let (router, engine, subnet) = fixture().await;
    let group = "asg-token-under-hook-terminating";
    let holder = "holder";
    let sibling = "sibling";
    create_group(&router, case, group, &subnet, 1, &[]).await;
    let members = poll_states(&router, case, group, IN_SERVICE, 1).await;
    let member = members
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the group's member must be reported"));
    for hook in [holder, sibling] {
        put_hook(&router, case, group, hook, TERMINATING, CONTINUE).await;
    }
    let (status, body) = query(&router, "TerminateInstanceInAutoScalingGroup", &[
        ("InstanceId", member.as_str()),
        ("ShouldDecrementDesiredCapacity", "true"),
    ])
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the termination must be accepted, got {status} with {body:?}"
    );
    poll_states(&router, case, group, TERMINATING_WAIT, 1).await;
    let token = token_of(&engine, case, group, holder);
    let held_before = held_actions(&engine, group);

    for named in [sibling, "no-such-hook"] {
        let expected = token_under_another_hook_sentence(&token, named);
        for door in DOORS {
            let (code, message) = refusal_through(&router, case, door, (group, named, &token)).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (VALIDATION_ERROR, expected.as_str()),
                "case {case:?} through {door} under hook {named:?}: expected {VALIDATION_ERROR} \
                 {expected:?}, got {code:?} {message:?}"
            );
            assert_eq!(
                held_actions(&engine, group),
                held_before,
                "case {case:?} through {door} under hook {named:?}: a refused callback releases \
                 nothing"
            );
        }
    }
}
