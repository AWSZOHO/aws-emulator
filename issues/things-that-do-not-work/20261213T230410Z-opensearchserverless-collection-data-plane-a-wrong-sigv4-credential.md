Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchserverless.collection-endpoint-requires-aoss-sigv4-service-name
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: opensearchserverless.collection-endpoint-requires-aoss-sigv4-service-name|run#22|AssertionError|assert refused_type == "forbidden", (
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: f1240dba0e63895d076a2ad2c6d7a35edc0c6034

# opensearchserverless collection data-plane: a wrong SigV4 credential scope is refused with an STS-style 'security token ... is invalid' body instead of aoss's front-door error envelope

> _Note: this issue was identified against the code base at commit `f1240dba0e63895d076a2ad2c6d7a35edc0c6034`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CollectionDataPlaneRequest

## Description
Cause 1 of 1: the HTTP endpoint published as a collection's `collectionEndpoint` returns the wrong 403 response BODY when a signed data-plane request carries the wrong SigV4 signing-service scope (`es` instead of `aoss`).

AWS: recorded behavior only — the OpenSearch Serverless Smithy model (sdkId OpenSearchServerless) models only the control plane (CreateCollection/BatchGetCollection/CreateAccessPolicy/...); the collection's OpenSearch HTTP endpoint is not a modelled operation, so its wire shape comes from the recording. The recording shows that endpoint rejecting a request whose credential scope names a service other than `aoss` with the generic aoss front-door 403, an OpenSearch-style JSON error envelope: HTTP 403 with a body carrying a top-level `status` of 403 and an `error` object whose `type` is `Forbidden` and whose `reason` is `403 Forbidden` — i.e. `{"status":403,"error":{"type":"Forbidden","reason":"403 Forbidden"}}`. Fixed text: the member names `status`/`error`/`type`/`reason` and the values `Forbidden` and `403 Forbidden`; there are no request- or state-derived variable parts in this particular envelope. The envelope matters because it is the DISCRIMINATOR between the front-door credential-scope refusal (`error.type` = `Forbidden`) and OpenSearch's own permission layer, which always names itself `security_exception`.

Emulator: the same request (same identity — an assumed role holding `aoss:APIAccessAll` scoped to the collection, same matching data access policy, same method/URL/body, same `x-amz-content-sha256`, only the signing scope changed to `es`) is refused with HTTP 403 — the status is correct — but the body is an STS/query-protocol style payload with no `error` object at all: `{"message": "The security token included in the request is invalid."}`. The replayed assertion reports `error.type` as `None` for that body. The positive legs of the same check pass (the identical request signed `aoss` is accepted, the document lands and reads back), so the credential-scope check itself fires; only its rendering diverges.

Why: a client cannot tell an aoss front-door refusal from an OpenSearch authorization refusal. SDKs and OpenSearch clients parse `error.type`/`error.reason` out of the data-plane body and branch on it (retry/re-sign vs. surface a permission error to the operator); against the emulator they see no `error` member, so the branch falls through to a generic failure and the message wrongly tells the operator their session token is invalid/expired — prompting credential refresh instead of fixing the signing scope. Any error-handling path that distinguishes `Forbidden` from `security_exception` is untestable against the emulator.

Fix: the collection data-plane front door's SigV4 rejection renderer in the opensearchserverless service — the component that authenticates requests to the published `collectionEndpoint` must emit aoss's OpenSearch-shaped 403 envelope (`status` + `error.type`=`Forbidden` + `error.reason`=`403 Forbidden`) for credential-scope/front-door refusals, rather than reusing the shared AWS query/JSON error serializer that produces `{"message": "The security token included in the request is invalid."}`. Reserve `security_exception` for the OpenSearch permission layer.

Traces: see trace_ids.

No open issue covers this: the existing SigV4-rendering issues are for other services (20261211T133019Z-apigatewayv2-execute-api-sigv4-refusals-are-rendered-with.md, 20261127T214652Z-apigateway-7-net-new-execute-api-causes-sigv4.md, 20261028T105230Z-s3-8-net-new-root-causes-in-the.md), and the open opensearchserverless issues cover UpdateIndex validation and CloudFormation resource types.

## Evidence
Check: opensearchserverless.collection-endpoint-requires-aoss-sigv4-service-name (verdict: mismatch).

Expected (AWS, from the recording): HTTP 403 with body `{"status":403,"error":{"type":"Forbidden","reason":"403 Forbidden"}}` — `error.type` lowercases to `forbidden`.

Actual (emulator): HTTP 403 with body `{"message": "The security token included in the request is invalid."}` — no `error` member, so `error.type` is absent (`None`).

Assertion text from the replay:
  AssertionError: expected the 403 body's error.type to be aoss's generic front-door rejection ('forbidden' -- the SigV4 credential-scope check, which this request is ALREADY known to pass every other prerequisite for: same identity, same data access policy, same x-amz-content-sha256 discipline as the accepted aoss-signed write above), not OpenSearch's own permission-layer 'security_exception', got None for body {'message': 'The security token included in the request is invalid.'}

Control legs that PASSED in the same check, proving this is only a rendering divergence and not a missing data plane: the aoss-signed `PUT <index>/_doc/allowed` was accepted (200/201) and read back with `_source.field == "signed-with-aoss"`; the es-signed write was correctly refused with HTTP 403 and its document never landed.

## Steps to Reproduce
1. CreateCollection(name=<name>, type=SEARCH, encryptionConfig={aWSOwnedKey:true}) and wait for ACTIVE; note `collectionEndpoint` from BatchGetCollection.
2. Create an encryption policy and a data access policy granting a throwaway IAM role full index/collection permissions on <name>; attach `aoss:APIAccessAll` for `arn:aws:aoss:<region>:<account>:collection/<collection-id>` to that role; AssumeRole it.
3. With the assumed-role credentials, SigV4-sign `PUT <collectionEndpoint>/<index>/_doc/allowed` with body `{"field":"signed-with-aoss"}`, signing service name `aoss`, including `x-amz-content-sha256`. It is accepted (200/201) — positive control.
4. Re-issue the byte-identical request to `<collectionEndpoint>/<index>/_doc/scoped-es` but sign it with signing service name `es` (everything else unchanged).
5. Observe the 403 response body. Expected: `{"status":403,"error":{"type":"Forbidden","reason":"403 Forbidden"}}`. Observed: `{"message":"The security token included in the request is invalid."}`.
