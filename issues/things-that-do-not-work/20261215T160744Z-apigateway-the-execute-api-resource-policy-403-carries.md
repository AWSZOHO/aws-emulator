Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke|run#31|AssertionError|assert headers.get("x-amzn-ErrorType") == "AccessDeniedException", (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 6a619d85a5c62e4447350e4820719477b7bd53de

# apigateway: the execute-api resource-policy 403 carries no x-amzn-ErrorType: AccessDeniedException response header

> _Note: this issue was identified against the code base at commit `6a619d85a5c62e4447350e4820719477b7bd53de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: when a deployed REST stage refuses an anonymous invoke because the API's resource policy does not allow it, the 403 answer omits the response header `x-amzn-ErrorType: AccessDeniedException`.
Failing check id for this cause: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke.

AWS: recorded behavior only — the execute-api data plane is not modelled in Smithy (the apigateway model, com-amazonaws-apigateway-backplanecontrolservice, covers only the control plane; CreateRestApi.policy and UpdateRestApi's /policy patch are modelled, the gateway response is not). A REST API created with a resource policy that allows execute-api:Invoke only to the owning account refuses an unsigned (anonymous) request to a NONE-authorized method with HTTP 403, the JSON body {"Message": "User: anonymous is not authorized to perform: execute-api:Invoke on resource: <method arn> because no resource-based policy allows the execute-api:Invoke action"} — 'User: anonymous is not authorized to perform: execute-api:Invoke on resource: ' and ' because no resource-based policy allows the execute-api:Invoke action' are fixed text and the ARN between them is the invoked stage method's ARN with the account masked to its last four digits — AND the header `x-amzn-ErrorType: AccessDeniedException`, whose value is the fixed exception class name of this refusal class, not a per-run value.
Emulator: the status (403), the body key set ({"Message"} only), the fixed text and the masked method ARN are all correct — every assertion up to the header passes — but the answer carries no x-amzn-ErrorType header at all: 'AssertionError: refusal x-amzn-ErrorType was None'.
Why: x-amzn-ErrorType is how SDKs, API Gateway's own access logs and client error-handling middleware classify a gateway refusal without parsing prose; with the header absent a caller cannot distinguish an authorization refusal from any other 403 the front door can emit, and SDK/CLI error mapping falls back to an untyped failure. The same header is also missing on this front door's 500 answers, filed for a different heading as 20261108T011128Z-apigateway-dynamodb-iam-lambda-3-net-new-causes.md (a stage 500 with no x-amzn-ErrorType); that issue does not carry this check or the resource-policy 403 class.
Fix: the execute-api front door's gateway-response serializer for the resource-policy (AccessDenied) refusal — stamp x-amzn-ErrorType: AccessDeniedException on the 403 alongside the existing JSON body.
Traces: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke.

## Evidence
Behavioral suite, '### apigateway' (739/783): [mismatch] apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke — check line 134: `assert headers.get("x-amzn-ErrorType") == "AccessDeniedException"` -> 'AssertionError: refusal x-amzn-ErrorType was None'. Not marked 'ALREADY FILED' or 'OWNED by'.

Everything before that assertion passed, which pins the divergence to the header alone: the policy passed to CreateRestApi was stored and read back with 'execute-api:/*' expanded to arn:aws:execute-api:<region>:<account>:<api>/*; the stage answered 403 with a body whose only key is 'Message'; the message began with 'User: anonymous is not authorized to perform: execute-api:Invoke on resource: ', ended with ' because no resource-based policy allows the execute-api:Invoke action', and the ARN between them matched arn:aws:execute-api:<region>:********<4 digits>:<10-char api id>/live/GET/probe.

The api id, region and account digits are per-run values; the header name and its fixed value 'AccessDeniedException' are the requirement.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. CreateRestApi (REGIONAL) with policy = {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"execute-api:Invoke","Resource":"execute-api:/*"}]}.
3. Add GET /probe with authorizationType=NONE and a MOCK integration returning 200, then CreateDeployment stageName='live'.
4. GET https://<api>.execute-api.<region>.../live/probe with NO credentials. The answer is 403 with the correct {"Message": "User: anonymous is not authorized to perform: execute-api:Invoke on resource: <masked method arn> because no resource-based policy allows the execute-api:Invoke action"} body, but no x-amzn-ErrorType header; expected x-amzn-ErrorType: AccessDeniedException.
