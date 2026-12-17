Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.list-billing-groups-unissued-next-token-rejected iot.list-mitigation-actions-unissued-next-token-rejected iot.list-things-unissued-next-token-rejected iot.list-job-templates-unissued-next-token-rejected iot.list-topic-rule-destinations-unissued-next-token-rejected iot.list-topic-rules-unissued-next-token-rejected iot.list-certificates-unissued-marker-rejected iot.cancel-job-lowercase-reason-code-rejected iot.create-topic-rule-name-with-space-rejected iot.start-thing-registration-task-missing-required-member-rejected iot.register-certificate-naming-a-ca-that-did-not-sign-it-rejected iot.default-mode-ca-without-verification-certificate-rejected iot.thing-eleventh-thing-group-membership-rejected iot.update-provisioning-template-absent-default-version-rejected iot.update-topic-rule-destination-to-deleting-status-rejected iot.update-topic-rule-destination-to-error-status-rejected iot.update-unconfirmed-topic-rule-destination-to-disabled-rejected iot.update-unconfirmed-topic-rule-destination-to-enabled-rejected iot.create-command-role-arn-in-aws-iot-namespace-rejected
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot.list-billing-groups-unissued-next-token-rejected|run#15|AssertionError|assert got == expected, f"an unissued nextToken gave {got!r}, expected {expected!r}"
Issue-Key: iot.list-mitigation-actions-unissued-next-token-rejected|run#13|AssertionError|assert got == ("InvalidRequestException", "Invalid NextToken"), f"an unissued nextToken gave {got!r}"
Issue-Key: iot.list-things-unissued-next-token-rejected|run#10|AssertionError|assert got == ("InvalidRequestException", "Invalid NextToken"), f"unissued token refused with {got!r}"
Issue-Key: iot.list-job-templates-unissued-next-token-rejected|run#7|AssertionError|assert got == ("InvalidRequestException", "Next token is invalid."), f"unissued nextToken gave {got!r}"
Issue-Key: iot.list-topic-rule-destinations-unissued-next-token-rejected|run#18|AssertionError|assert got == ("InvalidRequestException", "Invalid nextToken"), f"an unissued nextToken was answered {got!r}"
Issue-Key: iot.list-topic-rules-unissued-next-token-rejected|run#9|AssertionError|assert got == ("InvalidRequestException", "Error decoding page token"), f"unissued token refused with {got!r}"
Issue-Key: iot.list-certificates-unissued-marker-rejected|run#11|AssertionError|assert got == ("InvalidRequestException", "Invalid/Malformed marker passed for listCertificate"), (
Issue-Key: iot.cancel-job-lowercase-reason-code-rejected|run#11|AssertionError|assert got == (
Issue-Key: iot.create-topic-rule-name-with-space-rejected|run#14|AssertionError|message.startswith("1 validation error detected: Value '")
Issue-Key: iot.start-thing-registration-task-missing-required-member-rejected|run#24|AssertionError|assert got == want, f"omitting {member}: expected {want!r}, got {got!r}"
Issue-Key: iot.register-certificate-naming-a-ca-that-did-not-sign-it-rejected|run#16|AssertionError|assert got == expected, (
Issue-Key: iot.default-mode-ca-without-verification-certificate-rejected|run#6|AssertionError|assert refused == _EXPECTED, f"DEFAULT mode without a verification certificate gave {refused!r}"
Issue-Key: iot.thing-eleventh-thing-group-membership-rejected|run#12|AssertionError|assert got == (
Issue-Key: iot.update-provisioning-template-absent-default-version-rejected|run#13|AssertionError|assert got == (
Issue-Key: iot.update-topic-rule-destination-to-deleting-status-rejected|run#11|AssertionError|assert got == ("InvalidRequestException", refused), (
Issue-Key: iot.update-topic-rule-destination-to-error-status-rejected|run#11|AssertionError|assert got == ("InvalidRequestException", refused), (
Issue-Key: iot.update-unconfirmed-topic-rule-destination-to-disabled-rejected|run#11|AssertionError|assert got == ("InvalidRequestException", refused), (
Issue-Key: iot.update-unconfirmed-topic-rule-destination-to-enabled-rejected|run#11|AssertionError|assert got == ("InvalidRequestException", refused), (
Issue-Key: iot.create-command-role-arn-in-aws-iot-namespace-rejected|run#7|AssertionError|assert err == expected, f"CreateCommand with roleArn answered {err!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# iot: 8 net-new causes — refusal messages and error codes diverge from AWS (pagination tokens, validation template, CA registration, thing-group limit, provisioning-template default, topic-rule-destination transitions, CreateCommand roleArn)

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListThings

