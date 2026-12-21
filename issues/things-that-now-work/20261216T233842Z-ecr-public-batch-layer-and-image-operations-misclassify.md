Issue-Source: trace-sweep-divergence
Issue-Trace: ecr-public-batch-delete-image-registry-id-length-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecr-public-batch-delete-image-registry-id-length-bounds ecr-public-layer-availability-registry-id-length-bounds ecr-public-layer-availability-digest-element-length-bound
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|BatchDeleteImage|4xx->4xx|$.__type
Issue-Key: ecr-public|BatchCheckLayerAvailability|4xx->4xx|$.__type
Issue-Key: ecr-public|BatchCheckLayerAvailability|2xx->2xx|$.failures[*]
Issue-Key: ecr-public|BatchCheckLayerAvailability|2xx->2xx|$.layers[*]
Issue-Key: ecr-public|BatchCheckLayerAvailability|2xx->2xx|$.failures[*].failureReason
Issue-Related: 20261216T233842Z-ecr-public-collection-member-violations-name-wrong-member.md
Issue-Related: 20261216T233842Z-ecr-public-invalidparameterexception-rule-clauses-use-non-aws.md
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECR Public batch layer and image operations misclassify registry and digest faults

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchCheckLayerAvailability

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (score 67.3%, emulator_up=true, bootstrap_signal=false; ecr-public IS bootstrapped). This issue bundles FOUR net-new causes in the batch layer/image operations that share ONE fault: the emulator decides the WRONG outcome class for a fault — it invents input-validation or registry-lookup errors where AWS resolves to a repository lookup, and it accepts a malformed layer digest as a real layer instead of reporting it as a per-element failure. Unlike the message-wording bundles, these change the error TYPE a client sees (and, in cause 3, the reported state). A fixer MUST close all FOUR causes.

