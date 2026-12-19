Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 1481af6ad2610448f79a7bfeae281772b2ee70a7

# The pre-dispatch AccessDeniedException names its class by the bare shape name while the crate's other pre-dispatch refusal names the same kind of class by its absolute shape id — both claiming to be indistinguishable from a handler-raised error

_Filed: 2026-12-16T18:20:27Z_
_Operation: GetAutomationRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `1481af6ad2610448f79a7bfeae281772b2ee70a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate renders two refusals OUTSIDE the per-operation walk through the very same framework call, `ServerHttpProtocol::serialize_error(payload, schema, code, status)`, whose third argument is what lands in the wire discriminator (`__type` on awsJson1_0 / rpcv2Cbor). The two sites pass DIFFERENT spellings of the class into that argument, and each site's own doc comment claims its answer is indistinguishable on the wire from the same error raised by a handler. At most one of the two claims can be true.

* `src/service/unreadable_request.rs` passes the schema's ABSOLUTE shape id (`com.amazonaws.computeoptimizerautomation#InvalidParameterValueException`), and says in the comment immediately above the call that this is "the id this service's wire carries in the discriminator" and that it is therefore "indistinguishable on the wire from the same error raised by a handler". The crate's own test pins that `__type` value in full.
* `src/service.rs`'s `DenyUnauthorizedResource` — the authorization seam that answers the 403 for every `ruleArn`/`resourceArn` that names no automation rule of this service, i.e. for `GetAutomationRule`, `UpdateAutomationRule`, `DeleteAutomationRule`, `TagResource`, `UntagResource` and `ListTagsForResource` — passes a hand-written BARE name, `const ACCESS_DENIED_CODE: &str = "AccessDeniedException"`, into that same argument, under a doc comment claiming the "same envelope (`__type` + `message`, …) a handler-raised `AccessDeniedException` goes out in, so a refusal taken here and one taken in a handler are indistinguishable on the wire".

So by the sibling file's own statement of what this service's wire carries in the discriminator, the gate's 403 carries `"__type": "AccessDeniedException"` where the same modelled `AccessDeniedException` raised inside a handler (`crate::ops::create_automation_rule::access_denied`, `crate::ops::start_automation_event::access_denied`, `crate::ops::rollback_automation_event::access_denied`) carries the namespaced id — a client that matches the discriminator literally sees two different classes for one modelled error. No existing test pins the bare form: every suite that reads this answer reduces the value with `shape_named` first, so both spellings pass today.

This is distinct from the two earlier (now fixed) GetAutomationRule error-response gaps, which were about the handler docs claiming a 400 for a malformed ARN and about the gate's ARN check skipping the rule-id character class; neither touched the class spelling the gate writes.

## Evidence

Site 1 — the absolute shape id, with the claim about what this service's wire carries, services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/service/unreadable_request.rs:207-219:

  "// The class is named by the shape's OWN id, read off the schema rather than written out
   // here, which is the id this service's wire carries in the discriminator; the envelope,
   // the media type and the protocol marker are the serving protocol's, so this refusal is
   // indistinguishable on the wire from the same error raised by a handler.
   protocol
       .serialize_error(
           &refusal,
           &crate::ops::types::SCHEMA_INVALID_PARAMETER_VALUE_EXCEPTION,
           &crate::ops::types::SCHEMA_INVALID_PARAMETER_VALUE_EXCEPTION
               .shape_id()
               .to_string(),
           UNREADABLE_REQUEST_STATUS,
       )"

and the crate's own test pinning that discriminator in full, tests/all/unreadable_request_body.rs:44-45 and :86-98:

  `const UNREADABLE_BODY_SHAPE_ID: &str = "com.amazonaws.computeoptimizerautomation#InvalidParameterValueException";`
  "/// Assert one answer is the refusal of a body the wire could not read: the
   /// status, the modelled class named in full, and the fixed sentence."
  `let named = body.get("__type")...; assert_eq!(named, UNREADABLE_BODY_SHAPE_ID, "case {case:?}: expected the modelled class named in full, got {named:?} in {body}");`

Site 2 — the bare name into the same argument, with the same indistinguishability claim, src/service.rs:70-77:

  "/// The error code and HTTP status a request naming a resource the caller is not
   /// authorized for is answered with.
   ///
   /// `AccessDeniedException` is a service-common error of every operation of this
   /// service, `@error(\"client\")` at `@httpError 403`"
  `const ACCESS_DENIED_CODE: &str = "AccessDeniedException";`

src/service.rs:141-144:

  "/// The 403 for `req`, rendered through this service's own protocol — the
   /// same envelope (`__type` + `message`, and the same error-type header) a
   /// handler-raised `AccessDeniedException` goes out in, so a refusal taken
   /// here and one taken in a handler are indistinguishable on the wire."

src/service.rs:178-185:

  `wire.protocol()
       .serialize_error(
           &denial,
           &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
           ACCESS_DENIED_CODE,
           ACCESS_DENIED_STATUS,
       )`

The handler-raised counterpart the claim is measured against, src/ops/create_automation_rule.rs:455-460:

  `fn access_denied() -> CreateAutomationRuleError {
       CreateAutomationRuleErrorModeled::AccessDeniedException(AccessDeniedException {
           message: Some(crate::state::ACCESS_DENIED_MESSAGE.into()),
       })
       .into()
   }`

Test coverage that does NOT pin the spelling (so both forms pass today): tests/all/automation_rule_lifecycle.rs:188-193 — "/// The awsJson error code an error body carries in `__type`." / `shape_named(body.get("__type")...)`, and tests/all/denial_in_every_wire_protocol.rs:130-135 — `let (named, message) = cbor_envelope(&body); (shape_named(&named).to_string(), message)`, both of which reduce the value to the bare shape name before asserting `"AccessDeniedException"` at denial_in_every_wire_protocol.rs:256-261.

## Steps to Reproduce

1. POST / with `X-Amz-Target: ComputeOptimizerAutomationService.GetAutomationRule` and body `{"ruleArn":"not-an-arn"}` — the string names no automation rule, so `Service::override_operation` routes it to `DenyUnauthorizedResource` (src/service.rs:333-335).
2. Read the raw `__type` of the 403 body WITHOUT reducing it with `shape_named`: it is `"AccessDeniedException"`, the bare constant from src/service.rs:76.
3. POST / with `X-Amz-Target: ComputeOptimizerAutomationService.CreateAutomationRule` for an OrganizationRule scoped to an unassociated account, so the handler raises the same modelled `AccessDeniedException` (src/ops/create_automation_rule.rs:360-366, 455-460).
4. Read the raw `__type` of that 403 body: per the sibling file's own statement of what "this service's wire carries in the discriminator" (src/service/unreadable_request.rs:207-209), and as pinned for the restated class by tests/all/unreadable_request_body.rs:95-98, it is the namespaced `com.amazonaws.computeoptimizerautomation#AccessDeniedException`.
5. Observe the two spellings differ, contradicting src/service.rs:141-144 ("indistinguishable on the wire"). Repeat over the other five gated operations (`UpdateAutomationRule`, `DeleteAutomationRule`, `TagResource`, `UntagResource`, `ListTagsForResource`, src/service.rs:90-97) and over rpcv2Cbor: the same seam answers all of them.
