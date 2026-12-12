Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway: the Lambda-authorizer deny scenario still reaches no verdict (check killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: the deny path of a REST Lambda TOKEN authorizer, together with the CloudWatch Logs evidence that the backend was not invoked, never materialises.
AWS: recorded behavior only — in the recording the deployed stage refuses a request whose token is not 'allow-me' (the authorizer returns Effect: Deny) with a 403 AccessDeniedException at the gateway, the backend function is never invoked, and that absence is observable in the function's CloudWatch Logs stream; the positive control with token 'allow-me' is served 200. All of this completes inside the budget.
Emulator: 'Check timed out after 60.0s' — the scenario never converges, so neither the refusal nor the 'backend never ran' evidence is produced.
Why: a client sees a hang instead of AWS's refusal, and the security-relevant guarantee (a denied request never reaches the integration) cannot be observed at all.
Fix: the execute-api front door's TOKEN-authorizer deny path on a deployed stage and the log-delivery observability the check reads. The replay output gives no narrower diagnosis than 'no verdict within the budget'.
Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation. Open issue 20261107T191316Z-apigateway-lambda-logs-the-lambda-authorizer-deny-check.md describes the same scenario hanging but was not credited with this check's replay key by the suite, so this issue carries it.

## Evidence
Replay output for the check: 'Error: Check timed out after 60.0s' (check group 'overly-permissive', SERVICES = apigateway, lambda, logs). No assertion was reached: the emulator produced neither the 403 deny nor the CloudWatch Logs evidence the recording shows.

## Resolution

Cause 1 of 1 — FIXED as far as the emulator owns it, and pinned at the configuration this check
itself drives.

The rule: a request to a deployed method whose `authorizationType` is `CUSTOM` is decided, BEFORE
its integration is dispatched, by the policy the Lambda function of its `Authorizer` returned for
the value the request presented at the authorizer's `identitySource`, evaluated against the ARN of
the method addressed — and a `CreateAuthorizer` that states nothing for
`authorizerResultTtlInSeconds` has the documented default of 300 seconds in force, so that result is
HELD per presented value. An explicitly denying document therefore refuses the request `403` with
API Gateway's explicit-deny sentence and `AccessDeniedException` in `x-amzn-errortype` however many
times that value is presented, the method's integration is never performed for a refused request —
so the backing function's own log group does not exist at all while nothing has been admitted and
holds exactly one run per admitted request afterwards — while the AUTHORIZER's own function leaves
one run in its own group for every value it was asked about, which is what tells a refusal the
authorizer MADE from a request that never reached it.

That gate is
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`
(`custom_authorization` -> `invoke/custom_authorizer.rs::{obtained,decided}`), the holding is
`invoke/authorizer_cache.rs` keyed by the presented identity values, and each function's run reaches
CloudWatch Logs through
`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/execution/log_delivery.rs`. No
leg of this scenario is unserved or slow on this build: the whole scenario — two archived Python
functions, the api, the authorizer, the deployment, eight served invokes and the log reads — takes
2.2 s in process, and 3.5 s on the STARTED binary over TLS with that process's own request-signature
verification on.

Added for this report, because they are the two levels nothing pinned and the ones this check gets:

* `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_authorizer_held_default_result_ttl_spares_the_backend.rs`
  — every neighbouring suite disables caching with an explicit `0`, while a create that leaves the
  member out has the default 300 s in force. Eight beats over one wiring span what the rule
  generalises over: a deny obtained before anything has ever run, the same value again decided by
  the held result, a document allowing another method, nothing at the identity source, the allowed
  value obtained and then held, the held deny again once the backend's group holds two runs, and a
  value never presented before. Each beat asserts the answer, the authorizer function's own run
  count (so a held decision asks it nothing) and the backend's group — absent while nothing has been
  admitted, and exactly one line per admitted request afterwards.
* `core/router/tests/all/apigateway_started_token_authorizer_backend_log_group.rs` now also asserts
  the AUTHORIZER function's own run evidence beside the backend's absence, which is the evidence
  PAIR this check reads, over the started binary's own wire.

The wiring both halves are driven against is one function
(`stage_authorizer_deny_blocks_the_backend::deployed_with_result_ttl`) rather than a copy per TTL,
so no suite can disagree with another about the stage under test.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose recorded failure site is the check's fixed-window absence watch (`_stays_absent`, at
`time.sleep(interval_s)`) — a span the check sleeps out whatever this emulator answers, reached only
after the refusal ahead of it was served. The earlier reports carrying this same replay key are
`20261107T153156Z`, `20261113T100050Z`, `20261117T115022Z`, `20261124T223818Z`, `20261130T024358Z`,
`20261130T221842Z` and `20261205T191423Z`.

## Steps to Reproduce
1. Deploy a REST API stage with an AWS_PROXY Lambda integration behind a Lambda TOKEN authorizer that Allows only the token 'allow-me'.
2. GET the method with a non-matching token and then inspect the function's log group for any invocation record.
3. The scenario does not complete within 60 s — no refusal and no log evidence are ever available.
