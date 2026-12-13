Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: a11a2bdab31a979162a9060a86ae3fbda72bb54b

# A clientToken replay lets AssociateResourcesToSubscription admit a resourceArns list naming one resource twice, which CreateSubscription refuses

_Filed: 2026-12-13T09:01:07Z_
_Operation: AssociateResourcesToSubscription | Class: validation_

> _Note: this issue was identified against the code base at commit `a11a2bdab31a979162a9060a86ae3fbda72bb54b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE rule for the `resourceArns` member of the two operations that put resources into a subscription: a list naming one resource more than once is refused, and `CreateSubscription` and `AssociateResourcesToSubscription` cannot disagree about it.

`CreateSubscription` weighs that rule FIRST, ahead of the `clientToken` lookup, so a duplicate list is refused 400 `ValidationException` ("Cannot use the same resource more than once for the subscription.") whether or not the call carries a replayed token.

`AssociateResourcesToSubscription` weighs the `clientToken` replay FIRST and the member rules only afterwards, and the request identity it compares the token against sorts and DEDUPLICATES the resource set. So `[A, B, B]` compares equal to the `[A, B]` the remembered call named: the replay arm returns the first call's answer with HTTP 200 and the duplicate gate three statements below it is never reached. The same ordering means no member-shape rule of this operation (the at-most-once rule, the entry-form rule) is ever weighed on a call whose token the store already answers for — the two operations that the crate says "gate their resourceArns through [one module], so neither can admit a list the other refuses" now differ exactly there.

The effect is a 200 reporting the subscription for an input the crate's own rule, and its own integration suite, say is a 400.

## Evidence

The rule, stated once for both operations — `src/state/requested_resources.rs:21-22` and `:30-33`:
```
//! 1. the SET is weighed first, ahead of every other member — a list naming one resource
//!    twice is refused whatever plan it asks for ([`duplicate_refusal`]);
...
//! rule it broke, and this module is the one place either is reached: the operations that
//! take resources to INCLUDE in a subscription — `CreateSubscription` and
//! `AssociateResourcesToSubscription` — gate their `resourceArns` through it, so neither can
//! admit a list the other refuses.
```
and the sentence it refuses with, `src/state/requested_resources.rs:59-64`:
```
pub fn resource_named_more_than_once() -> ValidationException {
    ValidationException {
        message: "Cannot use the same resource more than once for the subscription.".to_string(),
```

Side A — `CreateSubscription` weighs it before the token, `src/ops/create_subscription.rs:199-204`:
```
        // A request names a SET of resources, so no resource may be named more than once:
        // the first thing weighed, ahead of every other member, out of the request alone
        // ([`crate::state::requested_resources`]).
        if let Some(refusal) = crate::state::duplicate_resource_refusal(&resource_arns) {
            return Err(CreateSubscriptionErrorModeled::ValidationException(refusal).into());
        }
```
(its `clientToken` lookup is later, at `src/ops/create_subscription.rs:292-302`).

Side B — `AssociateResourcesToSubscription` weighs the token first, `src/ops/associate_resources_to_subscription.rs:226-228`:
```
            if let Some(answer) = replayed(&store, client_token.as_deref(), &requested) {
                return answer;
            }
```
and only then the member rules, `src/ops/associate_resources_to_subscription.rs:242-249`:
```
            if let Some(refusal) = crate::state::duplicate_resource_refusal(&resource_arns)
                .or_else(|| crate::state::malformed_resource_refusal(&resource_arns))
```

Why the duplicate list reaches the replay arm as "the same request" — `src/state/mutation_idempotency.rs:108-115`:
```
    pub fn with_resource_set(mut self, member: &'static str, resources: &[String]) -> Self {
        let mut named: Vec<String> = resources.to_vec();
        named.sort_unstable();
        named.dedup();
```
with its own doc at `src/state/mutation_idempotency.rs:60-64`: "a `resourceArns` member, as the SET it is: its entries each once, in a stable order … so the same resources named another way are the same request".

Test coverage: `tests/all/requested_resource_set_refusals.rs:11-12` and `:31-32` pin the rule and state that it covers this operation — "a list naming one resource more than once does not say which set was meant, and is refused with the fixed at-most-once sentence" … "and the operations, because the same member on `AssociateResourcesToSubscription` is held to the same rules" — but every row sends the list WITHOUT a `clientToken`, so the replay path is untested; `tests/all/client_token_handles_a_retried_change.rs` contains no row naming a resource twice (grep for `duplicate|twice|repeat` finds nothing).

## Steps to Reproduce

1. CreateSubscription with planFamily=CloudFront, planTier=PREMIUM and resourceArns naming one distribution and one web ACL; note the returned arn and ETag.
2. AssociateResourcesToSubscription with that arn, If-Match = that ETag, clientToken="t-1" and resourceArns=["arn:aws:route53:::hostedzone/Z1EXAMPLE1EXAMPLE"]; it answers 200 and the token is remembered.
3. Repeat the identical call with clientToken="t-1" but resourceArns=["arn:aws:route53:::hostedzone/Z1EXAMPLE1EXAMPLE", "arn:aws:route53:::hostedzone/Z1EXAMPLE1EXAMPLE"] — the same resource named twice.
4. Observe HTTP 200 with the subscription body, instead of the 400 ValidationException "Cannot use the same resource more than once for the subscription." that the same duplicate list earns without the token.
5. For the contrast, send CreateSubscription twice with one clientToken, the second time with one resourceArns entry repeated: the duplicate refusal is still returned, because that handler weighs the set before the token.
