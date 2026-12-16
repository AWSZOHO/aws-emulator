Issue-Source: trace-sweep-divergence
Issue-Trace: s3control-storage-lens-get-config-id-sixty-four-accepted-sixty-five-refused
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3control-storage-lens-get-config-id-sixty-four-accepted-sixty-five-refused s3control-storage-lens-get-config-id-and-account-id-pattern-edges storage-lens-put-config-id-of-sixty-five-characters-refused storage-lens-tagging-read-config-id-length-edge storage-lens-tagging-write-config-id-length-edge storage-lens-untag-config-id-of-sixty-five-characters-refused
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|GetStorageLensConfiguration|4xx->4xx|$.ErrorResponse
Issue-Key: s3control|PutStorageLensConfiguration|4xx->4xx|$.ErrorResponse
Issue-Key: s3control|GetStorageLensConfigurationTagging|4xx->4xx|$.ErrorResponse
Issue-Key: s3control|PutStorageLensConfigurationTagging|4xx->4xx|$.ErrorResponse
Issue-Key: s3control|DeleteStorageLensConfigurationTagging|4xx->4xx|$.ErrorResponse
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 5992addd8e58f0c1865e43f00a9b3719b3ebfefa

# s3control error responses on Storage Lens routes carry no ErrorResponse XML body

> _Note: this issue was identified against the code base at commit `5992addd8e58f0c1865e43f00a9b3719b3ebfefa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetStorageLensConfiguration

## Description
Every S3 Control error response is a REST-XML `<ErrorResponse>` document carrying `<Error><Code>`, `<Error><Message>`, any error-specific members, plus `<RequestId>` and `<HostId>`. On the Storage Lens routes the emulator returns the right HTTP status but NO response body at all: the replay finds `$.ErrorResponse` missing. An SDK therefore has a 4xx with nothing to deserialize and reports an unmodeled/opaque service error with no code and no message. This bundle collects 6 causes, all the same fault — the error serializer is not invoked on the Storage Lens route family.

Cause 1 of 6: GetStorageLensConfiguration with a ConfigId one character past the modeled maximum.
AWS: Smithy: GetStorageLensConfiguration uri /v20180820/storagelens/{ConfigId}, ConfigId @httpLabel @length(min 1, max 64) @pattern ^[a-zA-Z0-9\-\_]+$; the service models no errors (errors: []), so the error contract is recorded behavior only. Recording: 400 with body `<ErrorResponse><Error><Code>InvalidURI</Code><Message>Couldn't parse the specified URI.</Message><URI>storagelens/<the config id from the path></URI></Error><RequestId>...</RequestId><HostId>...</HostId></ErrorResponse>`. Fixed text: the code `InvalidURI` and the message "Couldn't parse the specified URI."; variable: the `<URI>` member (the resource-relative path from the request) and the per-run RequestId/HostId.
Emulator: 400 with an empty body — no `<ErrorResponse>` element, so no Code, no Message, no URI.
Why: the client gets a status with no error code at all, so it can neither branch on `InvalidURI` nor surface a message; retry classifiers that key on the code treat it as unknown.
Fix: the s3control REST-XML error serializer must be applied to the Storage Lens route handlers' error path.
Traces: s3control-storage-lens-get-config-id-sixty-four-accepted-sixty-five-refused#task#3

Cause 2 of 6: GetStorageLensConfiguration under an account-id that is not the caller's.
AWS: same operation; AccountId is @httpHeader x-amz-account-id and a @hostLabel, @pattern ^\d{12}$. Recorded behavior only: 403 with body `<ErrorResponse><Error><Code>AccessDenied</Code><Message>Access Denied</Message><AccountId><the account id from the request></AccountId></Error><RequestId/><HostId/></ErrorResponse>`. Fixed text: `AccessDenied` / "Access Denied"; variable: the `<AccountId>` member, taken from the request.
Emulator: 403 with no body at all.
Why: an authorization failure arrives with no code and no AccountId, so a client cannot tell an access denial from any other 403 and loses the account the denial names.
Fix: same error serializer on the Storage Lens route; the AccessDenied shape must carry its `AccountId` member.
Traces: s3control-storage-lens-get-config-id-and-account-id-pattern-edges#task#4