## Description
Eight distinct root causes, all in the iot service, where a refusal the emulator *does* raise carries the wrong error code or an emulator-authored message instead of AWS's. Each cause is independent and must be closed separately. The open issue 20261210T012159Z-iot-client-error-responses-diverge-from-aws-emulator.md describes the same family in general terms but does not carry these replay keys, so it does not cover them; it should be read alongside this one.

=== Cause 1 of 8: a never-issued pagination token is refused with one shared bespoke message instead of each listing's own AWS text ===
AWS: a well-formed but never-issued continuation token is refused with InvalidRequestException (Smithy: ListThings/ListBillingGroups/ListMitigationActions/ListJobTemplates/ListTopicRules/ListTopicRuleDestinations/ListCertificates all declare InvalidRequestException, errorKind client, @httpError 400). The message is a FIXED per-operation string with NO variable parts — recorded behavior and the API reference give: ListThings, ListBillingGroups, ListMitigationActions -> "Invalid NextToken"; ListJobTemplates -> "Next token is invalid."; ListTopicRuleDestinations -> "Invalid nextToken" (lower-case n); ListTopicRules -> "Error decoding page token"; ListCertificates (marker, not nextToken) -> "Invalid/Malformed marker passed for listCertificate".
Emulator: every one of them answers InvalidRequestException with one of two shared, emulator-authored texts — "nextToken is not a token this listing issued" (ListBillingGroups, ListMitigationActions) or "nextToken is not a continuation token of this listing" (ListThings, ListJobTemplates, ListTopicRules, ListTopicRuleDestinations) — and "marker is not a marker this listing issued" for ListCertificates. The code and status are right; only the message diverges.
Why: a client or conformance test that branches on the refusal message cannot tell an invalid page token from any other InvalidRequestException, and the per-operation wording differences (capitalisation, trailing period, 'marker' vs 'page token') that AWS actually emits are erased.
Fix: the shared pagination-token decode helper must not author the message; each listing's handler must supply its own operation-specific refusal text when the token/marker fails to decode or was not issued by that listing.
Traces: iot.list-billing-groups-unissued-next-token-rejected, iot.list-mitigation-actions-unissued-next-token-rejected, iot.list-things-unissued-next-token-rejected, iot.list-job-templates-unissued-next-token-rejected, iot.list-topic-rule-destinations-unissued-next-token-rejected, iot.list-topic-rules-unissued-next-token-rejected, iot.list-certificates-unissued-marker-rejected.

=== Cause 2 of 8: the constraint-validation message template drops the offending value ===
AWS: a member that fails a modeled constraint is refused with InvalidRequestException and the message "1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: <constraint text>"; when a required member is absent the value token is the bare word null: "1 validation error detected: Value null at '<member>' failed to satisfy constraint: Member must not be null". Fixed text: "1 validation error detected: Value ", " at '", "' failed to satisfy constraint: ". Variable parts: the rejected value as sent (quoted) or the literal null, the member name, and the constraint clause (e.g. "Member must satisfy regular expression pattern: [\\p{Upper}\\p{Digit}_]+" for CancelJob.reasonCode, "[a-zA-Z0-9_]+" for CreateTopicRule.ruleName).
Emulator: emits the template with the value token omitted entirely — "1 validation error detected: Value at 'reasonCode' failed to satisfy constraint: ...", "1 validation error detected: Value at 'ruleName' failed to satisfy constraint: ...", "1 validation error detected: Value at 'templateBody' failed to satisfy constraint: Member must not be null" (AWS: "Value null at 'templateBody' ...").
Why: the message no longer names which input was rejected, so a caller submitting a batch of members cannot locate the bad value from the error alone.
Fix: the shared constraint-validation formatter — it must interpolate the offending value (quoted) or the literal null between "Value " and " at '<member>'".
Traces: iot.cancel-job-lowercase-reason-code-rejected, iot.create-topic-rule-name-with-space-rejected, iot.start-thing-registration-task-missing-required-member-rejected.

