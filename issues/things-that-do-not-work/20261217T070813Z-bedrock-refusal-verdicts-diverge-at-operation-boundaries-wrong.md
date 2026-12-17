Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-test-workflow-test-case-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-test-workflow-test-case-refusals bedrock-create-evaluation-job-name-description-pattern bedrock-evaluation-job-batch-delete-identifier-count-bound bedrock-export-reasoning-policy-arn-version-pattern bedrock-get-custom-model-deployment-identifier-length bedrock-prompt-optimization-job-get-identifier-pattern-edge bedrock-reasoning-test-case-delete-id-and-arn-pattern
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|StartAutomatedReasoningPolicyTestWorkflow|4xx->4xx|$.message
Issue-Key: bedrock|StartAutomatedReasoningPolicyTestWorkflow|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|StartAutomatedReasoningPolicyTestWorkflow|4xx->4xx|status
Issue-Key: bedrock|CreateEvaluationJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|CreateEvaluationJob|4xx->4xx|status
Issue-Key: bedrock|BatchDeleteEvaluationJob|4xx->2xx|$.message
Issue-Key: bedrock|BatchDeleteEvaluationJob|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock|BatchDeleteEvaluationJob|4xx->2xx|status
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|$.Message
Issue-Key: bedrock|GetCustomModelDeployment|4xx->4xx|$.Message
Issue-Key: bedrock|GetCustomModelDeployment|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|GetCustomModelDeployment|4xx->4xx|status
Issue-Key: bedrock|GetAdvancedPromptOptimizationJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|GetAdvancedPromptOptimizationJob|4xx->4xx|status
Issue-Key: bedrock|DeleteAutomatedReasoningPolicyTestCase|4xx->2xx|$
Issue-Key: bedrock|DeleteAutomatedReasoningPolicyTestCase|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock|DeleteAutomatedReasoningPolicyTestCase|4xx->2xx|status
Issue-Related: 20261217T070813Z-bedrock-answers-404-resourcenotfoundexception-where-aws-refuses-a.md
Issue-Related: 20261217T070813Z-bedrock-multi-error-validationexception-lists-constraint-failures-in.md
Issue-Related: 20261217T070813Z-bedrock-validationexception-messages-omit-the-rejected-value-and.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock refusal verdicts diverge at operation boundaries: wrong class, missing and premature

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteEvaluationJob

## Description
Seven operations settle a refusal at the wrong status/error class entirely: a cross-account resource read that AWS answers 403, a validation refusal AWS answers 400 that the emulator accepts (202), and lookups whose verdicts are swapped. Status and error code are requirements (Smithy: AccessDeniedException @httpError 403, ValidationException 400, ResourceNotFoundException 404; BatchDeleteEvaluationJob and DeleteAutomatedReasoningPolicyTestCase carry @http code 202 on SUCCESS only). 7 net-new causes.

Cause 1 of 7: StartAutomatedReasoningPolicyTestWorkflow — unknown testCaseId
AWS: 404 ResourceNotFoundException, message "Provided test case id <testCaseId> does not exist" — fixed text "Provided test case id " / " does not exist", id from the request.
Emulator: 400 with x-amzn-errortype ValidationException and "Test case: <testCaseId> not found".
Why: an absent referenced test case is a not-found condition; a client retry/branch on 404 vs 400 takes the wrong path, and the message is reworded.
Fix: StartAutomatedReasoningPolicyTestWorkflow's test-case resolution — raise ResourceNotFoundException, not ValidationException.
Traces: automated-reasoning-test-workflow-test-case-refusals#task#4.

Cause 2 of 7: CreateEvaluationJob — unassumable roleArn
AWS: 400 ValidationException, message "The request processing failed due to access denied exception when attempting to assume roleArn: <roleArn>. Please review your Bedrock IAM role, make changes if required and retry." — fixed text around the roleArn taken from the request.
Emulator: 403 with x-amzn-errortype AccessDeniedException and "Cross-account pass role is not allowed.".
Why: AWS reports this as a request-validation failure at 400; a client treating 403 as a credentials problem retries or re-authenticates instead of fixing the role.
Fix: CreateEvaluationJob's role validation — the assume-role failure path and its message.
Traces: bedrock-create-evaluation-job-name-description-pattern#task#1.

