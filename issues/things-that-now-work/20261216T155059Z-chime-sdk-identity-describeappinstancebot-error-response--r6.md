Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 2a3905b5b8c2c77052845a40bd4284e909a3ab15

# DescribeAppInstanceBot answers an absent bot with 403 and never serves the modelled NotFoundException (404)

_Filed: 2026-12-16T15:50:59Z_
_Operation: DescribeAppInstanceBot | Class: error-response_

> _Note: this issue was identified against the code base at commit `2a3905b5b8c2c77052845a40bd4284e909a3ab15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DescribeAppInstanceBot` is the ONE operation of this model that declares `NotFoundException` (HTTP 404), whose documented trigger is a resource in the request that does not exist. The handler never constructs that variant: every `AppInstanceBotArn` the store resolves no bot under — including a bot id that was simply never minted under a LIVE parent `AppInstance` — is answered with `ForbiddenException` (403) carrying the service's fixed forbidden sentence, so the only absence shape in the whole model is dead.

The crate itself states the rule the other way round. `src/state/unresolved_arn.rs` says an ARN nothing ever carried is "an ABSENCE, reported through the most specific absence shape the SERVING operation's own model declares — the modelled `NotFoundException` (HTTP 404) where it declares one, else the modelled `BadRequestException` (HTTP 400)", and exports `unresolved_arn_decision` precisely "for a handler whose OWN model declares a more specific shape". No handler in the crate calls that entry point (the only caller is `unresolved_arn_refusal` itself, unresolved_arn.rs:241), because the one handler that could is this one — and it opts out. The result is that the 404 arm of the crate's own stated rule can never be reached by any request.

The fix is for the absent-bot case (`UnresolvedClass::Absence`) to be reported through this operation's modelled `NotFoundException` with the `NotFound` code and the crate's absent-resource sentence, leaving the deleted-parent case (`UnresolvedClass::Forbidden`) as the 403 it already is — i.e. exactly what `unresolved_arn_decision` was written for.

## Evidence

MODEL — `smithy_query(query="operation", operation="DescribeAppInstanceBot")` lists `{"shape": "NotFoundException", "errorKind": "client", "httpError": 404}` for this operation and for no other in the service (`smithy_query(query="digest")` shows `"DescribeAppInstanceBot": {... "errors": ["NotFoundException"] ...}` as the only operation with that error). `smithy_query(query="doc", shape="NotFoundException")` gives the trigger verbatim: "One or more of the resources in the request does not exist in the system."

HANDLER — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/describe_app_instance_bot.rs:184-186:
```
        let Some(record) = state.bot(&input.app_instance_bot_arn) else {
            return Err(unresolved_bot_refusal().into());
        };
```
and describe_app_instance_bot.rs:139-144, which is the only refusal this read builds:
```
fn unresolved_bot_refusal() -> DescribeAppInstanceBotErrorModeled {
    DescribeAppInstanceBotErrorModeled::ForbiddenException(ForbiddenException {
        code: Some(crate::state::FORBIDDEN_CODE.to_string()),
        message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()),
    })
```
The handler's own comment admits the gap, describe_app_instance_bot.rs:180-183: "The modelled `NotFoundException` (HTTP 404) this operation / alone declares is therefore a shape it never serves: declaring an error shape is / permission to serve it, not a requirement."

CRATE RULE — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:27-33: "Nothing this service holds ever carried the ARN, which is a request naming an ABSENT resource. The absence is reported through the most specific absence shape the SERVING operation's own model declares — the modelled `NotFoundException` (HTTP 404) where it declares one, else the modelled `BadRequestException` (HTTP 400) — identified by the `NotFound` code"; unresolved_arn.rs:38-41: "a handler whose model declares a more specific absence shape may read the decision itself ([`unresolved_arn_decision`]) and report that class through its own shape." `grep -n unresolved_arn_decision` over the crate shows no handler call site at all.

TEST COVERAGE — tests/all/app_instance_bot_description.rs:17-18 and :1850 pin the current answer ("The modelled `NotFoundException` (404) this operation alone declares is a shape it never serves"), and define `const ABSENCE_SHAPE_404: &str = "NotFoundException";` (app_instance_bot_description.rs:1820) only to assert it is never on the wire; tests/all/token_reuse_and_deleted_refusals.rs:1670-1676 carries the same constant. The stated reason there — that this read "DISCLOSES nothing about a bot it does not hold" — is the claim the model's own 404 declaration on exactly this operation contradicts; those rows have to move with the fix.

## Steps to Reproduce

1. CreateAppInstance (POST /app-instances) and note the AppInstanceArn — the parent stays LIVE for the whole scenario.
2. GET /app-instance-bots/<AppInstanceArn>%2Fbot%2F00000000-0000-4000-8000-000000000000 — an AppInstanceBotArn under that live instance that no CreateAppInstanceBot ever minted.
3. Observe HTTP 403 with x-amzn-errortype ForbiddenException, Code "Forbidden", Message "You are not allowed to make this request."
4. Expected per the model: the operation's own modelled NotFoundException (HTTP 404), Code "NotFound", the crate's absent-resource sentence — the shape whose documented trigger is "One or more of the resources in the request does not exist in the system." and the only operation in this service that declares it.
5. Confirm the 404 branch is unreachable crate-wide: grep -n 'unresolved_arn_decision' src/ — the only call is inside unresolved_arn_refusal (unresolved_arn.rs:241), so no handler ever reports UnresolvedClass::Absence through a 404 shape.
