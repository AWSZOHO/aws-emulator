Issue-Source: trace-sweep-divergence
Issue-Trace: scanning-configuration-lookup-name-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: scanning-configuration-lookup-name-bounds image-storage-class-update-validation ecr-repository-creation-template-create-parameter-refusals ecr-repository-creation-template-kms-key-arn-form
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|BatchGetRepositoryScanningConfiguration|4xx->4xx|$.message
Issue-Key: ecr|UpdateImageStorageClass|4xx->4xx|$.message
Issue-Key: ecr|CreateRepositoryCreationTemplate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 9596d41c8302d07bcf3704970d526ed5aa474d95

# ecr: InvalidParameterException constraint messages diverge on three further validation paths (3 causes)

> _Note: this issue was identified against the code base at commit `9596d41c8302d07bcf3704970d526ed5aa474d95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetRepositoryScanningConfiguration

## Description
Three net-new root causes in the ecr emulator, all wire divergences of the SAME component: the shared formatter that renders a modeled constraint violation into InvalidParameterException's `message`. In all three the HTTP status (400) and the error code ($.__type: InvalidParameterException) already match the recording; only the message text diverges, and the message text is a requirement.

These are three validation paths NOT covered by the open issue 20261209T111205Z-ecr-invalidparameterexception-constraint-messages-diverge-from-aws-across.md ("ecr: InvalidParameterException constraint messages diverge from AWS across ten validation paths"). That issue's ten causes cover DeleteLifecyclePolicy, GetLifecyclePolicy, DescribeReplicationBackfillResults, StopReplicationBackfill, StartReplicationBackfill, DescribeImageReplicationStatus, PutImage, DescribePullThroughCacheRules, DescribeRepositoryCreationTemplates and DescribeImageScanFindings; the three operations below (BatchGetRepositoryScanningConfiguration, UpdateImageStorageClass, CreateRepositoryCreationTemplate) are not among them and their replay keys are not registered by it, so a fix verified only against that issue leaves these three unexercised. Each cause below must be closed separately; a fixer should re-replay every fixture#step named under Traces.

=== Cause 1 of 3: BatchGetRepositoryScanningConfiguration's under-length repositoryName clause is prefixed with "Member " ===
AWS: Smithy: BatchGetRepositoryScanningConfiguration.repositoryNames -> ScanningConfigurationRepositoryNameList (required, @length 1..25) whose member is RepositoryName (@length min 2 max 256, @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$); modeled error InvalidParameterException (httpError 400). Recorded message: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'". Fixed text: "Invalid parameter at '<member>' failed to satisfy constraint: 'must have length greater than or equal to <min>'" — with NO "Member " prefix on the clause, and the SINGULAR member name 'repositoryName' even though the input member is the list `repositoryNames`. The variable parts are the member name named in the refusal and the minimum (2), which comes from the model; the rest of the sentence is fixed text.
Emulator: same 400 / InvalidParameterException, message "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'Member must have length greater than or equal to 2'" — the clause carries an extra "Member " prefix AWS does not emit here.
Why: a client that branches on the refusal sentence (an SDK retry/classification rule, a contract test, a log-based alarm keyed on the constraint wording) does not recognise the emulator's sentence, so a correctly-refused request is surfaced as an unknown refusal rather than "your repository name is too short".
Fix: ECR's shared request-validation message formatter, on the path reached from BatchGetRepositoryScanningConfiguration's input validation — emit "Member " only where AWS does (inside a bracketed list-member constraint set), not on this scalar length clause.
Traces: scanning-configuration-lookup-name-bounds#task#4 (same cluster: #task#7).

=== Cause 2 of 3: UpdateImageStorageClass refuses a malformed imageDigest with an emulator-authored sentence that names a member the operation does not have ===
AWS: Smithy: UpdateImageStorageClass.imageId -> ImageIdentifier (required); ImageIdentifier.imageDigest -> ImageDigest, a plain string with no modeled @length or @pattern; modeled error InvalidParameterException (httpError 400). Recorded message: "Invalid parameter at 'imageDigest' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}''" — recorded behavior only for the digest grammar, since the model states no constraint on ImageDigest. The whole sentence including that unanchored, single-quoted regular expression is FIXED text; the only request-derived part is the member name 'imageDigest'. Notably AWS does NOT echo the rejected digest value into the message.
Emulator: same 400 / InvalidParameterException, message "Invalid parameter at 'imageIds' failed to satisfy constraint: imageDigest '<the rejected digest from the request>' must be of the form <algorithm>:<hex digest>" — a hand-authored explanation that (a) names 'imageIds', a list member that exists on BatchGetImage/BatchDeleteImage but NOT on UpdateImageStorageClass (whose member is the singular `imageId`), (b) embeds the rejected value, and (c) drops the quoted constraint clause entirely so no grammar is published.
Why: a client cannot recover the digest grammar AWS publishes in the refusal, and a client that locates the offending request field by the name in the message looks for a member this request never contained — so a form-level error is reported against the wrong field.
Fix: UpdateImageStorageClass's imageId validation — refuse through the shared constraint formatter with AWS's digest regular-expression clause on member 'imageDigest', instead of a bespoke sentence that interpolates the value.
Traces: image-storage-class-update-validation#task#5.

=== Cause 3 of 3: CreateRepositoryCreationTemplate's appliedFor enum violation drops AWS's bracketed list-member constraint set ===
AWS: Smithy: CreateRepositoryCreationTemplate.appliedFor -> RCTAppliedForList (required), a list whose member is the enum RCTAppliedFor with values [REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]; modeled error InvalidParameterException (httpError 400). Recorded message: "Invalid parameter at 'appliedFor' failed to satisfy constraint: 'Member must satisfy constraint: [Member must satisfy enum value set: [REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]]'". For a LIST member AWS wraps the element shape's constraint set in the fixed clause "Member must satisfy constraint: [ ... ]" and reports the element clauses inside those brackets, each itself prefixed "Member ". The variable parts are the declared member name ('appliedFor', from the request) and the enum value set (from the model); the two-layer bracketed wrapper is fixed text.
Emulator: same 400 / InvalidParameterException, message "Invalid parameter at 'appliedFor' failed to satisfy constraint: 'Member must satisfy enum value set: [REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]'" — the outer "Member must satisfy constraint: [...]" layer is missing, so the message reads as a violation of a scalar member rather than of a list element.
Why: a client that parses the bracketed constraint set to learn the element contract of a list member (to build a pre-flight check, or to tell the user which element of the list is wrong) is handed a differently-structured sentence than AWS publishes, and loses the signal that the violation is per-element.
Fix: the list-member branch of ECR's shared validation message formatter — wrap the element shape's clause set in AWS's "Member must satisfy constraint: [ ... ]" layer for enum-valued list members too, not only for length/pattern-valued ones.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#3 (same cluster: ecr-repository-creation-template-kms-key-arn-form#task#2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health 200): 103 fixtures replayed, 778 steps, 734 passed, 44 mismatched, score 94.3%, 29 divergence clusters. All three clusters below are verdict=mismatch with expected_status == actual_status == 400 and the single diverging key $.message; none of them is blocked by a stub and none is reported as owned by an open issue (owned_by: []).

1) scanning-configuration-lookup-name-bounds#task#4 (BatchGetRepositoryScanningConfiguration, 400 -> 400)
   divergence_key: service=ecr|BatchGetRepositoryScanningConfiguration|status=400->400|keys=$.message
   Expected $.message: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'"
   Actual   $.message: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'Member must have length greater than or equal to 2'"
   Also affected in the same cluster: scanning-configuration-lookup-name-bounds#task#7.

2) image-storage-class-update-validation#task#5 (UpdateImageStorageClass, 400 -> 400)
   divergence_key: service=ecr|UpdateImageStorageClass|status=400->400|keys=$.message
   Expected $.message: "Invalid parameter at 'imageDigest' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}''"
   Actual   $.message: "Invalid parameter at 'imageIds' failed to satisfy constraint: imageDigest '<rejected digest from the request>' must be of the form <algorithm>:<hex digest>"
   (The recorded run used the digest 'sha256:' — an algorithm prefix with an empty hex digest. The value is request-derived and is not part of the requirement; AWS's message does not contain it at all.)

3) ecr-repository-creation-template-create-parameter-refusals#task#3 (CreateRepositoryCreationTemplate, 400 -> 400)
   divergence_key: service=ecr|CreateRepositoryCreationTemplate|status=400->400|keys=$.message
   Expected $.message: "Invalid parameter at 'appliedFor' failed to satisfy constraint: 'Member must satisfy constraint: [Member must satisfy enum value set: [REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]]'"
   Actual   $.message: "Invalid parameter at 'appliedFor' failed to satisfy constraint: 'Member must satisfy enum value set: [REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]'"
   Also affected in the same cluster: ecr-repository-creation-template-kms-key-arn-form#task#2.

Smithy consulted (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json):
- BatchGetRepositoryScanningConfiguration.repositoryNames -> ScanningConfigurationRepositoryNameList, required, @length 1..25, member RepositoryName @length 2..256 + @pattern; errors InvalidParameterException (client, httpError 400), RepositoryNotFoundException, ServerException, ValidationException.
- UpdateImageStorageClass.imageId -> ImageIdentifier, required; ImageIdentifier = {imageDigest -> ImageDigest (type string, NO length/pattern), imageTag -> ImageTag @length 1..300}; errors include InvalidParameterException (client, httpError 400). The operation has no 'imageIds' member.
- CreateRepositoryCreationTemplate.appliedFor -> RCTAppliedForList, required, list of enum RCTAppliedFor with values [REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]; errors InvalidParameterException (client, httpError 400), LimitExceededException, ServerException, TemplateAlreadyExistsException, ValidationException.

In all three cases the status (400) and the error code (InvalidParameterException) are already correct; only $.message must change.

## Steps to Reproduce
Against the booted emulator, region us-west-2, account 000000000000 (all requests are signed ECR JSON 1.1 calls; any AWS CLI/SDK works).

Cause 1 — BatchGetRepositoryScanningConfiguration repositoryName under-length:
  aws ecr batch-get-repository-scanning-configuration --repository-names a
  Observe 400 InvalidParameterException. Compare $.message against
    "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'"
  The emulator inserts "Member " before "must have length".

Cause 2 — UpdateImageStorageClass malformed imageDigest:
  aws ecr update-image-storage-class --repository-name <an existing repository> \
      --image-id imageDigest=sha256: --target-storage-class <any modeled value>
  Observe 400 InvalidParameterException. Compare $.message against
    "Invalid parameter at 'imageDigest' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}''"
  The emulator instead names member 'imageIds', echoes the supplied digest, and replaces the quoted regex clause with the prose "must be of the form <algorithm>:<hex digest>". Any malformed digest reproduces it; the specific value must not appear in the message.

Cause 3 — CreateRepositoryCreationTemplate illegal appliedFor value:
  aws ecr create-repository-creation-template --prefix rct-probe \
      --applied-for NOT_A_VALID_VALUE
  Observe 400 InvalidParameterException. Compare $.message against
    "Invalid parameter at 'appliedFor' failed to satisfy constraint: 'Member must satisfy constraint: [Member must satisfy enum value set: [REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]]'"
  The emulator omits the outer "Member must satisfy constraint: [ ... ]" layer.

In every case assert on $.message only: the 400 status and the InvalidParameterException code already match.
