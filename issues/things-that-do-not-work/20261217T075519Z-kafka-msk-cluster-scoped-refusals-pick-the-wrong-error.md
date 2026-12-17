Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-create-assessment-target-instance-type-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-create-assessment-target-instance-type-length kafka-create-assessment-type-outside-enum kafka-list-assessment-findings-max-results-range kafka-update-storage-storage-mode-outside-enum kafka-topic-reassignment-describe-unknown-ids
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|CreateAssessment|4xx->4xx|$.invalidParameter
Issue-Key: kafka|CreateAssessment|4xx->4xx|$.message
Issue-Key: kafka|CreateAssessment|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|CreateAssessment|4xx->4xx|status
Issue-Key: kafka|ListAssessmentFindings|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|ListAssessmentFindings|4xx->4xx|status
Issue-Key: kafka|UpdateStorage|4xx->4xx|$.invalidParameter
Issue-Key: kafka|UpdateStorage|4xx->4xx|$.message
Issue-Key: kafka|UpdateStorage|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|UpdateStorage|4xx->4xx|status
Issue-Key: kafka|DescribeTopicReassignment|4xx->4xx|$.message
Issue-Related: 20261217T075519Z-kafka-msk-list-pagination-maxresults-refusals-omit-invalidparameter-and.md
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: eae8cc0f40ac2fdc2ef53ffbe4538195f82542d7

# MSK cluster-scoped refusals pick the wrong error class and the generic not-found sentence instead of the modeled per-field refusal (6 causes)

