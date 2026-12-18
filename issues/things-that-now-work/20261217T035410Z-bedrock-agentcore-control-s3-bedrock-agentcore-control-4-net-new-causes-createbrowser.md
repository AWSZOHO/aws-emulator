Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__s3.create-browser-managed-policy-object-not-uploaded-rejected bedrock-agentcore-control__s3.create-browser-recording-to-absent-bucket-rejected bedrock-agentcore-control__s3.browser-recording-prefix-outside-role-write-grant-rejected bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded
Issue-Key: bedrock-agentcore-control__s3.create-browser-managed-policy-object-not-uploaded-rejected|run#11|AssertionError|raise AssertionError(f"CreateBrowser accepted the absent policy file s3://{bucket}/{key}")
Issue-Key: bedrock-agentcore-control__s3.create-browser-recording-to-absent-bucket-rejected|run#9|AssertionError|raise AssertionError(f"CreateBrowser accepted recording into absent bucket {bucket!r}")
Issue-Key: bedrock-agentcore-control__s3.browser-recording-prefix-outside-role-write-grant-rejected|run#20|AssertionError|assert _keys(s3, bucket, _GRANTED), f"nothing was written under the granted prefix {_GRANTED!r}"
Issue-Key: bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded|run#12|AssertionError|raise AssertionError(f"CreateGatewayTarget accepted the absent schema object {uri!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# bedrock-agentcore-control: 4 net-new causes — CreateBrowser/CreateGatewayTarget never validate their S3 inputs and recording never reaches the granted prefix

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBrowser

## Description
Four independent defects in the AgentCore control plane's handling of S3-backed inputs. All four are net-new; the related open issue 20261216T200854Z-bedrock-agentcore-bedrock-agentcore-cont-bedrock-agentcore-bedrock-agentcore-control-s3-5-net.md covers the bedrock-agentcore__bedrock-agentcore-control__s3 pairing, not these control-plane-only checks.

Cause 1 of 4: CreateBrowser accepts a managed-policy S3 object that does not exist.
AWS: recorded behavior only — CreateBrowser reads the managed enterprise-policy object at create time and refuses the call when the object is absent from the bucket, with a client-side refusal (ValidationException) naming the unreadable S3 location; no browser is created.
Emulator: returns 200 and creates the browser, with no read of the object at all.
Why: a caller that relies on create-time validation ships a browser whose policy file was never uploaded and only discovers it when a session starts (or never).
Fix: CreateBrowser's handler — the create-time read/validation of `browserConfiguration` managed-policy S3 locations.
Traces: bedrock-agentcore-control__s3.create-browser-managed-policy-object-not-uploaded-rejected.

Cause 2 of 4: CreateBrowser accepts a recording configuration pointing at a bucket that does not exist.
AWS: recorded behavior only — the recording destination bucket is resolved at create time and a non-existent bucket is refused; no browser is created.
Emulator: returns 200 and creates the browser naming an absent bucket.
Why: recordings silently go nowhere, and the caller has no refusal to act on.
Fix: CreateBrowser's handler — validation of `recording.s3Location`.
Traces: bedrock-agentcore-control__s3.create-browser-recording-to-absent-bucket-rejected.

Cause 3 of 4: browser recordings are never written under the prefix the execution role is granted.
AWS: recorded behavior only — a browser whose recording prefix lies inside the execution role's write grant has its recording objects delivered under that granted prefix; a prefix outside the grant is refused/undelivered.
Emulator: nothing is ever written under the granted prefix (`nothing was written under the granted prefix 'granted/'`), so the positive half of the grant boundary cannot be observed.
Why: a client cannot verify that recording reached S3 at all, and the IAM boundary around the recording prefix is unenforced in both directions.
Fix: the browser session recording writer and its execution-role authorization.
Traces: bedrock-agentcore-control__s3.browser-recording-prefix-outside-role-write-grant-rejected.

Cause 4 of 4: CreateGatewayTarget accepts an OpenAPI schema S3 URI whose object does not exist.
AWS: recorded behavior only — CreateGatewayTarget fetches the schema object when the target declares `s3://<bucket>/<key>` and refuses the call while the object is absent; the same request succeeds once the object is uploaded.
Emulator: returns 200 for the absent object.
Why: a gateway target is created with no schema behind it, so the tools it is supposed to expose never materialise and the failure surfaces far from the call that caused it.
Fix: CreateGatewayTarget's handler — the create-time fetch/validation of the target's S3 schema URI.
Traces: bedrock-agentcore-control__s3.gateway-target-openapi-schema-from-s3-object-rejected-until-uploaded.

## Evidence
Cause 1 — `AssertionError: CreateBrowser accepted the absent policy file s3://<bucket>/policies/managed.json`.
Cause 2 — `AssertionError: CreateBrowser accepted recording into absent bucket '<bucket>'`.
Cause 3 — `AssertionError: nothing was written under the granted prefix 'granted/'`.
Cause 4 — `AssertionError: CreateGatewayTarget accepted the absent schema object 's3://<bucket>/schemas/catalog.json'`.
(Bucket and key names above are per-run; the requirement is the refusal/delivery, not the literal name.)

## Steps to Reproduce
1. Create a bucket but do NOT upload `policies/managed.json`; call CreateBrowser with a MANAGED enterprise policy at that location — cause 1.
2. Call CreateBrowser with a recording s3Location naming a bucket that was never created — cause 2.
3. Create a browser whose recording prefix is `granted/` inside an execution role that may write only that prefix, start and stop a session, then list `granted/` — cause 3.
4. Call CreateGatewayTarget with an OpenAPI target whose schema is `s3://<bucket>/schemas/catalog.json` before uploading that key — cause 4.
