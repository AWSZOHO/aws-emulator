Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-credential-provider-pool-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-credential-provider-pool-lifecycle credentialbroker-control-pool-name-length-and-charset-bounds credentialbroker-control-pool-rename-and-tag-lifecycle credentialbroker-control-pool-tag-and-page-size-limits credentialbroker-control-pool-tag-lifecycle credentialbroker-control-api-key-provider-bounds-and-ready credentialbroker-control-api-key-provider-create-list-delete credentialbroker-control-provider-names-type-and-pool-updates
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->2xx|$.providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->2xx|$.createdAt
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->2xx|$.updatedAt
Issue-Key: credentialbroker-control|ListCredentialProviders|2xx->2xx|$.items[*].createdAt
Issue-Key: credentialbroker-control|ListCredentialProviders|2xx->2xx|$.items[*].updatedAt
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->2xx|$.tags
Issue-Related: 20261217T105943Z-credentialbroker-control-pool-creates-omit-the-default-encryption.md
Issue-Related: 20261217T142433Z-credentialbroker-control-updatecredentialproviderpool-and-updatecredentialprovider-are-unroutable-and.md
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 07804ab69080caee43ef01ed3930b00bf10ecb9b

# credentialbroker-control: pool and provider projections omit encryptionConfiguration, mint sub-second lifecycle timestamps, emit an empty tags map and a mis-shaped secret ARN

