Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: notificationscontacts.activate-without-pending-code-rejected notificationscontacts.activate-wrong-code-state-conflict-rejected
Issue-Shape-Id: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Key: notificationscontacts.activate-without-pending-code-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: notificationscontacts.activate-wrong-code-state-conflict-rejected|run#20|AssertionError|assert control_message == expected, f"expected message {expected!r}, got {control_message!r}"
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Trace-Services: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: 5f5b88748cc2de2378ec2f69dc8f95f87089086e

# ActivateEmailContact ResourceNotFoundException message names a synthesized "<contactArn>/activation-token" ARN instead of the contact ARN the request carried

> _Note: this issue was identified against the code base at commit `5f5b88748cc2de2378ec2f69dc8f95f87089086e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ActivateEmailContact

## Description
Cause 1 of 1: the ResourceNotFoundException this service answers when ActivateEmailContact is called for a contact that holds no outstanding activation token states an ARN that the request never sent and that no client can correlate, because the emulator appends a further path segment to the contact ARN before wording the sentence.

AWS: Smithy (services/service-com-amazonaws-notificationscontacts-notificationscontacts/smithy-model/com-amazonaws-notificationscontacts-notificationscontacts.json) models ActivateEmailContact as PUT /emailcontacts/{arn}/activate/{code} with input member `arn` targeting `EmailContactArn` (pattern `^arn:aws:notifications-contacts::[0-9]{12}:emailcontact/[a-z0-9]{27}$`) and the error ResourceNotFoundException (client, httpError 404). The model declares no activation-token resource and no ARN form for one; the only ARN in play is the contact ARN the request carries in the `arn` label. Recorded behavior: a contact for which SendActivationCode was never called answers HTTP 404, error code `ResourceNotFoundException`, message `Activation Token with arn <arn> not found`, where `Activation Token with arn ` and ` not found` are the FIXED text and `<arn>` is the VALUE taken verbatim from the request's `arn` label — the email-contact ARN, with nothing appended. (The ARNs quoted in the replay output, e.g. `arn:aws:notifications-contacts::000000000000:emailcontact/r0xss13xx7zpshf6swdrrq1ke1c`, are per-run generated ids that fill that one variable slot; they are not part of the template.)

Emulator: the message instead names a synthesized child ARN, `<contact arn>/activation-token`, so the replay saw `Activation Token with arn arn:aws:notifications-contacts::000000000000:emailcontact/<id>/activation-token not found` where AWS states `... arn arn:aws:notifications-contacts::000000000000:emailcontact/<id> not found`. The status (404) and the error code (ResourceNotFoundException) are correct; only the ARN inside the message diverges. The same divergence appears on both paths that reach this refusal: a contact that was never sent a code (check activate-without-pending-code-rejected) and the positive control inside the wrong-code check, where a code is presented to a contact for which none was ever issued (check activate-wrong-code-state-conflict-rejected). Note that `resourceId` on the same error shape is populated from the identical synthesized value, so the ARN a caller reads out of the structured member diverges in exactly the same way and must be corrected with the message.

Why: a client that keys retries, logging or user-facing text off the ARN in a not-found refusal reads an ARN that matches neither the ARN it sent nor any ARN this service will accept back (it fails `EmailContactArn`'s modelled pattern), so correlating the failure to the contact it is about — or feeding the reported `resourceId` into a follow-up SendActivationCode/GetEmailContact — breaks. Any assertion or dedup on the exact refusal sentence, which is the stable contract for this error class, also fails.

Fix: the refusal's wording/identity in this crate's state module — `crate::state::activation_token_not_found` must report the contact ARN it was given rather than passing it through `crate::state::activation_token_arn`, which exists only to append the extra segment; the sentence template in `crate::state::resource_not_found` is otherwise correct and is shared with the contact not-found refusal, which already reports the right ARN.

Related but not covering: the open issue 20261213T054151Z-notificationscontacts-activateemailcontact-maintainability concerns duplicated assembly of the handler-raised ValidationException envelope and explicitly changes no response, so it does not cover this message divergence.

Failing checks: notificationscontacts.activate-without-pending-code-rejected, notificationscontacts.activate-wrong-code-state-conflict-rejected.

## Evidence
Replay output (behavioral suite, 18/20 passed):

[mismatch] notificationscontacts.activate-without-pending-code-rejected
  AssertionError: expected message 'Activation Token with arn arn:aws:notifications-contacts::000000000000:emailcontact/r0xss13xx7zpshf6swdrrq1ke1c not found', got 'Activation Token with arn arn:aws:notifications-contacts::000000000000:emailcontact/r0xss13xx7zpshf6swdrrq1ke1c/activation-token not found'

[mismatch] notificationscontacts.activate-wrong-code-state-conflict-rejected
  AssertionError: expected message 'Activation Token with arn arn:aws:notifications-contacts::000000000000:emailcontact/kraf60mkghgb43tz8zaz74frsgd not found', got 'Activation Token with arn arn:aws:notifications-contacts::000000000000:emailcontact/kraf60mkghgb43tz8zaz74frsgd/activation-token not found'

Expected (AWS) vs actual (emulator), as a template:
  expected: HTTP 404, Code=ResourceNotFoundException, Message="Activation Token with arn {request.arn} not found"
  actual:   HTTP 404, Code=ResourceNotFoundException, Message="Activation Token with arn {request.arn}/activation-token not found"
Fixed text: "Activation Token with arn " ... " not found". Variable part: the contact ARN from the request's `arn` httpLabel. The trailing "/activation-token" segment is emulator-invented and appears in no AWS response.

Source of the appended segment — services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs:933-935:
    pub fn activation_token_arn(contact_arn: &str) -> String {
        format!("{contact_arn}/{ACTIVATION_TOKEN_RESOURCE_TYPE}")
    }

Its one caller — src/state.rs:955-961:
    pub fn activation_token_not_found(contact_arn: &str) -> ResourceNotFoundException {
        resource_not_found(
            ACTIVATION_TOKEN_RESOURCE_TITLE,
            &activation_token_arn(contact_arn),
            ACTIVATION_TOKEN_RESOURCE_TYPE,
        )
    }

The shared template, which also fills resourceId from the same value — src/state.rs:860-866:
    fn resource_not_found(title: &str, arn: &str, resource_type: &str) -> ResourceNotFoundException {
        ResourceNotFoundException {
            message: format!("{title} with arn {arn} not found"),
            resource_id: arn.to_string(),
            resource_type: resource_type.to_string(),
        }
    }

Smithy, ActivateEmailContact: http PUT /emailcontacts/{arn}/activate/{code}; input arn -> EmailContactArn, httpLabel, required, pattern ^arn:aws:notifications-contacts::[0-9]{12}:emailcontact/[a-z0-9]{27}$; errors include ResourceNotFoundException (httpError 404). The synthesized "<arn>/activation-token" value does not satisfy that pattern, so it is not an ARN this service's own API accepts.

## Steps to Reproduce
1. Create an email contact: CreateEmailContact(name="sim2real-nc-noact-<suffix>", emailAddress="<name>@example.com") and keep the returned `arn`.
2. Do NOT call SendActivationCode for it, so the contact holds no outstanding activation token.
3. Call ActivateEmailContact(arn=<arn>, code="abc1234") (a well-formed 7-char lowercase alnum code).
4. Observe the refusal: HTTP 404 with Code=ResourceNotFoundException is correct, but the Message reads "Activation Token with arn <arn>/activation-token not found" where AWS states "Activation Token with arn <arn> not found" — the ARN must be exactly the one sent in step 3, with no extra path segment. Also inspect the error's `resourceId` member: it carries the same synthesized value.
5. Same divergence via the second path: create a contact, call SendActivationCode on it, then create a SECOND contact with no code issued and call ActivateEmailContact on that second contact with any well-formed code — its ResourceNotFoundException message shows the same appended segment.
6. Re-replay notificationscontacts.activate-without-pending-code-rejected and notificationscontacts.activate-wrong-code-state-conflict-rejected to confirm the fix.
