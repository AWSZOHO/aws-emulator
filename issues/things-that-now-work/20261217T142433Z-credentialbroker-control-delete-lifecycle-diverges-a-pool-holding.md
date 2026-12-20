Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-provider-names-type-and-pool-updates
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-provider-names-type-and-pool-updates credentialbroker-control-api-key-provider-bounds-and-ready credentialbroker-control-api-key-provider-create-list-delete
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|DeleteCredentialProviderPool|4xx->2xx|$.message
Issue-Key: credentialbroker-control|DeleteCredentialProviderPool|4xx->2xx|$.reason
Issue-Key: credentialbroker-control|DeleteCredentialProviderPool|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: credentialbroker-control|DeleteCredentialProviderPool|4xx->2xx|status
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.createdAt
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.credentialProviderArn
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.credentialProviderId
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.credentialProviderPoolId
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.name
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.providerConfiguration
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.providerType
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.status
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|$.updatedAt
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->4xx|status
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.createdAt
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.credentialProviderArn
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.credentialProviderId
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.credentialProviderPoolId
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.name
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.providerConfiguration
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.providerType
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.status
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.updatedAt
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|status
Issue-Key: credentialbroker-control|ListCredentialProviders|2xx->4xx|$.items
Issue-Key: credentialbroker-control|ListCredentialProviders|2xx->4xx|status
Issue-Key: credentialbroker-control|DeleteCredentialProviderPool|2xx->4xx|status
Issue-Key: credentialbroker-control|GetCredentialProvider|4xx->2xx|$.message
Issue-Key: credentialbroker-control|GetCredentialProvider|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: credentialbroker-control|ListCredentialProviders|2xx->2xx|$.items[*]
Issue-Related: 20261217T105943Z-credentialbroker-control-pool-creates-omit-the-default-encryption.md
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 07804ab69080caee43ef01ed3930b00bf10ecb9b

# credentialbroker-control: delete lifecycle diverges — a pool holding providers is deleted instead of refused, and a deleted provider is never removed

