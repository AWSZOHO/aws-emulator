Issue-Source: trace-sweep-divergence
Issue-Trace: acm-inventory-configuration-get-refused-outside-management
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-inventory-configuration-get-refused-outside-management
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|GetInventoryConfiguration|4xx->4xx|$.Message
Issue-Key: acm|GetInventoryConfiguration|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 2676a4adae65a73d1d5d0066b0781fd658c51a30

# acm GetInventoryConfiguration refuses a non-management caller as ResourceNotFoundException instead of AccessDeniedException

> _Note: this issue was identified against the code base at commit `2676a4adae65a73d1d5d0066b0781fd658c51a30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInventoryConfiguration

## Description
Cause 1 of 1: GetInventoryConfiguration returns the wrong error shape — and no error message at all — when the caller is not confirmed as the organization's management account or delegated administrator for the certificate inventory. Fixture acm-inventory-configuration-get-refused-outside-management, step task#1.

AWS: GetInventoryConfiguration is an organization-scoped read. Smithy (services/service-com-amazonaws-acm-certificatemanager): GetInventoryConfiguration errors = AccessDeniedException, InternalServerException, ResourceNotFoundException, ThrottlingException; the operation's own documentation states "The caller must be the organization's management account or its delegated administrator. If the caller's account is not in an organization, or the caller is neither of these accounts, the operation returns AccessDeniedException. The message names the unmet condition. Before the first PutInventoryConfiguration call, the operation returns ResourceNotFoundException." So the two error classes are distinct and mean different things: AccessDeniedException = the caller is not entitled to read the organization's configuration; ResourceNotFoundException = the configuration has never been written. AccessDeniedException is modeled with a capital-M `Message` member (target ServiceErrorMessage); ResourceNotFoundException is modeled with a lowercase `message` member. The recorded response is HTTP 400 with `__type` = "AccessDeniedException" and `Message` = "The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later." In that message the FIXED text is the whole sentence pair "The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later." — it names the unmet condition (delegated-administrator confirmation) and carries no values from the request or from state, so there are no variable parts to substitute for this error class. A caller refused for a different unmet condition (account not in an organization, caller neither management nor delegated administrator) gets the sentence naming THAT condition; the requirement is that the message names the unmet condition rather than being omitted.

Emulator: the emulator answers HTTP 400 — the status is right — but serializes the wrong error: `__type` is "ResourceNotFoundException" instead of "AccessDeniedException", and the expected capital-M `Message` member is absent entirely (got None), so the refusal carries no text naming the unmet condition. The emulator is evidently treating "no inventory configuration stored for this caller" as the only reachable refusal and never evaluates the management-account / delegated-administrator precondition at all.

Why: a client cannot distinguish "you are not allowed to read this" from "nobody has configured inventory yet". SDK retry/err-handling branches keyed on AccessDeniedException (surface a permissions remediation, stop) take the ResourceNotFoundException branch instead and go on to call PutInventoryConfiguration or report the organization as unconfigured — a caller outside the management account is told to create a configuration it is not entitled to create. The missing `Message` additionally strips the only text AWS provides that says which precondition failed, so even a human operator reading the error learns nothing.

Fix: the GetInventoryConfiguration handler's authorization/precondition check (ACM certificate-manager service crate) must evaluate the organization-role precondition BEFORE the "configuration exists" lookup and raise AccessDeniedException when the caller is neither the management account nor the confirmed delegated administrator, reserving ResourceNotFoundException for a caller that IS entitled but has made no PutInventoryConfiguration call. The error serializer for that path must also populate AccessDeniedException's capital-M `Message` member with the sentence naming the unmet condition (the shapes differ in member casing: AccessDeniedException.Message vs ResourceNotFoundException.message), so the refusal is not emitted message-less.

Traces: acm-inventory-configuration-get-refused-outside-management#task#1 (expected __type AccessDeniedException + Message naming the unmet condition; got __type ResourceNotFoundException, Message absent; status 400 on both sides).

## Evidence
Fixture acm-inventory-configuration-get-refused-outside-management, step task#1, operation GetInventoryConfiguration, verdict mismatch.

Expected (recorded AWS response): HTTP 400
  $.__type  = "AccessDeniedException"
  $.Message = "The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later."

Actual (emulator): HTTP 400
  $.__type  = "ResourceNotFoundException"
  $.Message = <missing>

Replay detail verbatim: "$.__type: value_mismatch (expected 'AccessDeniedException', got 'ResourceNotFoundException')\n$.Message: missing (expected \"The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later.\", got None)".

Model support: Smithy GetInventoryConfiguration binds both AccessDeniedException (client, httpError 403, member `Message` -> ServiceErrorMessage) and ResourceNotFoundException (client, httpError 400 defaulted, member `message` -> String); the operation doc states AccessDeniedException is the refusal for a caller that is not the management account or delegated administrator, and that ResourceNotFoundException is reserved for the pre-PutInventoryConfiguration case. The recording pins the wire status for this refusal at 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture acm-inventory-configuration-get-refused-outside-management, step task#1: call ACM GetInventoryConfiguration as a caller that is NOT the organization's management account and is not a confirmed delegated administrator for the certificate inventory (the fixture's setup leaves the caller outside the inventory management scope).
3. Observe the response: status 400 with body {"__type": "ResourceNotFoundException", ...} and no capital-M "Message" member.
4. Expected: status 400 with {"__type": "AccessDeniedException", "Message": "<sentence naming the unmet condition>"} — for this fixture, "The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later."
5. Contrast: a caller that IS entitled but has never called PutInventoryConfiguration must still get ResourceNotFoundException, so the two paths must be distinguished rather than collapsed.