=== Cause 3 of 8: RegisterCertificate answers the wrong error class when the named CA did not sign the certificate ===
AWS: RegisterCertificate with a caCertificatePem whose subject is not the device certificate's issuer is refused with CertificateValidationException (Smithy: RegisterCertificate declares CertificateValidationException, errorKind client, @httpError 400) and the fixed message "The issuer of the certificate did not match the subject of the provided CA certificate." — no variable parts.
Emulator: answers CertificateConflictException (@httpError 409) with an emulator-authored message that embeds the issuer CN: "Unable to verify the CA certificate used to sign the device certificate you are attempting to register: the certificate was issued by CN=<issuer>, which is not the subject field of the CA certificate the caCertificatePem field names".
Why: wrong HTTP status (409 vs 400) and wrong modeled error shape, so a client catching CertificateValidationException does not catch it at all, and retry logic keyed on 409-conflict will retry a request that can never succeed.
Fix: RegisterCertificate's handler/validation — classify an issuer/subject mismatch as CertificateValidationException with AWS's fixed message.
Traces: iot.register-certificate-naming-a-ca-that-did-not-sign-it-rejected.

=== Cause 4 of 8: RegisterCACertificate's DEFAULT-mode refusal is emulator-authored ===
AWS: registering a CA in DEFAULT certificateMode without a verificationCertificate is refused with InvalidRequestException and the fixed message "Need to provide verification certificate for registering CA Certificates in DEFAULT mode" — no variable parts.
Emulator: InvalidRequestException with "The verificationCertificate field must not be empty when certificateMode is DEFAULT".
Why: message-matching clients and conformance suites see a message AWS never emits.
Fix: RegisterCACertificate's validation.
Traces: iot.default-mode-ca-without-verification-certificate-rejected.

=== Cause 5 of 8: the ten-thing-group membership refusal names the thing and rewords the limit ===
AWS: adding a thing to an eleventh thing group is refused with InvalidRequestException and the message "Thing cannot be associated with more than (10) groups" — the only variable part is the limit, rendered in parentheses; the thing name does NOT appear.
Emulator: InvalidRequestException "Thing <thingName> cannot belong to more than 10 thing groups" — interpolates the thing name AWS omits and rewords the fixed text.
Why: the message differs from AWS's for the same error class; a caller parsing the limit out of "(10)" finds nothing.
Fix: AddThingToThingGroup's validation.
Traces: iot.thing-eleventh-thing-group-membership-rejected.

=== Cause 6 of 8: UpdateProvisioningTemplate's absent-default-version refusal is emulator-authored ===
AWS: naming a defaultVersionId the template does not have is refused with InvalidRequestException and "Unable to set version <n> as the default, version does not exist" — the version id is the only variable part.
Emulator: InvalidRequestException "Unable to find a template version with ID <n> for template <templateName>" — different fixed text and an extra interpolated template name.
Why: same as above — the message is not AWS's for this error class.
Fix: UpdateProvisioningTemplate's validation.
Traces: iot.update-provisioning-template-absent-default-version-rejected.

=== Cause 7 of 8: UpdateTopicRuleDestination collapses two distinct AWS refusals into one emulator-authored transition message ===
AWS: on a destination still in IN_PROGRESS (unconfirmed), UpdateTopicRuleDestination is refused with InvalidRequestException and TWO distinct messages depending on the requested status — for ENABLED, DISABLED and DELETING: "Invalid status transition. Cannot update a destination in 'IN_PROGRESS' status to '<STATUS>' status" (fixed text around the current status and requested status); for ERROR, which is never settable by a caller at all: "Invalid status: Cannot set a destination to 'ERROR'" (a different sentence, not a transition message).
Emulator: answers all four with one template, "Topic rule destination status cannot be changed from IN_PROGRESS to <STATUS>", including for ERROR where AWS does not describe it as a transition at all.
Why: a client cannot distinguish "wrong moment for this transition" (retriable after confirmation) from "this status is never settable" (never retriable).
Fix: UpdateTopicRuleDestination's validation — reject a never-settable target status (ERROR) separately from an invalid transition, with each message as AWS words it.
Traces: iot.update-topic-rule-destination-to-deleting-status-rejected, iot.update-topic-rule-destination-to-error-status-rejected, iot.update-unconfirmed-topic-rule-destination-to-disabled-rejected, iot.update-unconfirmed-topic-rule-destination-to-enabled-rejected.

=== Cause 8 of 8: CreateCommand's roleArn-in-AWS-IoT refusal is worded from the wrong side of the rule ===
AWS: CreateCommand with namespace AWS-IoT and a roleArn is refused with ValidationException (Smithy: CreateCommand declares ValidationException, errorKind client, @httpError 400) and the fixed message "AWS-IoT namespace does not support 'roleArn' option".
Emulator: ValidationException "roleArn is only supported when the command namespace is AWS-IoT-FleetWise" — the right rule, the wrong sentence.
Why: message-matching clients see a message AWS never emits for this refusal.
Fix: CreateCommand's validation.
Traces: iot.create-command-role-arn-in-aws-iot-namespace-rejected.

