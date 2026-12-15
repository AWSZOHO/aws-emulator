Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 0cc7b744120f04df8b38954cf081151f2e36d428

# The "resourceArns as a SET" normalisation is implemented twice in this crate's state module

_Filed: 2026-12-15T18:11:12Z_
_Operation: CreateSubscription | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0cc7b744120f04df8b38954cf081151f2e36d428`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule that a `resourceArns` member is compared as the SET it is — each entry once, in a stable order — is written twice in `src/state`: once as `subscription_identity::distinct` (used for the `CreateSubscription` token identity) and once inline in `MutationRequest::with_resource_set` (used for the mutating operations' token identity). Both are the same sort+dedup computation, and `mutation_idempotency` even documents that it is the same rule as `subscription_identity`'s, so the two copies can drift: a change to what "the same set" means (case folding, ARN normalisation, a stable order other than lexicographic) applied to one copy silently leaves the other answering the other way, and the create-side and mutation-side replays would then disagree about which requests are retries. Collapsing them onto one helper leaves every response and both existing test suites unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state/subscription_identity.rs:130-136: "/// The resources `resources` names, each once, in a stable order." / `fn distinct(resources: &[String]) -> Vec<&str> { let mut names: Vec<&str> = resources.iter().map(String::as_str).collect(); names.sort_unstable(); names.dedup(); names }`

Copy 2 — src/state/mutation_idempotency.rs:106-115: "/// This request, with a `resourceArns`-shaped `member` as the SET of resources it names" / `pub fn with_resource_set(mut self, member: &'static str, resources: &[String]) -> Self { let mut named: Vec<String> = resources.to_vec(); named.sort_unstable(); named.dedup();`

The crate itself names them one rule — src/state/mutation_idempotency.rs:60-64: "/// A `resourceArns` member, as the SET it is: its entries each once, in a stable order. ... the same resources named another way are the same request — the rule a `CreateSubscription` replay is weighed by too ([`super::subscription_identity`])."

Tests that already cover both copies and must stay unchanged: src/state/subscription_identity.rs:261-302 `the_recorded_request_is_the_request_it_was_built_from`; src/state/mutation_idempotency.rs:299-407 `a_token_answers_only_the_request_it_was_given_to` (row "the same resources, reordered and repeated").

## Steps to Reproduce

1. Read src/state/subscription_identity.rs:130-136 — sort_unstable + dedup over the request's resourceArns.
2. Read src/state/mutation_idempotency.rs:106-115 — the same sort_unstable + dedup over the request's resourceArns.
3. Change the normalisation in one place only (for example compare ARNs ignoring ASCII case) and observe that CreateSubscription replays and AssociateResourcesToSubscription/DisassociateResourcesFromSubscription replays now disagree about which lists name the same set.