=== Cause 1 of 4: BatchDeleteImage refuses a foreign registryId as an invalid parameter instead of answering RepositoryNotFoundException (fixture ecr-public-batch-delete-image-registry-id-length-bounds, step task#3) ===
AWS: Smithy BatchDeleteImage input member registryId -> RegistryIdOrAlias, @length 2..50 and NO pattern — any 2..50 character value is well formed, including one that is neither the caller's account nor a known alias. The operation models RepositoryNotFoundException (client, httpError 400, "The specified repository can't be found...") and InvalidParameterException (client, 400). A well-formed registryId that names no registry of the caller does NOT fail input validation: the request proceeds to the repository lookup, which fails 400 RepositoryNotFoundException with the message "The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'" — fixed text "The repository with name '", "' does not exist in the registry with id '", "'", variable parts the repositoryName and registryId taken verbatim from the request (the recorded run's particular names only fill that template).
Emulator: answers 400 InvalidParameterException with "Invalid parameter at 'registryId' failed to satisfy constraint: 'Member must name the public registry of this account (000000000000)'" — both the error code and the message are wrong, and the stated constraint (registryId must equal this emulator's account) exists in neither the model nor the recording. The emulator's own account id in that text is an environment value, not a requirement.
Why: the two classes mean different things to a client — InvalidParameterException says "the request is malformed, fix the caller" (non-retryable, no resource implied) while RepositoryNotFoundException says "this repository/registry pair has nothing" (create it, or correct the target). A cross-account cleanup or inventory tool branching on RepositoryNotFoundException takes the wrong branch and cannot even read the missing repository's name out of the body.
Fix: BatchDeleteImage's registryId handling — validate only the modelled @length 2..50, then resolve registry+repository and raise RepositoryNotFoundException with AWS's template when the pair does not resolve. Remove the account-equality constraint from input validation.
Traces: ecr-public-batch-delete-image-registry-id-length-bounds#task#3, ecr-public-batch-delete-image-registry-id-length-bounds#task#4.

=== Cause 2 of 4: BatchCheckLayerAvailability raises RegistryNotFoundException where AWS raises RepositoryNotFoundException (fixture ecr-public-layer-availability-registry-id-length-bounds, step task#4) ===
AWS: Smithy BatchCheckLayerAvailability input member registryId -> RegistryIdOrAlias @length 2..50; the operation models RepositoryNotFoundException, RegistryNotFoundException ("The registry doesn't exist.") and InvalidParameterException, all client/400. For a well-formed registryId at the length ceiling that resolves to nothing, the recorded answer is 400 RepositoryNotFoundException with "The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'" — the same template as cause 1. AWS does NOT reach for RegistryNotFoundException here.
Emulator: answers 400 RegistryNotFoundException with "The registry with id or alias '<registryId>' does not exist", so the error code differs and the message names no repository.
Why: a client that handles RepositoryNotFoundException (the modelled outcome of a miss on this operation) sees an unmodelled-for-this-path code instead and falls through to its generic failure handler; it also loses the repositoryName from the body.
Fix: the registry/repository resolution order in the BatchCheckLayerAvailability handler — an unresolvable registry+repository pair must surface as RepositoryNotFoundException with AWS's template, not as a registry-level miss.
Traces: ecr-public-layer-availability-registry-id-length-bounds#task#4.

=== Cause 3 of 4: BatchCheckLayerAvailability reports a malformed layer digest as an AVAILABLE layer instead of a LayerFailure (fixture ecr-public-layer-availability-digest-element-length-bound, step task#2) ===
AWS: Smithy BatchCheckLayerAvailability output has layers -> LayerList and failures -> LayerFailureList; LayerFailure carries layerDigest, failureCode -> LayerFailureCode (enum values InvalidLayerDigest, MissingLayerDigest) and failureReason. A digest element that is well formed for the input @length (up to 1000 characters) but is not a valid layer digest is answered 200 with NO entry in layers and ONE entry in failures: {layerDigest: <the digest echoed verbatim from the request>, failureCode: "InvalidLayerDigest", failureReason: "Invalid request parameters: layer digest does not match expected regex."} — that failureReason is fixed text with no variable parts.
Emulator: answers 200 with the malformed digest echoed back inside layers[0] and an EMPTY failures list, i.e. it reports a digest that cannot name a layer as a layer of the repository.
Why: this is a state-fidelity defect, not just wording. A push client calls BatchCheckLayerAvailability to decide which layers it must upload; being told a bogus digest is already present makes it SKIP the upload, and the subsequent manifest push references a layer that does not exist. The caller also never learns the digest was rejected.
Fix: the BatchCheckLayerAvailability handler's per-element digest handling — validate each element against the layer-digest grammar before the layer lookup and emit a LayerFailure with failureCode InvalidLayerDigest and AWS's failureReason, keeping it out of layers.
Traces: ecr-public-layer-availability-digest-element-length-bound#task#2.

=== Cause 4 of 4: BatchCheckLayerAvailability invents its own failureReason for an absent layer digest (fixture ecr-public-layer-availability-digest-element-length-bound, step task#4) ===
AWS: as cause 3; for a layerDigests element with no digest value the answer is 200 with a failures entry whose failureReason is the fixed text "Invalid request parameters: layer digest cannot be null." (the failureCode, MissingLayerDigest, the emulator already gets right).
Emulator: emits failureReason "This entry carries no layer digest" — a hand-written sentence that is not AWS's text.
Why: failureReason is the only per-element explanation in a batch response; clients and suites that match AWS's reason text to distinguish a missing digest from a malformed one cannot classify the failure, and the batch's partial-success semantics become unreadable.
Fix: the LayerFailure construction in the BatchCheckLayerAvailability handler must use AWS's fixed reason strings for each LayerFailureCode.
Traces: ecr-public-layer-availability-digest-element-length-bound#task#4.

## Evidence
Replay simparity-wire-aws-v1: 425 steps, 286 passed, 139 mismatched, 0 errored, 0 blocked, score 67.3%, 28 divergence clusters, all service=ecr-public (7 owned by open issues, excluded). None of the four clusters below carries a stub_path or an owned_by.

Cause 1 [mismatch] ecr-public-batch-delete-image-registry-id-length-bounds#task#3 (BatchDeleteImage), 2 steps, expected_status 400 / actual_status 400:
  expected $.__type 'RepositoryNotFoundException', actual 'InvalidParameterException'
  expected $.message "The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'" (recorded instance: repository 'sim2real-probe-ecrpub-bdreg-ba631f69', registry id 'k7')
  actual   $.message "Invalid parameter at 'registryId' failed to satisfy constraint: 'Member must name the public registry of this account (000000000000)'"
Cause 2 [mismatch] ecr-public-layer-availability-registry-id-length-bounds#task#4 (BatchCheckLayerAvailability), expected_status 400 / actual_status 400:
  expected $.__type 'RepositoryNotFoundException', actual 'RegistryNotFoundException'
  expected $.message "The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'" (recorded instance: repository 'sim2real-probe-ecrpub-lri-bf8c052a', a 50-character registryId)
  actual   $.message "The registry with id or alias '<registryId>' does not exist"
Cause 3 [mismatch] ecr-public-layer-availability-digest-element-length-bound#task#2 (BatchCheckLayerAvailability), expected_status 200 / actual_status 200:
  expected $.failures[0] = {failureCode: 'InvalidLayerDigest', failureReason: 'Invalid request parameters: layer digest does not match expected regex.', layerDigest: <the over-long 'sha256:000...' digest from the request>}; actual: missing
  actual   $.layers[0] = {layerDigest: <that same digest>} ; expected: absent
Cause 4 [mismatch] ecr-public-layer-availability-digest-element-length-bound#task#4 (BatchCheckLayerAvailability), expected_status 200 / actual_status 200:
  expected $.failures[0].failureReason 'Invalid request parameters: layer digest cannot be null.'
  actual   $.failures[0].failureReason 'This entry carries no layer digest'

Model corroboration (smithy_query on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): BatchDeleteImage.registryId -> RegistryIdOrAlias (string, @length 2..50, no pattern), errors DeletionNotAllowedException, InvalidParameterException, RepositoryNotFoundException, ServerException, UnsupportedCommandException (client errors httpError 400 defaulted); BatchCheckLayerAvailability.registryId -> RegistryIdOrAlias, errors InvalidParameterException, RegistryNotFoundException, RepositoryNotFoundException, ServerException, UnsupportedCommandException; output layers -> LayerList, failures -> LayerFailureList; LayerFailure{layerDigest -> BatchedOperationLayerDigest (@length 0..1000), failureCode -> LayerFailureCode enum [InvalidLayerDigest, MissingLayerDigest], failureReason -> LayerFailureReason}.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay ecr-public-batch-delete-image-registry-id-length-bounds step task#3 — BatchDeleteImage(registryId=<well-formed 2..50-character value that is not this account and not a known alias>, repositoryName=<any name>, imageIds=[...]). Assert HTTP 400 with __type RepositoryNotFoundException and message "The repository with name '<repositoryName>' does not exist in the registry with id '<registryId>'", both values echoed from the request. The emulator currently answers InvalidParameterException with an account-equality constraint clause.
3. Cause 2: replay ecr-public-layer-availability-registry-id-length-bounds step task#4 — BatchCheckLayerAvailability with a 50-character registryId that resolves to nothing. Assert 400 / RepositoryNotFoundException with the same template; the emulator currently answers RegistryNotFoundException.
4. Cause 3: replay ecr-public-layer-availability-digest-element-length-bound step task#2 — BatchCheckLayerAvailability with a layerDigests element that is within the 1000-character input bound but is not a valid layer digest (e.g. "sha256:" followed by far more than 64 hex characters). Assert HTTP 200, layers EMPTY, and failures[0] = {layerDigest: <echoed>, failureCode: "InvalidLayerDigest", failureReason: "Invalid request parameters: layer digest does not match expected regex."}.
5. Cause 4: replay the same fixture step task#4 — a layerDigests element with no digest value. Assert HTTP 200 and failures[0].failureReason exactly "Invalid request parameters: layer digest cannot be null." (failureCode MissingLayerDigest already matches).
6. Regression guard: the positive path must keep passing — InitiateLayerUpload -> UploadLayerPart -> CompleteLayerUpload followed by BatchCheckLayerAvailability must still report the real digest in layers with an empty failures list, so the new digest validation must not reject valid sha256 digests.
