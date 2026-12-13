Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key
Issue-Key: apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected|run#12|AssertionError|assert text == (
Issue-Key: apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key|run#13|AssertionError|assert text == (
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway REQUEST-authorizer denial body omits ' in an identity-based policy' (secret-key authorizer, 2 checks)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: the explicit-deny 403 body served by the execute-api front door is truncated, so both the wrong-key and post-rotation stale-key refusals carry the wrong message.
AWS: recorded behavior only — the execute-api data plane has no Smithy model. When a REQUEST Lambda authorizer returns a policy denying the invoked methodArn (here because the x-app-key header does not match the value held in Secrets Manager, either a wrong key or a key that was valid before rotation), API Gateway answers HTTP 403 with exactly this fixed text, with no request-derived parts: {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}.
Emulator: answers 403 with {"Message":"User is not authorized to access this resource with an explicit deny"} — the fixed trailing text ' in an identity-based policy' is missing. The 403 status itself is correct in both checks.
Why: a client cannot distinguish this refusal class from the other API Gateway 403 texts, so rotation-sensitive clients and tests that assert AWS's wording (the only signal that the authorizer denied explicitly) break against the emulator.
Fix: the execute-api front door's authorizer-refusal serializer, where the 403 body is rendered after policy evaluation. The same truncation is filed separately under the apigateway__lambda and apigateway__cloudwatch__lambda headings, which is the same component.
Traces: apigateway__lambda__secretsmanager.apigw-request-authorizer-wrong-secrets-manager-key-rejected and apigateway__lambda__secretsmanager.apigw-request-authorizer-secret-rotation-changes-accepted-key.

## Evidence
apigw-request-authorizer-wrong-secrets-manager-key-rejected (check line 81) — AssertionError: unexpected 403 body for the wrong key: '{"Message":"User is not authorized to access this resource with an explicit deny"}'.
apigw-request-authorizer-secret-rotation-changes-accepted-key (check line 86) — AssertionError: unexpected 403 body for the stale key: same emulator body. Both checks assert the body equals '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'.

## Resolution

Cause 1 of 1 — FIXED, and now pinned at the configuration these two checks drive.

The rule: a request to a deployed method whose `authorizationType` is `CUSTOM` is decided by the
policy the Lambda function of its `Authorizer` returned for THAT request, evaluated against the ARN
of the method addressed — so where the function reads another service's current state, every
request is decided against that state as it stands when the function runs. A document whose `Deny`
matches the method is refused `403` through the `ACCESS_DENIED` gateway response, whose body is the
gateway's own fixed sentence for the class IN FULL — `User is not authorized to access this resource
with an explicit deny in an identity-based policy` — with no part of the request in it and nothing
appended. The clause names the IDENTITY-BASED class because an authorizer "returns an IAM policy"
carrying no `Principal` of its own, so the document is evaluated as one of that class.

The clause is served:
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke/custom_authorizer.rs`
states the sentence (`NOT_AUTHORIZED_MESSAGE`) and the one clause that closes it
(`EXPLICIT_DENY_CLAUSE`, `service_common::iam_authorization::IDENTITY_POLICY_EXPLICIT_DENY`), and
`decided` closes the sentence with it exactly when the evaluation matched a `Deny` — so both of this
issue's checks replay green on this build. The same truncation filed under the `apigateway__lambda`
and `apigateway__cloudwatch__lambda` headings was the same component and is closed too.

Added for this report, because it is the dimension no suite reached — an authorizer whose decision
is a function of a value ANOTHER service holds, read across writes to it:

* `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_request_authorizer_decides_from_a_secret_value.rs`
  — one `REQUEST` authorizer over a stage, whose function reads the account's secret on every run.
  Ten requests over three beats of the secret's life (the value the create staked, and the two
  values later writes stake, each demoting the version `AWSCURRENT` was on to `AWSPREVIOUS`, read
  back through Secrets Manager's own `GetSecretValue` before the beat's requests run) span what the
  rule generalises over: the held key, the key that was accepted until the last write, the key two
  writes back, a key no version ever held, the held key truncated and the held key upper-cased. Each
  refused row asserts the body BYTES exactly — the whole sentence, nothing appended — and the
  absence of every fragment of the other `403` classes; each admitted row asserts the integration's
  own body, so no row's refusal can be the gate failing open.

## Steps to Reproduce
1. Create a secret in Secrets Manager holding an API key; deploy a REST stage whose REQUEST Lambda authorizer allows only when header x-app-key equals the secret's current value and otherwise returns a Deny policy.
2. GET /secure with a wrong key -> 403 whose body omits ' in an identity-based policy'.
3. Rotate the secret and GET /secure with the now-stale key -> same truncated 403 body.