> _Note: this issue was identified against the code base at commit `07804ab69080caee43ef01ed3930b00bf10ecb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialProviderPool, GetCredentialProvider, ListCredentialProviders, CreateCredentialProvider

## Description
FOUR net-new root causes in how the CredentialBroker Control emulator (AWSTesseraControlPlane, restJson1) projects pool and provider records into successful responses. Every affected step matched on status (200/202) — the divergence is in the body. All FOUR causes must be closed before this issue is submitted.

Related: the open wire issue 20261217T105943Z-credentialbroker-control-pool-creates-omit-the-default-encryption.md owns the CREATE-pool path for causes 1-2 (its Issue-Keys are CreateCredentialProviderPool/CreateCredentialProvider 2xx). The READ and LIST paths below are NOT covered by it and carry their own replay keys.

=== Cause 1 of 4: the pool READ path omits encryptionConfiguration entirely ===
AWS: Smithy: GetCredentialProviderPoolResponse.encryptionConfiguration targets EncryptionConfiguration, a union of {customerManaged: CustomerManagedEncryption, serviceManaged: Unit}, documented "How cached tokens are encrypted at rest for the providers in this pool. Omit to encrypt with a service-owned key." A pool created without an encryptionConfiguration still HAS one: the recorded 200 reports encryptionConfiguration = {"serviceManaged": {}}. The value is a resolved property of the pool, not a request echo, so every read of the pool must report the resolved union.
Emulator: GetCredentialProviderPool omits the member ($.encryptionConfiguration: missing, expected {'serviceManaged': {}}) for the whole life of the pool, because the store keeps the request's Option verbatim and the read projection emits that Option straight out.
Why: a client that reads pool.encryptionConfiguration to decide whether the pool is on a customer-managed key or the service key gets an unset union and cannot tell; an UpdateCredentialProviderPool round-trip that re-sends the read-back configuration sends nothing, silently dropping the setting.
Fix: resolve an omitted encryptionConfiguration to the serviceManaged variant in the pool record when the pool is created, and report the resolved value from the get/list projections in the service's state module, instead of projecting the request's Option.
Traces: credentialbroker-control-credential-provider-pool-lifecycle#task#2 (cluster also covers credentialbroker-control-pool-name-length-and-charset-bounds#task#4, credentialbroker-control-pool-rename-and-tag-lifecycle#task#2, credentialbroker-control-pool-tag-and-page-size-limits#setup#2, credentialbroker-control-pool-tag-lifecycle#task#2) and credentialbroker-control-pool-rename-and-tag-lifecycle#task#4.

=== Cause 2 of 4: createdAt/updatedAt are minted from the raw wall clock and serialized with a full sub-second tail on every read, list and provider-create path ===
AWS: Smithy: createdAt/updatedAt on GetCredentialProviderPoolResponse, CreateCredentialProviderResponse, GetCredentialProviderResponse and CredentialProviderSummary all target smithy.api#Timestamp with no timestampFormat trait, so restJson1 serializes them as epoch-seconds numbers; updatedAt is documented "Equal to createdAt until the first successful update". Recorded behavior only: the fixtures assert these members on SHAPE, not on value ('<shaped-not-asserted>'), and the recorded shape does not admit what the emulator sends — so this is NOT a complaint about a per-run clock value, which the corpus deliberately does not assert. Hypothesis: AWS mints these lifecycle timestamps at whole-second granularity, so the recorded form is an epoch-seconds value with no long fractional tail.
Emulator: every one of those projections carries a fractional epoch with the full sub-second tail of the system clock (e.g. 1797516123.835445 for createdAt and the identical tail on updatedAt), on the provider create, the provider get, the provider list and the pool get alike.
Why: a client that round-trips the timestamp (persisting it, re-sending it, or comparing it to a value AWS returned) sees a form it never gets from AWS; SDKs that parse epoch-seconds into second-granularity instants, and comparisons of serialized timestamps, diverge on every pool and provider.
Fix: timestamp minting/normalization for the pool and provider records in the service's state module — normalize the lifecycle instants to the granularity AWS reports once, where the record is created/updated, so every projection (create, get, list) inherits it.
Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#5 (CreateCredentialProvider), credentialbroker-control-api-key-provider-bounds-and-ready#task#6 (GetCredentialProvider; cluster also covers credentialbroker-control-api-key-provider-create-list-delete#task#4), credentialbroker-control-api-key-provider-create-list-delete#task#5 (ListCredentialProviders items[0]), credentialbroker-control-provider-names-type-and-pool-updates#setup#3 (CreateCredentialProvider) and credentialbroker-control-credential-provider-pool-lifecycle#task#2 (GetCredentialProviderPool).

=== Cause 3 of 4: CreateCredentialProvider serializes an empty tags map where AWS omits the member ===
AWS: Smithy: CreateCredentialProviderResponse.tags targets TagMap (@length 0..50, notProperty). Recorded behavior: a create that supplies no tags returns a 202 body with NO tags member at all — an absent map, not an empty one. GetCredentialProviderPool is documented "The response does not include the pool's tags; call ListTagsForResource", i.e. this service reports tags only where it has them.
Emulator: the 202 body carries "tags": {} ($.tags: type_mismatch, expected absent, got {}).
Why: an empty map and an absent map are different values to a client: code that branches on whether tags were returned (or that diffs a read-back body against what it sent) sees a tags collection AWS never sent, and a round-trip of the response as an update payload now asserts "no tags" instead of "unchanged".
Fix: the provider create projection in the service's state module — skip the tags member when the provider has no tags rather than serializing an empty map.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#setup#3.

=== Cause 4 of 4: the managed API-key secret ARN is minted in a shape the recording does not admit ===
AWS: Smithy: ApiKeySecretOutput.apiKeySecretArn -> SecretArn, @required, @pattern ^arn:(aws|aws-us-gov|aws-cn|aws-iso|aws-iso-b|aws-iso-e|aws-iso-f|aws-eusc):secretsmanager:[a-zA-Z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$, documented "The Amazon Resource Name (ARN) of the AWS Secrets Manager secret holding the API key", with apiKeySecretSource = MANAGED meaning the service created and owns that secret. Recorded behavior only: the fixture asserts this member on SHAPE ('<shaped-not-asserted>'), and the recorded shape does not admit the emulator's value — so the per-run random suffix is not the complaint; the secret NAME form the emulator builds is.
Emulator: CreateCredentialProvider reports apiKeySecretArn with a secret name of the form 'credentialbroker/<poolId>/<provider name>/apikey-<6 random chars>' (e.g. arn:aws:secretsmanager:<region>:<account>:secret:credentialbroker/cpp.../<provider name>/apikey-7aTpXB), which is not the form the recording carries for a service-managed API-key secret.
Why: the ARN is the only handle a client gets to the credential material: code that derives the secret's name from the ARN, or that looks the secret up in Secrets Manager by the name AWS mints, cannot find it. Note the open issue 20261217T131312Z-bedrock-agentcore-control-createapikeycredentialprovider-reports-an-apikeysecretarn-whose-secret-name-does.md records the same defect for a sibling service, which suggests a shared minting helper.
Fix: the service-managed secret-name minting used by the CreateCredentialProvider handler (the apiKeySecretOutput projection in the service's state module) — build the name in the form the service records, not an emulator-local path.
Traces: credentialbroker-control-api-key-provider-bounds-and-ready#task#5 (cluster also covers credentialbroker-control-provider-names-type-and-pool-updates#setup#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 9 fixtures, 131 steps, score 23.7%). All steps below matched on status; the diffs are body members.

Cause 1 — credentialbroker-control-credential-provider-pool-lifecycle#task#2, GetCredentialProviderPool, 200/200:
  $.encryptionConfiguration: missing (expected {'serviceManaged': {}}, got None)
  recurs in credentialbroker-control-pool-name-length-and-charset-bounds#task#4, credentialbroker-control-pool-rename-and-tag-lifecycle#task#2, credentialbroker-control-pool-tag-and-page-size-limits#setup#2, credentialbroker-control-pool-tag-lifecycle#task#2, and credentialbroker-control-pool-rename-and-tag-lifecycle#task#4

Cause 2 — the same shape diff on five paths (expected side is shape-asserted only; the recorded value is NOT the requirement, the serialized form is):
  credentialbroker-control-api-key-provider-bounds-and-ready#task#5 (CreateCredentialProvider, 202): $.createdAt / $.updatedAt value_mismatch (expected '<shaped-not-asserted>', got 1797516123.835445)
  credentialbroker-control-api-key-provider-bounds-and-ready#task#6 (GetCredentialProvider, 200): $.createdAt got 1797516123.835445, $.updatedAt got 1797516126.835445
  credentialbroker-control-api-key-provider-create-list-delete#task#5 (ListCredentialProviders, 200): $.items[0].createdAt / $.items[0].updatedAt, same form
  credentialbroker-control-provider-names-type-and-pool-updates#setup#3 (CreateCredentialProvider, 202): same two members
  credentialbroker-control-credential-provider-pool-lifecycle#task#2 (GetCredentialProviderPool, 200): same two members

Cause 3 — credentialbroker-control-provider-names-type-and-pool-updates#setup#3, CreateCredentialProvider, 202/202:
  $.tags: type_mismatch (expected None, got {})

Cause 4 — credentialbroker-control-api-key-provider-bounds-and-ready#task#5, CreateCredentialProvider, 202/202:
  $.providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:secretsmanager:<region>:<account>:secret:credentialbroker/<poolId>/<provider name>/apikey-<6 chars>')
  same diff at credentialbroker-control-provider-names-type-and-pool-updates#setup#3

## Steps to Reproduce
1. Cause 1 — replay fixture credentialbroker-control-credential-provider-pool-lifecycle, step task#2: POST /CreateCredentialProviderPool with no encryptionConfiguration, wait for READY, then POST /GetCredentialProviderPool; the body must report encryptionConfiguration = {"serviceManaged": {}}.
2. Cause 2 — replay credentialbroker-control-api-key-provider-bounds-and-ready steps task#5 and task#6, credentialbroker-control-api-key-provider-create-list-delete step task#5, credentialbroker-control-provider-names-type-and-pool-updates step setup#3 and credentialbroker-control-credential-provider-pool-lifecycle step task#2, and inspect createdAt/updatedAt in each body (including items[0] of the list): they must be epoch-seconds values without a sub-second tail.
3. Cause 3 — replay credentialbroker-control-provider-names-type-and-pool-updates step setup#3: POST /CreateCredentialProvider with no tags; the 202 body must contain no tags member.
4. Cause 4 — replay credentialbroker-control-api-key-provider-bounds-and-ready step task#5: POST /CreateCredentialProvider with an API_KEY configuration whose key the service stores (apiKeySecretSource MANAGED) and inspect providerConfiguration.apiKeyConfiguration.apiKeySecretOutput.apiKeySecretArn; the secret name must have the form the service mints, not 'credentialbroker/<poolId>/<name>/apikey-<random>'.
