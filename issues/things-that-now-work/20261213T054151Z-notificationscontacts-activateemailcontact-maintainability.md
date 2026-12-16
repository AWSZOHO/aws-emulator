Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: aec33c9c8c27d333e9baf3787e9c1a15a8a6708f

# The "modelled 400 blaming one named input member" envelope is assembled twice in state.rs, so the two copies can drift

_Filed: 2026-12-13T05:41:51Z_
_Operation: ActivateEmailContact | Class: maintainability_

> _Note: this issue was identified against the code base at commit `aec33c9c8c27d333e9baf3787e9c1a15a8a6708f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate answers two kinds of modelled `ValidationException`: the constraint refusals, which were already collapsed onto ONE assembler (`crate::service::validation::boundary_exception`, reached from `crate::state::refuse_pattern_violations`), and the refusals a handler raises about a value no modelled constraint covers. For the second kind the crate states ONE rule — a 400 that blames exactly one named input member carries `reason = VALIDATION_REASON_FIELD` and a one-entry `fieldList` whose `name` is that member — and then writes that rule TWICE in the same file.

Copy 1 is `crate::state::field_validation_failure` (src/state.rs:942-951), documented as "The modelled 400 blaming one named input member" and reached by `TagResource` for the tag-merge bound (src/ops/tag_resource.rs:231-240) and by `ListEmailContacts` for a `nextToken` it did not issue (src/ops/list_email_contacts.rs:108-114).

Copy 2 is `crate::state::activation_token_mismatch` (src/state.rs:965-977), reached by `ActivateEmailContact` (src/ops/activate_email_contact.rs:273-278). It is the same shape for the same purpose — it blames the single member `code` — but builds the `ValidationException` literal again rather than going through copy 1, because its `message` and its `fieldList` entry message are the same sentence while copy 1 hard-codes `message = format!("{member} {why}")` and `fieldList[0].message = why`.

The consequence is drift: the `@required` `reason` value, the decision to emit a one-element `fieldList` at all, and the member-naming convention are each written twice, so a correction to one of this crate's handler-raised 400s reaches only two of its three call sites. The crate has already paid for this exact shape of duplication once — the fixed issue `20261206T053150Z-notificationscontacts-createemailcontact-maintainability` collapsed the constraint-refusal assembler onto a single place for the same reason.

The fix is a delegation and changes no response: give `state.rs` one constructor that takes the member, the sentence the body states and the sentence the field entry states, and have both `field_validation_failure` and `activation_token_mismatch` call it. Every byte of every current answer, and every existing assertion, stays as it is.

## Evidence

Copy 1 — services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs:941-951:
```
/// The modelled 400 blaming one named input member.
pub fn field_validation_failure(member: &str, why: &str) -> ValidationException {
    ValidationException {
        message: format!("{member} {why}"),
        reason: VALIDATION_REASON_FIELD.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member.to_string(),
            message: why.to_string(),
        }]),
    }
}
```

Copy 2 — the same four decisions written again, services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs:965-977:
```
pub fn activation_token_mismatch(arn: &str) -> ValidationException {
    let stated = format!(
        "Input token did not match stored {ACTIVATION_TOKEN_RESOURCE_TITLE} for arn {arn}"
    );
    ValidationException {
        message: stated.clone(),
        reason: VALIDATION_REASON_FIELD.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: ACTIVATION_CODE_MEMBER.to_string(),
            message: stated,
        }]),
    }
}
```
with the member it blames declared right beside it, src/state.rs:953-955:
```
/// The input member an activation code arrives through, and the member a code that
/// disagrees with the stored token is blamed on.
const ACTIVATION_CODE_MEMBER: &str = "code";
```

The three call sites that prove both copies are live:
* src/ops/activate_email_contact.rs:273-278 — `return Err(ActivateEmailContactErrorModeled::ValidationException(crate::state::activation_token_mismatch(&input.arn)).into());`
* src/ops/tag_resource.rs:231-240 — `TagResourceErrorModeled::ValidationException(crate::state::field_validation_failure("tags", &format!("would take this resource past the maximum of {} tags", crate::state::MAX_TAGS_PER_CONTACT)))`
* src/ops/list_email_contacts.rs:108-114 — `ListEmailContactsErrorModeled::ValidationException(crate::state::field_validation_failure("nextToken", "is not a pagination token issued by ListEmailContacts"))`

That one assembler is this crate's stated ambition for its ValidationExceptions, tests/all/refusal_wording/one_assembler_words_every_validation_exception.rs:3-13:
```
//! ONE assembler words every modelled `ValidationException` this service answers.
...
//! The rule under test: the modelled `ValidationException` this service answers for a set of
//! request violations is assembled in ONE place, so every decision that assembly makes —
```

Test coverage both copies must keep green, byte for byte:
* copy 2 — tests/all/error_message_templates.rs:549 `a_code_that_disagrees_with_the_stored_token_states_the_mismatch`, which transcribes the sentence at line 596 (`let expected = format!("Input token did not match stored {TOKEN_TITLE} for arn {arn}");`); tests/all/activation_token_resource.rs:136 `the_refusal_turns_on_whether_the_token_resource_exists`, which asserts the `fieldList` blames `code` (lines 177-219); tests/all/refusal_wording.rs:1058; tests/all/activation_refusal_turns_on_the_token.rs:158.
* copy 1 — tests/all/list_email_contacts_page_token.rs:63-92 `assert_refused`, which asserts `blamed == vec!["nextToken"]`; tests/all/resource_tag_writes.rs:534-543 for the tag-merge bound.

## Steps to Reproduce

1. Open services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs and read `fn field_validation_failure` (lines 942-951): it sets `reason` to `VALIDATION_REASON_FIELD` and builds a one-entry `fieldList` naming the member it blames.
2. Read `fn activation_token_mismatch` (lines 965-977) twelve lines below it: the same `ValidationException` literal, the same `reason` constant, the same one-entry `fieldList` naming one member (`ACTIVATION_CODE_MEMBER`) — written again rather than delegating.
3. Note that both are live: src/ops/activate_email_contact.rs:273-278 reaches copy 2, while src/ops/tag_resource.rs:231-240 and src/ops/list_email_contacts.rs:108-114 reach copy 1, so any change to how this service blames a single member in a handler-raised 400 has to be made in two places.
4. Collapse copy 2 onto a shared constructor that takes (member, body sentence, field sentence), with `field_validation_failure(member, why)` passing `format!("{member} {why}")` and `why`, and `activation_token_mismatch` passing its one sentence for both.
5. Run the crate's suites before and after — tests/all/error_message_templates.rs (`a_code_that_disagrees_with_the_stored_token_states_the_mismatch`), tests/all/activation_token_resource.rs (`the_refusal_turns_on_whether_the_token_resource_exists`), tests/all/refusal_wording.rs, tests/all/list_email_contacts_page_token.rs and tests/all/resource_tag_writes.rs — and confirm every status, body and assertion is identical.
