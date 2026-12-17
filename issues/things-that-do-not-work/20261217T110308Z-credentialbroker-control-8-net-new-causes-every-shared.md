Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: credentialbroker-control.create-pool-with-taken-name-rejected credentialbroker-control.api-key-provider-duplicate-name-in-pool-rejected credentialbroker-control.create-credential-provider-client-token-replay-returns-same-provider credentialbroker-control.get-deleted-credential-provider-pool-rejected-not-found credentialbroker-control.create-pool-reused-client-token-with-new-name-rejected credentialbroker-control.api-key-provider-limits-rejected-past-each-bound credentialbroker-control.pool-delete-refused-while-provider-exists credentialbroker-control.pool-customer-key-alias-reads-back-as-key-arn credentialbroker-control.pool-rename-moves-it-between-name-filters credentialbroker-control.update-credential-provider-partial-rename-then-repoint-secret credentialbroker-control.update-credential-provider-type-change-rejected
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control.create-pool-with-taken-name-rejected|run#11|AssertionError|assert got == ("ConflictException", f"CredentialProviderPool with name [{name}] already exists"), (
Issue-Key: credentialbroker-control.api-key-provider-duplicate-name-in-pool-rejected|_expect_message#20|AssertionError|assert ok and all(n in message for n in names), (
Issue-Key: credentialbroker-control.create-credential-provider-client-token-replay-returns-same-provider|run#23|AssertionError|assert clash == ("ConflictException",
Issue-Key: credentialbroker-control.get-deleted-credential-provider-pool-rejected-not-found|run#14|AssertionError|assert got == ("ResourceNotFoundException", f"CredentialProviderPool [{pool_id}] not found"), (
Issue-Key: credentialbroker-control.create-pool-reused-client-token-with-new-name-rejected|run#12|AssertionError|assert got == (
Issue-Key: credentialbroker-control.api-key-provider-limits-rejected-past-each-bound|run#17|AssertionError|assert got == ("ValidationException", NAME_TOO_LONG), f"129-character name answered {got!r}"
Issue-Key: credentialbroker-control.pool-delete-refused-while-provider-exists|_refused#13|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {out!r}")
Issue-Key: credentialbroker-control.pool-customer-key-alias-reads-back-as-key-arn|run#23|AssertionError|assert stored == {"customerManaged": {"kmsKeyIdentifier": key_arn}}, (
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|AmbiguousService
Issue-Key: credentialbroker-control|UpdateCredentialProvider|AmbiguousService
Issue-Key: credentialbroker-control.update-credential-provider-type-change-rejected|run#17|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 9769e7dc541502f973e8ebf07cfc5283b7fd807c

# credentialbroker-control: 8 net-new causes — every shared refusal message is emulator-authored, pool delete cascades instead of conflicting, KMS aliases are not dereferenced, and both Update* operations are unroutable