> _Note: this issue was identified against the code base at commit `eae8cc0f40ac2fdc2ef53ffbe4538195f82542d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssessment

## Description
SIX net-new root causes from the wire replay of simparity-wire-aws-v1, all in the kafka (MSK) service. None carries a stub_path or an owned_by. The shared fault: for a cluster-scoped call the emulator decides WHICH refusal to emit from the cluster lookup alone — it answers a blanket 404 NotFoundException with the generic sentence 'The requested resource doesn't exist.' (apostrophe U+2019) where MSK emits a field-specific 400 BadRequestException, answers a 400 where MSK answers 404, and never interpolates the resource the refusal is about. Adjacent open kafka issues that do NOT cover any of these: 20261213T194033Z-kafka-msk-resource-not-found-refusals-diverge-on-the.md (owns the UpdateConnectivity 403 and the DescribeReplicator 'Invalid parameter replicatorArn' prefix, which are excluded here), 20261214T101811Z-kafka-msk-deletereplicator-not-found-message-carries-an-invalid.md (DeleteReplicator), 20261216T210351Z-kafka-msk-control-plane-diverges-on-six-contracts-assessment.md (behavioral: Start/StopTopicReassignment on an absent cluster, assessment ARN shape, off-enum CREATE refusals — not the read paths or the operations below). A fixer must close all six causes before submitting.

=== Cause 1 of 6: CreateAssessment validates the cluster ARN before AssessmentParameters.TargetInstanceType, so an over-long target type is answered 404 clusterArn instead of 400 targetInstanceType ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models CreateAssessment as POST /v1/clusters/{ClusterArn}/assessments with BadRequestException(400) and NotFoundException(404) among its errors, both carrying InvalidParameter and Message. Recorded behavior: a request whose AssessmentParameters.TargetInstanceType is outside the accepted length is refused 400 BadRequestException with `invalidParameter` = 'targetInstanceType' and the message 'The targetInstanceType value is not valid.' — all fixed text — and this body-level refusal is emitted even when the ClusterArn names no cluster, i.e. the parameter check precedes the cluster lookup.
Emulator: 404 NotFoundException with `invalidParameter` = 'clusterArn', message 'The requested resource doesn't exist.' and x-amzn-errortype 'NotFoundException'.
Why: the status and parameter select the client's branch — a 400 naming targetInstanceType is a fix-your-request signal, a 404 on clusterArn sends the caller hunting for a missing cluster; input-validation tests of the assessment API therefore exercise the wrong path and never see the real refusal.
Fix: the validation order in the CreateAssessment handler in the kafka crate — validate AssessmentParameters members and emit the modeled BadRequestException before resolving ClusterArn.
Traces: kafka-create-assessment-target-instance-type-length#task#2 (also #task#3).

=== Cause 2 of 6: CreateAssessment's absent-cluster refusal does not name the cluster ===
AWS: CreateAssessment models NotFoundException(404). Recorded behavior: for a well-formed own-account cluster ARN that resolves to no cluster, the refusal message is 'The cluster specified in the request does not exist.' — fixed text, no interpolation.
Emulator: the status and error code are right but the message is the generic 'The requested resource doesn't exist.'
Why: the message is the only thing distinguishing 'no such cluster' from every other 404 this API can emit, since all of them are NotFoundException; log-based alerting and runbooks matching MSK's recorded sentence never fire.
Fix: the not-found construction in the CreateAssessment handler in the kafka crate.
Traces: kafka-create-assessment-target-instance-type-length#task#4 (also kafka-create-assessment-type-outside-enum#task#2).

=== Cause 3 of 6: CreateAssessment with an assessmentType outside the modeled enum answers the generic parameter sentence instead of 'Invalid request body' ===
AWS: Smithy models CreateAssessment.AssessmentType as a required enum member (target AssessmentType) deserialized from the JSON body. Recorded behavior: a token outside that enum is refused HTTP 400 with the message 'Invalid request body' — fixed text, naming no member, which is what a body-deserialization failure produces.
Emulator: 400 with 'One or more of the parameters are not valid.' — MSK's parameter-validation sentence, used for a case MSK treats as a body-parse failure.
Why: the two sentences mark different failure classes (the request could not be deserialized vs a parameter value was rejected); a client or operator reading the emulator's answer attributes the failure to a validated parameter and looks for an invalidParameter member that is never there.
Fix: the request-deserialization path for CreateAssessment in the kafka crate — an unmodeled enum token must yield the body-parse refusal text, not the parameter-validation text.
Traces: kafka-create-assessment-type-outside-enum#task#1.

=== Cause 4 of 6: ListAssessmentFindings validates maxResults before resolving the cluster/assessment, so an unknown resource is answered 400 instead of 404 ===
AWS: Smithy models ListAssessmentFindings as GET /v1/clusters/{ClusterArn}/assessments/{AssessmentArn}/findings with both BadRequestException(400) and NotFoundException(404). Recorded behavior: when the path resources do not exist, MSK answers 404 NotFoundException with 'The requested resource doesn't exist.' even though the request also carries an out-of-range maxResults — the resource lookup wins over the page-size check on this operation.
Emulator: 400 BadRequestException with 'One or more of the parameters are not valid.'
Why: the inverse of Cause 1 — a client polling an assessment's findings cannot tell that its assessment/cluster is gone, and retry logic that treats 400 as a client-fix and 404 as terminal takes the wrong branch.
Fix: the ordering of resource resolution vs query-parameter validation in the ListAssessmentFindings handler in the kafka crate.
Traces: kafka-list-assessment-findings-max-results-range#task#2 (also #task#4).

=== Cause 5 of 6: UpdateStorage answers an unsupported storageMode with 404 clusterArn instead of 400 storageMode ===
AWS: Smithy models UpdateStorage as PUT /v1/clusters/{ClusterArn}/storage with StorageMode (enum) in the body and BadRequestException(400)/NotFoundException(404) among its errors. Recorded behavior: a request asking for a storage mode the service will not apply is refused 400 BadRequestException with `invalidParameter` = 'storageMode' and the message "Updating storage to <mode> isn't supported." — fixed text 'Updating storage to ' and " isn't supported." around the storage-mode token copied from the request.
Emulator: 404 NotFoundException, `invalidParameter` = 'clusterArn', message 'The requested resource doesn't exist.', x-amzn-errortype 'NotFoundException'.
Why: a client validating its storage-tiering workflow never learns the mode is unsupported; it reads a missing cluster instead, and the refusal that real MSK produces for this class is unreachable.
Fix: the UpdateStorage handler in the kafka crate — validate StorageMode and emit the modeled BadRequestException naming storageMode before (or independently of) the cluster lookup.
Traces: kafka-update-storage-storage-mode-outside-enum#task#3.

=== Cause 6 of 6: DescribeTopicReassignment's absent-cluster refusal does not name the cluster ===
AWS: Smithy models DescribeTopicReassignment as GET /v1/clusters/{ClusterArn}/topic-reassignments/{TopicReassignmentOperationArn} with NotFoundException(404). Recorded behavior: when the ClusterArn resolves to no cluster the message is "The cluster <cluster-arn> doesn't exist." — fixed text 'The cluster ' and " doesn't exist." around the ClusterArn copied verbatim from the request path.
Emulator: 404 NotFoundException with the generic 'The requested resource doesn't exist.', the cluster ARN never interpolated.
Why: the absent-cluster case becomes indistinguishable from an unknown reassignment-operation id, which is the other 404 this operation emits; a client that distinguishes them by message text (the only discriminator) cannot.
Fix: the not-found construction in the DescribeTopicReassignment handler in the kafka crate — name the cluster when ClusterArn resolves to nothing, keep the generic sentence for an unresolvable operation ARN.
Traces: kafka-topic-reassignment-describe-unknown-ids#task#1.

Requirement vs per-run values: required are the statuses, error codes, the invalidParameter token and the fixed text of each message, with the cluster ARN / storage-mode token interpolated from the request. NOT requirements: the generated cluster names, uuids, account id, region, timestamps or request ids of any single recorded run.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout: 308/342 steps passed, 34 mismatched, score 90.1%.

Cause 1 — kafka-create-assessment-target-instance-type-length#task#2 (CreateAssessment, affected also #task#3):
  status: expected 400, got 404
  $.invalidParameter: value_mismatch (expected 'targetInstanceType', got 'clusterArn')
  $.message: value_mismatch (expected 'The targetInstanceType value is not valid.', got 'The requested resource doesn't exist.')
  $headers.x-amzn-errortype: got 'NotFoundException'
Cause 2 — kafka-create-assessment-target-instance-type-length#task#4 (CreateAssessment, affected also kafka-create-assessment-type-outside-enum#task#2), status 404 -> 404:
  $.message: value_mismatch (expected 'The cluster specified in the request does not exist.', got 'The requested resource doesn't exist.')
Cause 3 — kafka-create-assessment-type-outside-enum#task#1 (CreateAssessment), status 400 -> 400:
  $.message: value_mismatch (expected 'Invalid request body', got 'One or more of the parameters are not valid.')
Cause 4 — kafka-list-assessment-findings-max-results-range#task#2 (ListAssessmentFindings, affected also #task#4):
  status: expected 404, got 400
  $.message: value_mismatch (expected 'The requested resource doesn't exist.', got 'One or more of the parameters are not valid.')
  $headers.x-amzn-errortype: got 'BadRequestException'
Cause 5 — kafka-update-storage-storage-mode-outside-enum#task#3 (UpdateStorage):
  status: expected 400, got 404
  $.invalidParameter: value_mismatch (expected 'storageMode', got 'clusterArn')
  $.message: value_mismatch (expected "Updating storage to LOCAL isn't supported.", got 'The requested resource doesn't exist.')
  $headers.x-amzn-errortype: got 'NotFoundException'
Cause 6 — kafka-topic-reassignment-describe-unknown-ids#task#1 (DescribeTopicReassignment), status 404 -> 404:
  $.message: value_mismatch (expected "The cluster <cluster-arn> doesn't exist.", got 'The requested resource doesn't exist.') — the recorded run's ARN was arn:aws:kafka:us-west-2:000000000000:cluster/<generated-name>/<uuid>, interpolated from the request path; only the template is the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with the kafka service mounted, then replay simparity-wire-aws-v1.
2. Cause 1: POST /v1/clusters/{clusterArn}/assessments with assessmentParameters.targetInstanceType set to an over-long value. Assert 400 BadRequestException, invalidParameter 'targetInstanceType', message 'The targetInstanceType value is not valid.' — including when the clusterArn names no cluster.
3. Cause 2: POST the same endpoint with a valid body but a well-formed own-account clusterArn no cluster exists for. Assert 404 NotFoundException with message 'The cluster specified in the request does not exist.'
4. Cause 3: POST the same endpoint with assessmentType set to a token outside the modeled enum. Assert 400 with message 'Invalid request body'.
5. Cause 4: GET /v1/clusters/{unknown clusterArn}/assessments/{unknown assessmentArn}/findings?maxResults=<out of 1..500>. Assert 404 NotFoundException with 'The requested resource doesn't exist.' — the resource lookup must win over the maxResults check.
6. Cause 5: PUT /v1/clusters/{clusterArn}/storage with storageMode set to an unsupported mode. Assert 400 BadRequestException, invalidParameter 'storageMode', message "Updating storage to <mode> isn't supported."
7. Cause 6: GET /v1/clusters/{absent clusterArn}/topic-reassignments/{any operation arn}. Assert 404 NotFoundException with "The cluster <that ARN> doesn't exist.", while an unknown operation ARN on an existing cluster keeps answering 'The requested resource doesn't exist.'
8. Re-replay: kafka-create-assessment-target-instance-type-length#task#2, #task#3, #task#4; kafka-create-assessment-type-outside-enum#task#1, #task#2; kafka-list-assessment-findings-max-results-range#task#2, #task#4; kafka-update-storage-storage-mode-outside-enum#task#3; kafka-topic-reassignment-describe-unknown-ids#task#1.
