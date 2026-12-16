Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone__lambda.account-pool-on-a-v1-domain-rejected
Issue-Key: datazone__lambda.account-pool-on-a-v1-domain-rejected|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# datazone__lambda: CreateAccountPool (and ListAccountPools) are accepted on a V1 DataZone domain instead of being refused with ValidationException "API not supported for domain version"

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccountPool

## Description
Cause 1 of 1: the account-pool API surface is not gated on the domain's version — CreateAccountPool creates a pool on a V1 (DataZone) domain, where AWS refuses the whole API family because account pools exist only on SageMaker Unified Studio (V2) domains.

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateAccountPool as POST /v2/domains/{domainIdentifier}/account-pools, HTTP 201, and ListAccountPools as GET /v2/domains/{domainIdentifier}/account-pools, HTTP 200; both bind ValidationException (client, httpError 400). Account pools are a V2-domain feature (https://docs.aws.amazon.com/sagemaker-unified-studio/latest/adminguide/account-pools-considerations.html), so the same request that creates a pool on a domain created with domainVersion=V2 is refused on a domain created with domainVersion=V1 with HTTP 400 ValidationException and the message "API not supported for domain version" — fixed text for this error class, interpolating nothing from the request. The same refusal applies to reading the family: ListAccountPools on a V1 domain answers the identical 400/ValidationException/message.

Emulator: answers HTTP 201 and stores the pool. The replay's CreateAccountPool against a V1 domain returned 201 with a pool id, resolutionStrategy MANUAL, the submitted customAccountPoolHandler accountSource and a domainUnitId — identical in shape to the V2 control call made earlier in the same check, i.e. the handler never consults the domain's domainVersion. Because the create is accepted, the check never reaches its ListAccountPools assertion, but that path is ungated for the same reason.

Why: a client is told a capability exists on a domain that cannot host it. An operator wiring a custom Lambda account-pool handler onto a V1 domain gets a 201 and a pool id that real AWS would never have minted, so the configuration appears complete and the divergence surfaces only later, against real AWS, as a 400. Code that branches on this refusal to decide whether a domain must be migrated to V2 takes the wrong branch, and the modeled ValidationException path for the whole account-pool family is unreachable.

Fix: the CreateAccountPool handler's validation — a domain-version gate that raises ValidationException (400) with that message before any state is written — and the same gate on the rest of the family's handlers that are V2-only (ListAccountPools at minimum; GetAccountPool/UpdateAccountPool/DeleteAccountPool share the constraint). The domain version is already recorded on the domain in the emulator's datazone state, so the gate is a read of that field.

No open issue covers this: the replay report marks the check neither ALREADY FILED nor OWNED, and no open datazone issue mentions account pools or the domain-version gate.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: datazone__lambda 0/1 (0%).

[mismatch] datazone__lambda.account-pool-on-a-v1-domain-rejected:
  check_datazone__lambda_account_pool_on_a_v1_domain_rejected.py:183 in run -> got = _refusal(lambda: dz.create_account_pool(...))
  line 56: raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
  AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'domainId': 'dzd_0mxqno1tu00007', 'name': 'handler pool 848e9dd749be', 'id': '0mxqno1u10000c', 'resolutionStrategy': 'MANUAL', 'accountSource': {'customAccountPoolHandler': {'lambdaFunctionArn': 'arn:aws:lambda:...:function:...', 'lambdaExecutionRoleArn': 'arn:aws:iam::...:role/...'}}, 'createdBy': ..., 'createdAt': ..., 'lastUpdatedAt': ..., 'domainUnitId': '0mxqno1tu0000b'}

The check asserts (lines 130-135):
  expected = ("ValidationException", "API not supported for domain version")
  got = _refusal(lambda: dz.create_account_pool(domainIdentifier=v1, name=pool_name, resolutionStrategy="MANUAL", accountSource=source))
  assert got == expected
  listing = _refusal(lambda: dz.list_account_pools(domainIdentifier=v1)); assert listing == expected
The identical CreateAccountPool request against the V2 domain earlier in the same check is expected to succeed (201) and does — so the only difference the emulator ignores is the domain's domainVersion. The ids, ARNs, names and timestamps above are per-run values.

Expected: HTTP 400, error code ValidationException, message 'API not supported for domain version', and nothing created. Actual: HTTP 201 with a stored pool.

Smithy cited: CreateAccountPool -> POST /v2/domains/{domainIdentifier}/account-pools, http code 201, required resolutionStrategy (ResolutionStrategy) and accountSource (AccountSource); errors include ValidationException (400), AccessDeniedException (403), ConflictException (409), ResourceNotFoundException (404). ListAccountPools -> GET /v2/domains/{domainIdentifier}/account-pools, http code 200; errors include ValidationException (400).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-behavioral-aws-v1 behavioral suite (run_behavioral_suite).
3. Create a Lambda function and the IAM roles the check uses (function execution role, DataZone domain execution role, domain service role, and an invoke role trusted by datazone.amazonaws.com).
4. CreateDomain with domainVersion=V2 (passing domainExecutionRole and serviceRole), then CreateAccountPool on it with resolutionStrategy=MANUAL and accountSource.customAccountPoolHandler naming the function ARN and the invoke role ARN — this must be accepted (201) and read back with the same accountSource.
5. CreateDomain with domainVersion=V1 (domainExecutionRole only), then issue the IDENTICAL CreateAccountPool request against it. The emulator answers 201 and mints a pool; AWS answers 400 ValidationException 'API not supported for domain version'.
6. Call ListAccountPools on the same V1 domain: AWS answers the same 400 ValidationException 'API not supported for domain version'.
7. Re-replay datazone__lambda.account-pool-on-a-v1-domain-rejected to confirm the fix.
