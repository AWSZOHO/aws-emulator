Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: 1710c4c752c2fb73fa07ecebc990529aaf9a3a47

# The activation-token 404 reports the email contact's ARN as `resourceId` while `resourceType` says `activation-token`, so its two @required identity members describe different resources — one of which the handler just found

_Filed: 2026-12-12T09:10:14Z_
_Operation: ActivateEmailContact | Class: error-response_

> _Note: this issue was identified against the code base at commit `1710c4c752c2fb73fa07ecebc990529aaf9a3a47`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ActivateEmailContact` answers the modelled `ResourceNotFoundException` for a contact that holds no OUTSTANDING activation token (none was ever sent, or the one that was has expired or spent its budget). The handler reaches that refusal only AFTER it has successfully resolved the contact out of the store, and it then builds the 404 from `input.arn` — the contact's ARN — while reporting `resourceType` as `activation-token`.

The result is a body whose `resourceId` names a resource that demonstrably EXISTS (a `GetEmailContact` on the very same ARN answers 200, and the handler itself resolved it one statement earlier) and whose `resourceType` names a different resource kind entirely. The model documents the two members as the two halves of one identity — "The ID of the resource that wasn't found" / "The type of resource that wasn't found" — so a client that reads `resourceType` to interpret `resourceId` is told that an `arn:aws:notifications-contacts::<acct>:emailcontact/<id>` is an `activation-token`.

This crate states the rule for exactly this member pair itself, in the doc of the sibling 402 builder, and the crate's other two resource-bearing builders obey it: `contact_not_found` and `contact_conflict` both pair the contact's ARN with `CONTACT_RESOURCE_TYPE`. Only the activation-token path pairs an ARN with a type that is not the type of the resource that ARN names.

This is not the already-fixed 402 pair issue (`CreateEmailContact`, `resourceId` account / `resourceType` emailcontact) and not the already-fixed "404 when no activation code was ever issued" issue — the STATUS and the shape are right; what is wrong is the identity pair inside the body.

## Evidence

Smithy, `smithy_query(query="shape",shape="ResourceNotFoundException")` — both members `@required`:
  `resourceId` — "<p>The ID of the resource that wasn't found.</p>"
  `resourceType` — "<p>The type of resource that wasn't found.</p>"

The crate's own stated rule for that pair, services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs:513-520 (doc of `email_contacts_quota_exceeded`):
  "Every member the model marks `@required` carries the identity its documentation names, and the `resourceId`/`resourceType` pair is ONE identity split in two: both members are documented for \"the resource that exceeds the service quota\", so the type is the type of the resource the id names. ... `resourceId` is the account's id and `resourceType` is [`ACCOUNT_RESOURCE_TYPE`], never the contact type, which would tell a client reading the pair that an account id is an email contact."

The code that breaks it, services/.../src/state.rs:852-857:
  `fn resource_not_found(title: &str, arn: &str, resource_type: &str) -> ResourceNotFoundException {`
  `    ResourceNotFoundException {`
  `        message: format!("{title} with arn {arn} not found"),`
  `        resource_id: arn.to_string(),`
  `        resource_type: resource_type.to_string(),`
and services/.../src/state.rs:924-930:
  `pub fn activation_token_not_found(arn: &str) -> ResourceNotFoundException {`
  `    resource_not_found(`
  `        ACTIVATION_TOKEN_RESOURCE_TITLE,`
  `        arn,`
  `        ACTIVATION_TOKEN_RESOURCE_TYPE,`
with services/.../src/state.rs:65: `pub const ACTIVATION_TOKEN_RESOURCE_TYPE: &str = "activation-token";`

The `arn` handed in is the CONTACT's, and the contact was already resolved — services/.../src/ops/activate_email_contact.rs:182-201:
  `let contact = store.contact(&input.arn).ok_or_else(|| {`  ... `crate::state::contact_not_found(&input.arn)` ... `})?;`
  `let Some(token) = contact.activation_token.as_ref() else {`
  `    return Err(`
  `        ActivateEmailContactErrorModeled::ResourceNotFoundException(`
  `            crate::state::activation_token_not_found(&input.arn),`
and again at activate_email_contact.rs:226-232 for a token that is no longer outstanding.

The crate's sibling builders pair the ARN with the type of the resource that ARN names — services/.../src/state.rs:861-863:
  `pub fn contact_not_found(arn: &str) -> ResourceNotFoundException {`
  `    resource_not_found(CONTACT_RESOURCE_TITLE, arn, CONTACT_RESOURCE_TYPE)`
and state.rs:933-938: `ConflictException { message: why, resource_id: arn.to_string(), resource_type: CONTACT_RESOURCE_TYPE.to_string() }`.

Test coverage pinning the current pair, services/.../tests/all/activation_token_resource.rs:103-113:
  `assert_eq!(resource_id, arn, "case {case:?}: resourceId must name the resource the request referenced, got {body:?}");`
  `assert!(!resource_type.is_empty() && resource_type != CONTACT_RESOURCE_TYPE, "... the missing resource is the activation token, not the contact (which exists) ...");`
The assertion's own stated reason — "the contact (which exists)" — is what the modelled sentence for `resourceId` contradicts: the id reported is the id of a resource the same test says exists, not of "the resource that wasn't found". The template is also pinned in tests/all/error_message_templates.rs:22-29.

## Steps to Reproduce

1. Start the emulator and call CreateEmailContact (e.g. name `fresh-0`, emailAddress `fresh-0@example.com`); keep the returned `arn`.
2. Without calling SendActivationCode, call ActivateEmailContact on that `arn` with any well-formed code (7 chars of `[a-z0-9]`, e.g. `abc1234`).
3. Observe HTTP 404 `ResourceNotFoundException` whose body carries `resourceType: "activation-token"` and `resourceId: "arn:aws:notifications-contacts::<account>:emailcontact/<id>"` — the contact's ARN.
4. Call GetEmailContact with that same `arn`: it answers 200, so the resource whose id the 404 reported as "not found" exists.
5. Compare the pair against the model: `resourceId` is documented as the id of the resource that wasn't found and `resourceType` as the type of that same resource, so the body pairs the id of an existing email contact with the type `activation-token`.
6. Repeat with an expired token (send a code, age its issue instant past ACTIVATION_CODE_LIFETIME_MILLIS, then activate) to reach the same builder at activate_email_contact.rs:226-232.