> _Note: this issue was identified against the code base at commit `9769e7dc541502f973e8ebf07cfc5283b7fd807c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCredentialProviderPool, CreateCredentialProvider, GetCredentialProviderPool, DeleteCredentialProviderPool, UpdateCredentialProvider, UpdateCredentialProviderPool

## Description
Eight independent root causes in the CredentialBroker Control emulator (crate services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane), all grounded in failing behavioral checks. Causes 1-5 are refusal-wording defects in the one shared refusal module; causes 6-8 are behavioral/lifecycle and routing defects. Close all eight before submitting.

=== Cause 1 of 8: CreateCredentialProviderPool name-conflict message is emulator-authored ===
AWS: Smithy: CreateCredentialProviderPool.name -> PoolName, @required, @length 1..128, pattern ^[a-zA-Z0-9_.-]{1,128}$, documented 'Must be unique among the pools that currently exist in your account'; modeled error ConflictException (httpError 409) with required members message + reason (ConflictExceptionReason). Recorded behavior: HTTP 409, code ConflictException, reason RESOURCE_ALREADY_EXISTS, message 'CredentialProviderPool with name [<name>] already exists'. Fixed text: 'CredentialProviderPool with name [' ... '] already exists'; the only variable part is <name>, taken verbatim from the request's name member and wrapped in square brackets.
Emulator: code and status are right but the message reads 'A credential provider pool named <name> already exists in account <account-id>.' — different wording, no bracket form, and it appends an account id AWS does not mention.
Why: a client (or a CLI user) that branches on, greps or displays the refusal text sees a sentence AWS never emits; tooling that parses the bracketed resource name out of the message gets nothing.
Fix: the refusal wording in the service's shared refusal module (state.rs, pool_name_taken), not the handler.
Traces: credentialbroker-control.create-pool-with-taken-name-rejected.

=== Cause 2 of 8: CreateCredentialProvider name-conflict message is emulator-authored ===
AWS: Smithy: CreateCredentialProvider.name -> ProviderName, @required, @length 1..128, pattern ^[a-zA-Z0-9_.-]{1,128}$, documented 'Must be unique among the providers that currently exist in the same pool'; modeled error ConflictException (409) with required reason. Recorded behavior: HTTP 409, code ConflictException, reason RESOURCE_ALREADY_EXISTS, message 'Credential provider [<name>] in pool [<poolId>] already exists'. Fixed text: 'Credential provider [' ... '] in pool [' ... '] already exists'; variable parts are <name> from the request and <poolId>, the id of the pool the duplicate was requested in.
Emulator: 'A credential provider named <name> already exists in credential provider pool <poolId>.' — both bracketed segments are gone and the sentence is rephrased. Code (ConflictException) and reason (RESOURCE_ALREADY_EXISTS) are correct.
Why: same as cause 1; additionally one check asserts the exact tuple (code, message) and a client that re-uses a name after a delete cannot distinguish the two conflict classes from the text.
Fix: the shared refusal module (state.rs, provider_name_taken).
Traces: credentialbroker-control.api-key-provider-duplicate-name-in-pool-rejected, credentialbroker-control.create-credential-provider-client-token-replay-returns-same-provider.

=== Cause 3 of 8: pool not-found message is emulator-authored ===
AWS: Smithy: GetCredentialProviderPool errors ResourceNotFoundException (httpError 404), message @required, resourceId 'echoed from the request'; DeleteCredentialProviderPool is documented 'Poll GetCredentialProviderPool until it returns a resource-not-found error to observe that deletion has finished'. Recorded behavior: HTTP 404, code ResourceNotFoundException, message 'CredentialProviderPool [<poolId>] not found'. Fixed text: 'CredentialProviderPool [' ... '] not found'; the variable part is the identifier as the request spelled it.
Emulator: 'No credential provider pool with identifier <poolId> exists in account <account-id>.'
Why: the delete-completion poll is the documented way to observe an async delete; clients and checks match the not-found text, and the emulator's sentence is not AWS's.
Fix: the shared refusal module (state.rs, pool_not_found). The sibling provider_not_found almost certainly needs the same treatment ('CredentialProvider [...] not found' form) — its own check never ran because it sits behind cause 5.
Traces: credentialbroker-control.get-deleted-credential-provider-pool-rejected-not-found.

=== Cause 4 of 8: idempotency-token mismatch message is emulator-authored ===
AWS: Smithy: CreateCredentialProviderPool.clientToken carries @idempotencyToken; service-common error ValidationException (400) with required reason -> ValidationExceptionReason, whose IDEMPOTENT_PARAMETER_MISMATCH member is documented 'The same idempotency token was reused with different request parameters.' Recorded behavior: HTTP 400, code ValidationException, reason IDEMPOTENT_PARAMETER_MISMATCH, message 'clientToken was already used for a different CreateCredentialProviderPool request'. The message is fixed text naming the OPERATION; it does not quote the token value.
Emulator: code and reason are right, but the message reads 'The clientToken <token-uuid> was used for a different request. Retry with the same parameters, or use a different clientToken.' — it names no operation and interpolates the token value AWS withholds.
Why: a client reading the message cannot tell which request the token was spent on, and the text differs from AWS's for every retry-safety diagnostic.
Fix: the shared refusal module (state.rs, idempotent_parameter_mismatch); the operation name has to be threaded in from the caller.
Traces: credentialbroker-control.create-pool-reused-client-token-with-new-name-rejected.

=== Cause 5 of 8: constraint-violation ValidationException messages echo the rejected value and the anchored regex ===
AWS: Smithy: CreateCredentialProvider.name -> ProviderName, @length max 128, pattern ^[a-zA-Z0-9_.-]{1,128}$; service-common ValidationException (400). Recorded behavior for a 129-character name: one ValidationException whose message is '2 validation errors detected: Value at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>; Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern without the ^ and $ anchors>'. Fixed text: the 'N validation errors detected: ' prefix, the 'Value at '...' failed to satisfy constraint: Member must ...' clause form and the '; ' join. Variable parts: the member path ('name'), the declared bound and the declared pattern. AWS omits the offending value for this member, and reports the pattern WITHOUT its anchors.
Emulator: emits 'Value '<the whole 129-character name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 128; Value '<same value again>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_.-]{1,128}$' — i.e. it interpolates the rejected value into every clause and prints the anchored pattern.
Why: a client that shows the refusal to a user gets a message bloated with the rejected input, and a client that copies the reported pattern into its own pre-validation gets an anchored expression that is not what AWS publishes. This cause is also a blocker: the check stops at the first assertion, so the apiKey @length 65536 refusal, the 'credential value is too large to store in Secrets Manager' refusal and the providerTypes 10-entry filter bound behind it are untested — verify them when fixing.
Fix: the boundary constraint-violation renderer this service uses for @length/@pattern refusals (the framework refusal path, optionally reworded via EmulatedService::override_refusal in src/service.rs).
Traces: credentialbroker-control.api-key-provider-limits-rejected-past-each-bound.

=== Cause 6 of 8: DeleteCredentialProviderPool accepts a pool that still holds providers and cascades them away ===
AWS: Smithy: DeleteCredentialProviderPool declares ConflictException (409) alongside ResourceNotFoundException, and ConflictExceptionReason declares RESOURCE_STATE_CONFLICT ('The resource's current status does not permit this operation'). Recorded behavior: deleting a pool that holds at least one credential provider is refused with HTTP 409, code ConflictException, reason RESOURCE_STATE_CONFLICT, message 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist' — fixed text 'Cannot delete CredentialProviderPool [' ... ']: child providers exist' with <poolId> from the request — and NOTHING changes: pool and provider both still read READY afterwards. Only once the pool is empty does the delete answer 202/DELETING.
Emulator: the delete is accepted immediately — HTTP 202 with status 'DELETING' — and the store marks every provider in the pool DELETING and removes them with the pool.
Why: a client relying on AWS's guard loses every credential provider in a pool on a delete AWS would have refused, with no error to react to; there is no way to detect the mistake before the providers are gone. This is the highest-severity cause in the bundle.
Fix: the pool-delete lifecycle in the service state (state.rs, accept_pool_deletion, reached from the DeleteCredentialProviderPool handler): refuse with the modeled ConflictException when the pool's provider map is non-empty, before any status is written.
Traces: credentialbroker-control.pool-delete-refused-while-provider-exists.

=== Cause 7 of 8: a customer-managed KMS alias is stored and returned verbatim instead of dereferenced to the key ARN ===
AWS: Smithy: CustomerManagedEncryption.kmsKeyIdentifier is documented 'Accepts a key ARN (...:key/<id>), an alias ARN (...:alias/<name>), or a bare alias name (alias/<name>). Any alias is dereferenced to its underlying key ARN via kms:DescribeKey at create/update time, and only the resolved key ARN is persisted and returned'. So a pool created with encryptionConfiguration.customerManaged.kmsKeyIdentifier = 'alias/<name>' must read back from GetCredentialProviderPool as the resolved key ARN.
Emulator: GetCredentialProviderPool reports the pool's encryptionConfiguration as {'customerManaged': {'kmsKeyIdentifier': 'alias/<name>'}} — the alias is persisted unchanged and never resolved.
Why: a KMS alias is a mutable pointer; a client that reads the configuration back to pin or audit the actual key gets a name that can be repointed, and cross-account/alias-ARN handling cannot be distinguished from key-ARN handling at all.
Fix: the pool create/update path's encryption-configuration normalization (the CreateCredentialProviderPool handler plus the store's pool record in state.rs): resolve any alias form against KMS at create/update time and persist only the key ARN.
Traces: credentialbroker-control.pool-customer-key-alias-reads-back-as-key-arn.

=== Cause 8 of 8: UpdateCredentialProvider and UpdateCredentialProviderPool are unroutable and answer the non-AWS code 'AmbiguousService' ===
AWS: Smithy: both operations are bound to AWSTesseraControlPlane (restJson1, POST /UpdateCredentialProvider and POST /UpdateCredentialProviderPool, success 202), with errors ConflictException, ResourceNotFoundException (+ ServiceQuotaExceededException on the pool update) and the common ValidationException. UpdateCredentialProvider is documented as a partial update whose configuration member 'must match the provider's existing type' — so a type change is refused with a modeled error (ValidationException reason IMMUTABLE_FIELD_CHANGE is declared for exactly 'a field that is fixed once the resource is created, such as its vendor or its provider type'), never with a transport-level routing error.
Emulator: every call to either operation is answered with error code 'AmbiguousService' and the message '2 emulated services all claim requests for 'credentialbroker': credentialbroker, credentialbroker; the request is rejected rather than served by an arbitrary one', retried to exhaustion by the SDK. 'AmbiguousService' is not a code AWS can emit.
Hypothesis (grounded in the checkout, not in the recording): src/ops/SKIPPED_STUBS.md lists '// SKIPPED: UpdateCredentialProviderPool — shape missing from model: smithy.api#Unit' and the same line for UpdateCredentialProvider, and states that an op listed there is 'modeled-but-unwired', has no entry in the service's operations(...) allow-list, and 'is answered by the framework's unroutable-operation path instead'. Because both Tessera planes' can_handle claims on the shared sigv4 signing name 'credentialbroker' (control plane: endpointPrefix credentialbroker-control but sigv4Name credentialbroker; data plane: both credentialbroker), the router cannot attribute a request no routing table matches and falls out as AmbiguousService rather than reaching either plane.
Why: two modeled operations are entirely unreachable — a client cannot rename a pool or a provider, cannot repoint a provider's secret, and cannot observe the modeled refusal of a provider type change; worse, the failure is reported with a code no AWS client models, and it is retried as if transient.
Fix: hand-author ops/update_credential_provider.rs and ops/update_credential_provider_pool.rs using the Unit-valued union members already written out in ops/types/wire_unions.rs (as SKIPPED_STUBS.md instructs for the four creates/reads that were unblocked the same way), so both land in the service's operations(...) allow-list. Separately, EmulatedService::can_handle in src/service.rs should disambiguate the two CredentialBroker planes by their own endpoint prefix rather than the shared signing name, so an unroutable request is answered in this service's own envelope instead of as AmbiguousService.
Traces: credentialbroker-control.pool-rename-moves-it-between-name-filters, credentialbroker-control.update-credential-provider-partial-rename-then-repoint-secret, credentialbroker-control.update-credential-provider-type-change-rejected.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): credentialbroker-control 2/25 passed, 23 failed. 12 of the failures are already filed as unimplemented scaffold stubs (ListCredentialProviderPools, DeleteCredentialProvider, TagResource, ListTagsForResource) and are not part of this issue. The 11 remaining failing checks cluster into the 8 causes above.

Cause 1 — create-pool-with-taken-name-rejected
  expected: ('ConflictException', 'CredentialProviderPool with name [<name>] already exists')
  actual:   ('ConflictException', 'A credential provider pool named <name> already exists in account <account-id>.')

Cause 2 — api-key-provider-duplicate-name-in-pool-rejected / create-credential-provider-client-token-replay-returns-same-provider
  expected: ('ConflictException', 'Credential provider [<name>] in pool [<poolId>] already exists'), reason RESOURCE_ALREADY_EXISTS
  actual:   ('ConflictException', 'A credential provider named <name> already exists in credential provider pool <poolId>.')

Cause 3 — get-deleted-credential-provider-pool-rejected-not-found
  expected: ('ResourceNotFoundException', 'CredentialProviderPool [<poolId>] not found')
  actual:   ('ResourceNotFoundException', 'No credential provider pool with identifier <poolId> exists in account <account-id>.')

Cause 4 — create-pool-reused-client-token-with-new-name-rejected
  expected: ('ValidationException', 'clientToken was already used for a different CreateCredentialProviderPool request', 'IDEMPOTENT_PARAMETER_MISMATCH')
  actual:   ('ValidationException', 'The clientToken <token> was used for a different request. Retry with the same parameters, or use a different clientToken.', 'IDEMPOTENT_PARAMETER_MISMATCH')

Cause 5 — api-key-provider-limits-rejected-past-each-bound (129-character name)
  expected: ('ValidationException', "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must have length less than or equal to 128; Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]{1,128}")
  actual:   ('ValidationException', "2 validation errors detected: Value '<the full 129-character name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 128; Value '<the full 129-character name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_.-]{1,128}$")
  (differences: the rejected value is interpolated into each clause, and the pattern is reported with its ^ and $ anchors)

Cause 6 — pool-delete-refused-while-provider-exists
  expected: ClientError ConflictException, HTTP 409, reason RESOURCE_STATE_CONFLICT, message 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist'; pool and provider both still READY afterwards
  actual:   HTTP 202 success {'credentialProviderPoolArn': 'arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/<poolId>', 'credentialProviderPoolId': '<poolId>', 'status': 'DELETING'} — the delete was accepted and src/state.rs accept_pool_deletion marks every provider in the pool DELETING and removes them with the pool

Cause 7 — pool-customer-key-alias-reads-back-as-key-arn
  expected: pool encryptionConfiguration == {'customerManaged': {'kmsKeyIdentifier': '<resolved key ARN>'}}
  actual:   {'customerManaged': {'kmsKeyIdentifier': 'alias/<alias-name>'}}

Cause 8 — pool-rename-moves-it-between-name-filters / update-credential-provider-partial-rename-then-repoint-secret / update-credential-provider-type-change-rejected
  expected: UpdateCredentialProviderPool and UpdateCredentialProvider served (HTTP 202) or refused with a modeled error (ValidationException / ConflictException / ResourceNotFoundException)
  actual:   ClientError (AmbiguousService) '2 emulated services all claim requests for 'credentialbroker': credentialbroker, credentialbroker; the request is rejected rather than served by an arbitrary one' — reached max retries: 3
  corroborated in the checkout: services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/ops/SKIPPED_STUBS.md lines 21-22 list both Update operations as SKIPPED/'modeled-but-unwired', and src/service.rs:76-84 claims requests by the shared signing name returned by resolve_route_key

## Steps to Reproduce
Replay these behavioral checks against the emulator (all under service credentialbroker-control):
1. create-pool-with-taken-name-rejected — create a pool, then create a second pool with the same name; read the ConflictException message (cause 1).
2. api-key-provider-duplicate-name-in-pool-rejected and create-credential-provider-client-token-replay-returns-same-provider — create an API_KEY provider in a pool, then create another with the same name (new clientToken); read the ConflictException message (cause 2).
3. get-deleted-credential-provider-pool-rejected-not-found — create a pool, delete it, poll GetCredentialProviderPool and read the ResourceNotFoundException message (cause 3).
4. create-pool-reused-client-token-with-new-name-rejected — CreateCredentialProviderPool with clientToken T and name A, then again with the same T and a different name B; read the ValidationException message (cause 4).
5. api-key-provider-limits-rejected-past-each-bound — CreateCredentialProvider with a 129-character name matching ^[a-zA-Z0-9_.-]+$; read the ValidationException message (cause 5). After fixing, continue past that assertion to exercise the 65536-byte apiKey bound, the Secrets-Manager 'too large to store' refusal and the 10-entry providerTypes filter bound.
6. pool-delete-refused-while-provider-exists — create a pool, create one API_KEY provider in it, wait for both READY, then DeleteCredentialProviderPool; it must be refused with ConflictException/RESOURCE_STATE_CONFLICT and leave both resources READY (cause 6).
7. pool-customer-key-alias-reads-back-as-key-arn — CreateCredentialProviderPool with encryptionConfiguration={'customerManaged':{'kmsKeyIdentifier':'alias/<name>'}}, wait for READY, then GetCredentialProviderPool and compare the returned kmsKeyIdentifier to the alias's underlying key ARN (cause 7).
8. pool-rename-moves-it-between-name-filters, update-credential-provider-partial-rename-then-repoint-secret, update-credential-provider-type-change-rejected — call UpdateCredentialProviderPool / UpdateCredentialProvider at all; both are currently answered with AmbiguousService (cause 8).
