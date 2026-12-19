Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96

# The crate's "every refusal records nothing" rule is contradicted by ActivateEmailContact, which does persist a change on a refused call

_Filed: 2026-12-18T08:31:01Z_
_Operation: ActivateEmailContact | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule about what a REFUSED call leaves behind, and states it in two mutually exclusive forms.

`tests/all/recorded_instants_are_monotonic.rs` carries a module whose NAME and whose doc generalise the rule to every refusal of the service — `mod every_refusal_records_nothing`, documented as "The same rule over EVERY refusal this service answers ... a call this service refuses persists no change ... the record set, the generator ... and the instant timeline ... are all exactly as the refusal found them". The assertion behind that claim compares the WHOLE store's `Debug` rendering before and after a burst of refusals (`store_debug`), and the record set it renders includes each contact's `activation_token.attempts`.

`ActivateEmailContact` breaks that rule by design: a well-formed code that disagrees with an OUTSTANDING token spends one of that token's attempts and only then answers the modelled 400, so the record set is NOT as the refusal found it. Its own module doc says so ("Each call that is compared against an outstanding token spends one of its attempts"), `state/audit.rs` carves the case out explicitly ("a refusal may still have spent something the attempt itself consumes (an activation attempt against an outstanding token, say)"), and `tests/all/activation_refusal_turns_on_the_token.rs` asserts the spend on exactly that refused call.

The handler is the correct side here: the attempt budget is what the model documents (`ActivateEmailContactRequest$code`: "An email contact has a maximum of five activation attempts") and the spend is pinned by an existing suite. The defect is the over-generalised rule: the module claims to hold for "EVERY refusal this service answers" while its rows deliberately exclude the one refusal that writes, and a row for that refusal could never be added — `store_debug` would differ. A reader taking the stated rule at face value would conclude the attempt spend on a refused activation is a bug and remove it, which would break the documented five-attempt bound. Narrow the stated rule (and the module name) to the refusals it actually governs, stating the carve-out `state/audit.rs` already states; nothing about any response or any existing assertion changes.

## Evidence

The over-generalised rule — services/service-com-amazonaws-notificationscontacts-notificationscontacts/tests/all/recorded_instants_are_monotonic.rs:404-416:
```
/// The same rule over EVERY refusal this service answers, not just the two `SendActivationCode`
/// has: a call this service refuses persists no change, so it draws nothing from the store's
/// recording accessors — the record set, the generator the ids and activation codes come from,
/// and the instant timeline a recorded `creationTime`/`updateTime` is stamped from are all
/// exactly as the refusal found them — and the next change the service records is therefore
/// still stamped on the real clock however many refusals preceded it.
...
mod every_refusal_records_nothing {
```
and what that rule is checked with — tests/all/recorded_instants_are_monotonic.rs:312-323:
```
/// EVERYTHING this service's store holds, as its own `Debug` rendering.
...
fn store_debug(em: &Emulator) -> String {
```
The handler that contradicts it — src/ops/activate_email_contact.rs:235-277 (a refused call writes before it refuses):
```
        // The code was submitted against an outstanding token, so this call is one of
        // the attempts that token admits — spent whether or not the code turns out to
        // be the right one, ...
        contact
            .activation_token
            .as_mut()
            .ok_or_else(...)?
            .record_attempt();
...
        if !code_matches {
            return Err(ActivateEmailContactErrorModeled::ValidationException(
                crate::state::activation_token_mismatch(&input.arn),
            )
            .into());
        }
```
and its module doc — src/ops/activate_email_contact.rs:13:
```
//! call that is compared against an outstanding token spends one of its attempts.
```
The carve-out the same crate states elsewhere — src/state/audit.rs:26-28:
```
/// It says how the call ended, not that nothing moved — a refusal may still have spent
/// something the attempt itself consumes (an activation attempt against an outstanding
/// token, say) before the error was answered.
```
The suite that pins the write on a refused call — tests/all/activation_refusal_turns_on_the_token.rs:204-209:
```
                assert_eq!(
                    token_attempts(&em, &arn),
                    attempts_before.map(|taken| taken + 1),
                    "case {case:?}: a call compared against an outstanding token must \
                     spend one of its attempts (was {attempts_before:?})"
                );
```
Test coverage that must stay green and unchanged: tests/all/recorded_instants_are_monotonic.rs (`a_refused_send_records_nothing_and_leaves_the_instant_timeline_alone`, `every_refusal_records_nothing::a_refused_call_records_nothing_and_leaves_the_instant_timeline_alone`), tests/all/activation_refusal_turns_on_the_token.rs, tests/all/activation_code_bounds.rs.

## Steps to Reproduce

1. Read services/service-com-amazonaws-notificationscontacts-notificationscontacts/tests/all/recorded_instants_are_monotonic.rs:404-416 — the module is named `every_refusal_records_nothing` and its doc states the rule over "EVERY refusal this service answers": "a call this service refuses persists no change ... the record set ... exactly as the refusal found them".
2. Read tests/all/recorded_instants_are_monotonic.rs:312-323 and the rows at :411-415 — the rule is checked by comparing the whole store's `Debug` rendering (which includes each token's `attempts`) across repeats, and the rows cover only GetEmailContact / DeleteEmailContact / CreateEmailContact / SendActivationCode and the two ActivateEmailContact refusals that resolve no record.
3. Read src/ops/activate_email_contact.rs:235-277 — a well-formed code submitted against an OUTSTANDING token calls `record_attempt()` and then returns the modelled 400, so that refusal does change the record set.
4. Read src/ops/activate_email_contact.rs:13 and src/state/audit.rs:26-28 — both state the opposite of the rule above: a refusal may spend an attempt against an outstanding token.
5. Read tests/all/activation_refusal_turns_on_the_token.rs:204-209 — the crate asserts that very write on a refused call, so adding a row for it to `every_refusal_records_nothing` would fail; the stated rule, not the handler, is what is wrong.