Cause 3 of 6: PutStorageLensConfiguration with a ConfigId past the modeled maximum.
AWS: Smithy: PutStorageLensConfiguration binds ConfigId as an @httpLabel with the same length/pattern constraints as GetStorageLensConfiguration; no modeled errors. Recorded behavior only: 400, `InvalidURI`, "Couldn't parse the specified URI.", `<URI>` = `storagelens/<config id>`.
Emulator: 400 with no body.
Why/Fix: as cause 1, on the write route.
Traces: storage-lens-put-config-id-of-sixty-five-characters-refused#task#1

Cause 4 of 6: GetStorageLensConfigurationTagging with a ConfigId past the modeled maximum.
AWS: Smithy: uri /v20180820/storagelens/{ConfigId}/tagging, ConfigId @httpLabel; no modeled errors. Recorded behavior only: 400, `InvalidURI`, "Couldn't parse the specified URI.", `<URI>` = `storagelens/<config id>/tagging`.
Emulator: 400 with no body.
Why/Fix: as cause 1, on the tagging read route.
Traces: storage-lens-tagging-read-config-id-length-edge#task#3

Cause 5 of 6: PutStorageLensConfigurationTagging with a ConfigId past the modeled maximum.
AWS: as cause 4 on the tagging write route. Recorded behavior only: 400, `InvalidURI`, "Couldn't parse the specified URI.", `<URI>` = `storagelens/<config id>/tagging`.
Emulator: 400 with no body.
Why/Fix: as cause 1.
Traces: storage-lens-tagging-write-config-id-length-edge#task#2

Cause 6 of 6: DeleteStorageLensConfigurationTagging with a ConfigId past the modeled maximum.
AWS: as cause 4 on the tagging delete route. Recorded behavior only: 400, `InvalidURI`, "Couldn't parse the specified URI.", `<URI>` = `storagelens/<config id>/tagging`.
Emulator: 400 with no body.
Why/Fix: as cause 1.
Traces: storage-lens-untag-config-id-of-sixty-five-characters-refused#task#2

Note: the `<URI>` member must be the resource-relative URI (no `/v20180820` stage prefix) — the sibling issue on the access-point routes shows the emulator getting that part wrong where it does emit a body.

## Evidence
Replay of trace set simparity-wire-aws-v1, 6 clusters, all service=s3control, all reporting `$.ErrorResponse: missing (expected {...}, got None)` — correct status, absent body.
1) s3control-storage-lens-get-config-id-sixty-four-accepted-sixty-five-refused#task#3: expected 400 body {'Error': {'Code': 'InvalidURI', 'Message': "Couldn't parse the specified URI.", 'URI': 'storagelens/<65-char config id>'}, 'RequestId': <shaped>, 'HostId': <shaped>}; got no body.
2) s3control-storage-lens-get-config-id-and-account-id-pattern-edges#task#4: expected 403 body {'Error': {'Code': 'AccessDenied', 'Message': 'Access Denied', 'AccountId': '<request account id>'}}; got 403 with no body.
3) storage-lens-put-config-id-of-sixty-five-characters-refused#task#1: expected 400 InvalidURI / URI 'storagelens/<config id>'; got no body.
4) storage-lens-tagging-read-config-id-length-edge#task#3: expected 400 InvalidURI / URI 'storagelens/<config id>/tagging'; got no body.
5) storage-lens-tagging-write-config-id-length-edge#task#2: expected 400 InvalidURI / URI 'storagelens/<config id>/tagging'; got no body.
6) storage-lens-untag-config-id-of-sixty-five-characters-refused#task#2: expected 400 InvalidURI / URI 'storagelens/<config id>/tagging'; got no body.

## Steps to Reproduce
1. Boot the emulator and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Fixture s3control-storage-lens-get-config-id-sixty-four-accepted-sixty-five-refused, step task#3: GET /v20180820/storagelens/<65-character config id> on the {AccountId}. host. Observe a 400 with a zero-length body instead of the <ErrorResponse> document.
3. Fixture s3control-storage-lens-get-config-id-and-account-id-pattern-edges, step task#4: same GET under a non-caller account id. Observe a 403 with no body.
4. Repeat for the write/tagging routes: storage-lens-put-config-id-of-sixty-five-characters-refused#task#1, storage-lens-tagging-read-config-id-length-edge#task#3, storage-lens-tagging-write-config-id-length-edge#task#2, storage-lens-untag-config-id-of-sixty-five-characters-refused#task#2.