## Evidence
Cause 1 — expected ('InvalidRequestException','Invalid NextToken') / ('InvalidRequestException','Next token is invalid.') / ('InvalidRequestException','Invalid nextToken') / ('InvalidRequestException','Error decoding page token') / ('InvalidRequestException','Invalid/Malformed marker passed for listCertificate'); actual ('InvalidRequestException','nextToken is not a token this listing issued') or ('InvalidRequestException','nextToken is not a continuation token of this listing') or ('InvalidRequestException','marker is not a marker this listing issued').

Cause 2 — expected "1 validation error detected: Value 'operator_stop' at 'reasonCode' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\p{Upper}\\p{Digit}_]+"; actual "1 validation error detected: Value at 'reasonCode' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\p{Upper}\\p{Digit}_]+". Expected "1 validation error detected: Value null at 'templateBody' failed to satisfy constraint: Member must not be null"; actual "1 validation error detected: Value at 'templateBody' failed to satisfy constraint: Member must not be null".

Cause 3 — expected ('CertificateValidationException', 'The issuer of the certificate did not match the subject of the provided CA certificate.'); actual ('CertificateConflictException', 'Unable to verify the CA certificate used to sign the device certificate you are attempting to register: the certificate was issued by CN=<issuer>, which is not the subject field of the CA certificate the caCertificatePem field names').

Cause 4 — expected ('InvalidRequestException', 'Need to provide verification certificate for registering CA Certificates in DEFAULT mode'); actual ('InvalidRequestException', 'The verificationCertificate field must not be empty when certificateMode is DEFAULT').

Cause 5 — expected ('InvalidRequestException', 'Thing cannot be associated with more than (10) groups'); actual ('InvalidRequestException', 'Thing <thingName> cannot belong to more than 10 thing groups').

Cause 6 — expected ('InvalidRequestException', 'Unable to set version 2 as the default, version does not exist'); actual ('InvalidRequestException', 'Unable to find a template version with ID 2 for template <templateName>').

Cause 7 — expected ('InvalidRequestException', "Invalid status transition. Cannot update a destination in 'IN_PROGRESS' status to 'DELETING' status") and for ERROR ('InvalidRequestException', "Invalid status: Cannot set a destination to 'ERROR'"); actual ('InvalidRequestException', 'Topic rule destination status cannot be changed from IN_PROGRESS to DELETING' / '... to ERROR' / '... to DISABLED' / '... to ENABLED').

Cause 8 — expected ('ValidationException', "AWS-IoT namespace does not support 'roleArn' option"); actual ('ValidationException', 'roleArn is only supported when the command namespace is AWS-IoT-FleetWise').

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: call ListThings / ListBillingGroups / ListMitigationActions / ListJobTemplates / ListTopicRules / ListTopicRuleDestinations with maxResults=1 and a well-formed nextToken the listing never issued (e.g. base64 of an arbitrary JSON object), and ListCertificates with pageSize=1 and marker='bmV2ZXJJc3N1ZWRCeVRoaXNMaXN0aW5n'; compare Error.Message to each operation's AWS text.
3. Cause 2: CancelJob(jobId=<queued job>, reasonCode='operator_stop'); CreateTopicRule(ruleName='<name with a space>'); StartThingRegistrationTask omitting templateBody. Inspect Error.Message for the missing value token.
4. Cause 3: RegisterCertificate(certificatePem=<device cert signed by CA A>, caCertificatePem=<CA B>, status='INACTIVE').
5. Cause 4: RegisterCACertificate(caCertificate=<pem>, certificateMode='DEFAULT', setAsActive=False) with no verificationCertificate.
6. Cause 5: create a thing, AddThingToThingGroup for ten groups, then an eleventh.
7. Cause 6: create a provisioning template (default version 1), then UpdateProvisioningTemplate(defaultVersionId=2).
8. Cause 7: CreateTopicRuleDestination for an unconfirmed HTTP destination (status IN_PROGRESS), then UpdateTopicRuleDestination with status ENABLED, DISABLED, DELETING and ERROR in turn.
9. Cause 8: CreateCommand(commandId=<id>, namespace='AWS-IoT', roleArn=<role>).