Cause 3 of 7: BatchDeleteEvaluationJob — all identifiers unsupported for batch deletion
AWS: 400 ValidationException, "All provided evaluation jobs in the request are not supported by batch deletion. Please re-submit with evaluation jobs that exists and under FAILED COMPLETED STOPPED status." (fixed text).
Emulator: 202 with no error body at all ($.message missing, no x-amzn-errortype) — the request is accepted.
Why: the client believes a batch delete was accepted when AWS refused it; nothing is deleted and no error surfaces.
Fix: BatchDeleteEvaluationJob's handler — the pre-delete eligibility check.
Traces: bedrock-evaluation-job-batch-delete-identifier-count-bound#task#2.

Cause 4 of 7: ExportAutomatedReasoningPolicyVersion — ARN from another account
AWS: 403 AccessDeniedException, body member "Message" = "The provided resource ARN is from a different account." (fixed text).
Emulator: 404 ResourceNotFoundException, "Policy does not exist".
Why: a cross-account ARN is an authorization failure, not a missing resource; the emulator also moves the text from "Message" to its own not-found sentence.
Fix: ExportAutomatedReasoningPolicyVersion's ARN account check, before the state lookup.
Traces: bedrock-export-reasoning-policy-arn-version-pattern#task#6.

Cause 5 of 7: GetCustomModelDeployment — ARN from another account
AWS: 403 AccessDeniedException, "Message": "The provided resource ARN is from a different account.".
Emulator: 404 ResourceNotFoundException, "no custom model deployment <arn> exists in this account".
Why / Fix: as cause 4, in GetCustomModelDeployment.
Traces: bedrock-get-custom-model-deployment-identifier-length#task#5.

Cause 6 of 7: GetAdvancedPromptOptimizationJob — ARN from another account
AWS: 403 AccessDeniedException, "The provided resource ARN is from a different account.".
Emulator: 404 ResourceNotFoundException, "Cannot find advanced prompt optimization job <arn>.".
Why / Fix: as cause 4, in GetAdvancedPromptOptimizationJob.
Traces: bedrock-prompt-optimization-job-get-identifier-pattern-edge#task#3.

Cause 7 of 7: DeleteAutomatedReasoningPolicyTestCase — unknown testCaseId accepted
AWS: 404 ResourceNotFoundException, "TestCase with testCaseId: <testCaseId> and policyArn: <policyArn> not found" — fixed text "TestCase with testCaseId: " / " and policyArn: " / " not found", values from the request.
Emulator: 202 with an empty body and no x-amzn-errortype — the delete of a non-existent test case is accepted.
Why: the client believes a test case was deleted that never existed, masking a wrong id.
Fix: DeleteAutomatedReasoningPolicyTestCase's handler — look the test case up before answering 202.
Traces: bedrock-reasoning-test-case-delete-id-and-arn-pattern#task#5.

## Evidence
Replay of simparity-wire-aws-v1, 7 mismatch clusters with status divergences. automated-reasoning-test-workflow-test-case-refusals#task#4: expected 404, got 400; expected 'Provided test case id LATE7FEE2XQZ does not exist', got 'Test case: LATE7FEE2XQZ not found'; errortype ValidationException. bedrock-create-evaluation-job-name-description-pattern#task#1: expected 400, got 403 AccessDeniedException 'Cross-account pass role is not allowed.'. bedrock-evaluation-job-batch-delete-identifier-count-bound#task#2: expected 400 with the batch-deletion refusal message, got 202 with no message. bedrock-export-reasoning-policy-arn-version-pattern#task#6, bedrock-get-custom-model-deployment-identifier-length#task#5, bedrock-prompt-optimization-job-get-identifier-pattern-edge#task#3: expected 403 with $.Message 'The provided resource ARN is from a different account.', got 404 ResourceNotFoundException. bedrock-reasoning-test-case-delete-id-and-arn-pattern#task#5: expected 404 with the TestCase-not-found body, got 202 and an empty body.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay each listed fixture step, e.g. bedrock-evaluation-job-batch-delete-identifier-count-bound task#2 (BatchDeleteEvaluationJob over jobs that are not batch-deletable) and bedrock-get-custom-model-deployment-identifier-length task#5 (GetCustomModelDeployment on a deployment ARN from another account). 3. Compare HTTP status, x-amzn-errortype and the body message with the recorded response.