> _Note: this issue was identified against the code base at commit `07804ab69080caee43ef01ed3930b00bf10ecb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCredentialProviderPool, GetCredentialProvider, ListCredentialProviders, CreateCredentialProvider

## Description
TWO net-new root causes in the delete half of the CredentialBroker Control lifecycle (AWSTesseraControlPlane, restJson1), found replaying the wire corpus. Both must be closed before this issue is submitted. Cause 1 destroys resources AWS would have protected and then poisons every later step of its fixture (four further diverging steps are bound below); cause 2 leaves a deleted resource readable forever.

=== Cause 1 of 2: DeleteCredentialProviderPool accepts a pool that still holds credential providers, and cascades them away ===
AWS: Smithy: DeleteCredentialProviderPool, POST /DeleteCredentialProviderPool, success 202, errors ConflictException (httpError 409, message @required, reason @required -> ConflictExceptionReason) alongside ResourceNotFoundException/ValidationException; ConflictExceptionReason declares RESOURCE_STATE_CONFLICT = "The resource's current status does not permit this operation. Wait until it reaches a settled state and retry", and ConflictException is documented "The request conflicts with the current state of the resource. Nothing was changed." Recorded behavior: deleting a pool that still holds at least one credential provider is refused with HTTP 409, code ConflictException, reason RESOURCE_STATE_CONFLICT, message "Cannot delete CredentialProviderPool [<poolId>]: child providers exist" — fixed text "Cannot delete CredentialProviderPool [" ... "]: child providers exist", the one variable part being the pool identifier from the request — and nothing changes: the pool and its providers remain readable. Only an empty pool is accepted (202, status DELETING).
Emulator: the delete is accepted unconditionally — HTTP 202 with status DELETING and no error body at all ($.message and $.reason absent, no x-amzn-errortype header) — and the store then removes the pool together with every provider inside it. The four steps that follow in the same fixture show the damage: GetCredentialProvider for a provider that must still exist answers 404 ResourceNotFoundException ('No credential provider pool with identifier <poolId> exists...'), CreateCredentialProvider into that pool answers 404 instead of 202, ListCredentialProviders answers 404 instead of a 200 carrying the surviving provider, and the fixture's own teardown DeleteCredentialProviderPool answers 404 instead of 202 because the pool is already gone.
Why: a client that relies on AWS's guard loses every credential provider in a pool on a request AWS would have refused, with no error to react to and no way to notice before the providers are gone — the credential material cached under them is unrecoverable. Every subsequent call in the workflow then fails with a not-found that misattributes the fault to the caller's identifier.
Fix: the pool-delete lifecycle in the service's state module (the pool-deletion acceptance path reached from the DeleteCredentialProviderPool handler): refuse with the modeled ConflictException/RESOURCE_STATE_CONFLICT when the pool's provider map is non-empty, before any status is written or any removal is scheduled.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#task#10 (the wrongly accepted delete), and its four downstream consequences in the same fixture — #task#12 (GetCredentialProvider 200 -> 404), #task#13 (CreateCredentialProvider 202 -> 404), #task#15 (ListCredentialProviders 200 -> 404), #teardown#20 (DeleteCredentialProviderPool 202 -> 404).

=== Cause 2 of 2: a deleted credential provider is never removed — GetCredentialProvider keeps answering 200/READY and ListCredentialProviders keeps listing it ===
AWS: Smithy: DeleteCredentialProvider, POST /DeleteCredentialProvider, success 202, is documented as an asynchronous delete after which the provider settles out of existence; GetCredentialProvider then answers the modeled ResourceNotFoundException (httpError 404, x-amzn-errortype: ResourceNotFoundException) with message "CredentialProvider [<providerId>] not found in pool [<poolId>]" — fixed text "CredentialProvider [" ... "] not found in pool [" ... "] ", variable parts being the provider and pool identifiers as the request spelled them — and ListCredentialProviders no longer returns a CredentialProviderSummary for it (the recorded 200 carries an empty items list).
Emulator: after the fixture's DeleteCredentialProvider, GetCredentialProvider answers HTTP 200 with the full provider record (status 'READY') for the whole 180-second poll budget — 37 polls, error code never ResourceNotFoundException — and ListCredentialProviders still returns the provider's summary as items[0] where the recording has no entry at all. No ResourceNotFoundException is ever produced, so none of the modeled 404 body is emitted either.
Why: every client that deletes a provider and waits for the delete to land hangs until its own timeout; the provider's name stays taken so the pool cannot be repopulated under the same name, and any inventory built from ListCredentialProviders reports credential providers that no longer exist.
Fix: the provider-removal half of the delete lifecycle in the service's state module (provider records are never scheduled for removal, only pools are) together with the DeleteCredentialProvider handler, so the provider goes DELETING on accept and is gone from the read and list projections once it settles.
Related open issues to read first, neither of which covers these fixture bindings: 20261217T110308Z-credentialbroker-control-deletecredentialprovider-stub.md (the handler is an unimplemented scaffold) and 20261217T105943Z-credentialbroker-control-pool-creates-omit-the-default-encryption.md (its cause 3 records the same symptom from a different fixture). The two bindings below are net-new replay keys and must be re-replayed here.
Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#12 (GetCredentialProvider poll, expected 404 got 200; cluster also covers credentialbroker-control-api-key-provider-create-list-delete#task#7) and credentialbroker-control-api-key-provider-create-list-delete#task#8 (ListCredentialProviders items[0] present where the recording has none).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 9 fixtures, 131 steps, score 23.7%).

Cause 1 — credentialbroker-control-provider-names-type-and-pool-updates#task#10, DeleteCredentialProviderPool, expected 409 / actual 202:
  status: expected 409, got 202
  $.message: missing (expected 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist')
  $.reason: missing (expected 'RESOURCE_STATE_CONFLICT')
  $headers.x-amzn-errortype: missing
Downstream in the same fixture, all caused by the pool having been destroyed:
  #task#12 GetCredentialProvider, expected 200 / actual 404 — body {'__type': 'ResourceNotFoundException', 'message': 'No credential provider pool with identifier <poolId> exists in account <account>.'} where the recording returns the provider (status READY, providerType API_KEY, its apiKeyConfiguration)
  #task#13 CreateCredentialProvider, expected 202 / actual 404 — every member of the 202 body missing
  #task#15 ListCredentialProviders, expected 200 / actual 404 — $.items missing (expected one summary for the surviving provider)
  #teardown#20 DeleteCredentialProviderPool, expected 202 / actual 404

Cause 2 — credentialbroker-control-api-key-provider-bounds-and-ready#task#12, GetCredentialProvider, expected 404 / actual 200:
  status: expected 404, got 200
  $.message: missing (expected 'CredentialProvider [<providerId>] not found in pool [<poolId>]')
  $headers.x-amzn-errortype: missing
  $: poll capped at 180s — 'error code None not in [ResourceNotFoundException] after 37 attempt(s)'; every poll returned the provider record with status 'READY'
  same cluster: credentialbroker-control-api-key-provider-create-list-delete#task#7
and credentialbroker-control-api-key-provider-create-list-delete#task#8, ListCredentialProviders, 200/200:
  $.items[0]: extra — expected no entry, got {'credentialProviderId': '<providerId>', 'credentialProviderPoolId': '<poolId>', 'name': '<provider name>', 'providerType': 'API_KEY', 'status': 'READY', ...}

## Steps to Reproduce
1. Cause 1 — replay fixture credentialbroker-control-provider-names-type-and-pool-updates: create a pool, create an API_KEY provider in it, wait for both READY, then POST /DeleteCredentialProviderPool for that pool (step task#10). It must answer 409 ConflictException with reason RESOURCE_STATE_CONFLICT and the message 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist', and leave pool and provider readable. Today it answers 202/DELETING and removes both.
2. Then re-run the four steps that follow in that fixture — task#12 (GetCredentialProvider), task#13 (CreateCredentialProvider), task#15 (ListCredentialProviders) and teardown#20 (DeleteCredentialProviderPool) — all of which must succeed once the pool survives.
3. Cause 2 — replay fixture credentialbroker-control-api-key-provider-bounds-and-ready: create an API_KEY provider, wait for READY, POST /DeleteCredentialProvider, then poll POST /GetCredentialProvider (step task#12). It must settle to 404 ResourceNotFoundException with the message 'CredentialProvider [<providerId>] not found in pool [<poolId>]'.
4. Also replay credentialbroker-control-api-key-provider-create-list-delete step task#8: after the provider is deleted, POST /ListCredentialProviders for the pool; items must not contain the deleted provider.
