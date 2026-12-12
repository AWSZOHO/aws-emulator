Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals|run#25|AssertionError|assert unsigned == (403, None, '{"message":"Missing Authentication Token"}\n'), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 99b65e94ad8b38e621a01dbf6c630db673c86240

# apigateway execute-api: the default MISSING_AUTHENTICATION_TOKEN 403 body is served without the trailing newline AWS sends

> _Note: this issue was identified against the code base at commit `99b65e94ad8b38e621a01dbf6c630db673c86240`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: an unsigned request to a method whose authorizationType is AWS_IAM is refused with the default MISSING_AUTHENTICATION_TOKEN gateway response, and the emulator serves that default body without the terminating newline byte AWS sends.

AWS: recorded behavior only — the Smithy model of the API Gateway control plane says nothing about execute-api response bodies (there is no modelled shape for a gateway response body). The recording shows that a request carrying no Authorization header against an AWS_IAM-protected method is answered HTTP 403 with no customized header and the body `{"message":"Missing Authentication Token"}` followed by a single `\n`. The fixed text is the whole JSON document `{"message":"Missing Authentication Token"}` plus the terminating `\n`; there are no request- or state-derived values in it. The same recording shows a CUSTOMIZED gateway response (a PutGatewayResponse-supplied responseTemplate for ACCESS_DENIED / INVALID_SIGNATURE) rendered with NO trailing newline — so the newline belongs to the service's own DEFAULT body, not to every execute-api body.

Emulator: the same unsigned call answers `(403, no x-refusal header, '{"message":"Missing Authentication Token"}')` — correct status, correct header absence, correct JSON, but the body is one byte short: the terminating `\n` is missing. In the same replay the customized ACCESS_DENIED (451) and INVALID_SIGNATURE (401) bodies matched exactly, so only the default-body rendering diverges.

Why: a client that compares the refusal body byte-for-byte, hashes it, or appends to it (shells, HTTP recorders, contract tests, SDK body assertions) sees a body AWS never sent. Because the divergence is per-response-type, a client cannot normalise it away: customized bodies must stay newline-free while this default body must end in a newline.

Note on an adjacent open issue: 20261211T214813Z-apigateway-2-causes-every-execute-api-gateway-response.md (open) reports the opposite direction — bodies served WITH a trailing newline where AWS sends none — and several sibling issues (20261211T214931Z-*) repeat it for other response types. This cause is the complement of those and must not be closed by a blanket strip of trailing newlines from execute-api bodies: the DEFAULT MISSING_AUTHENTICATION_TOKEN body is one AWS does terminate with `\n`. The distinction is default-body vs. customized-template rendering, per response type.

Fix: the execute-api gateway-response serializer's default-body rendering for MISSING_AUTHENTICATION_TOKEN (the default-body table, not the responseTemplates path, which is already correct).

Traces: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals (the four preceding assertions in the same check — the 200s, the 451 ACCESS_DENIED and both 401 INVALID_SIGNATURE refusals — all pass; only the default 403 body assertion fails).

## Evidence
Check apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals, line 171:

    assert unsigned == (403, None, '{"message":"Missing Authentication Token"}\n')
    AssertionError: an unsigned call to the AWS_IAM method answered (403, None, '{"message":"Missing Authentication Token"}')

Expected: status 403, no `x-refusal` header, body `{"message":"Missing Authentication Token"}\n` (trailing newline present).
Actual:   status 403, no `x-refusal` header, body `{"message":"Missing Authentication Token"}` (trailing newline absent).

Passing assertions in the same replay (so they are the contrast, not the defect): customized ACCESS_DENIED -> (451, 'access_denied', '{"refusal":"access_denied","type":"ACCESS_DENIED"}') and customized INVALID_SIGNATURE -> (401, 'invalid_signature', '{"refusal":"invalid_signature","type":"INVALID_SIGNATURE"}'), both with NO trailing newline.

## Steps to Reproduce
1. CreateRestApi (REGIONAL), set a resource policy allowing execute-api:Invoke on <api arn>/* and denying it on <api arn>/*/GET/sealed.
2. Create three MOCK-integrated GET resources: /open (authorizationType NONE), /sealed (NONE), /signed (authorizationType AWS_IAM).
3. PutGatewayResponse for ACCESS_DENIED (451), INVALID_SIGNATURE (401) and EXPIRED_TOKEN (419), each with responseParameters gatewayresponse.header.x-refusal and an application/json responseTemplate.
4. CreateDeployment to a stage and wait until /open and /signed serve 200.
5. GET <stage url>/signed with NO Authorization header.
6. Compare the response body byte-for-byte: AWS returns `{"message":"Missing Authentication Token"}\n`; the emulator returns the same JSON with no terminating newline.
