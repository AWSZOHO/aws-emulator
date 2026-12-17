Issue-Source: trace-sweep-divergence
Issue-Trace: advanced-prompt-optimization-jobs-next-token-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: advanced-prompt-optimization-jobs-next-token-length-edge bedrock-ar-policy-get-arn-length-bound bedrock-ar-policy-get-arn-pattern bedrock-list-build-workflows-arn-and-token-pattern bedrock-list-build-workflows-token-length-bound bedrock-list-model-invocation-jobs-filter-and-page-size-edges bedrock-list-model-invocation-jobs-filter-enum-edges bedrock-list-model-invocation-jobs-filter-pattern-edges bedrock-project-data-retention-storage-refusals bedrock-project-retention-storage-destination-mismatch bedrock-provisioned-throughputs-sort-by-enum bedrock-reasoning-test-case-delete-id-and-arn-pattern bedrock-reasoning-test-case-list-arn-and-token-pattern bedrock-reasoning-test-case-list-token-length-max prompt-router-get-arn-length-edge prompt-router-delete-arn-length-edge
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAdvancedPromptOptimizationJobs|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicy|4xx->4xx|$.message
Issue-Key: bedrock|ListAutomatedReasoningPolicyBuildWorkflows|4xx->4xx|$.message
Issue-Key: bedrock|ListModelInvocationJobs|4xx->4xx|$.message
Issue-Key: bedrock|PutProjectDataRetentionStorage|4xx->4xx|$.message
Issue-Key: bedrock|ListProvisionedModelThroughputs|4xx->4xx|$.message
Issue-Key: bedrock|DeleteAutomatedReasoningPolicyTestCase|4xx->4xx|$.message
Issue-Key: bedrock|ListAutomatedReasoningPolicyTestCases|4xx->4xx|$.message
Issue-Key: bedrock|GetPromptRouter|4xx->4xx|$.message
Issue-Key: bedrock|DeletePromptRouter|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock ValidationException messages echo the rejected value where AWS omits it

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicy

## Description
The bedrock crate's shared constraint-validation layer interpolates the rejected value into every ValidationException message: "1 validation error detected: Value '<the request value>' at '<member>' failed to satisfy constraint: <clause>". For these members AWS renders the same refusal WITHOUT the value: "1 validation error detected: Value at '<member>' failed to satisfy constraint: <clause>". Fixed text of the message class is "<n> validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: " and the constraint clause ("Member must have length less than or equal to <max>", "Member must satisfy regular expression pattern: <pattern>", "Member must satisfy enum value set: [...]", "Member must not be null"); the variable parts are the member path and the bound/pattern/value-set taken from the model. The request value itself is NOT part of AWS's template for these members. 10 net-new causes, one per operation whose refusal text diverges this way.

Cause 1 of 10: ListAdvancedPromptOptimizationJobs / nextToken
AWS: 400 ValidationException with message "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2048" (recorded response; Smithy: PaginationToken @length min 1 max 2048).
Emulator: 400 with the same clause but the full 2049-character token interpolated after "Value ".
Why: a client that asserts on, logs or hashes the refusal text sees a message whose length and content depend on the request; oversized tokens get echoed back verbatim.
Fix: the shared ValidationException message renderer used by this operation's input validation.
Traces: advanced-prompt-optimization-jobs-next-token-length-edge#task#1.

Cause 2 of 10: GetAutomatedReasoningPolicy / policyArn (pattern)
AWS: 400 ValidationException "1 validation error detected: Value at 'policyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?" (recorded; Smithy: AutomatedReasoningPolicyArn @pattern).
Emulator: same status and clause, with the offending ARN interpolated after "Value ".
Why: as above.
Fix: same renderer, reached from GetAutomatedReasoningPolicy's input validation.
Traces: bedrock-ar-policy-get-arn-length-bound#task#3 (cluster of 5 steps across bedrock-ar-policy-get-arn-length-bound and bedrock-ar-policy-get-arn-pattern).

Cause 3 of 10: ListAutomatedReasoningPolicyBuildWorkflows / policyArn (pattern)
AWS: 400 ValidationException "1 validation error detected: Value at 'policyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?".
Emulator: same, with the ARN interpolated.
Why: as above.
Fix: ListAutomatedReasoningPolicyBuildWorkflows input validation / shared renderer.
Traces: bedrock-list-build-workflows-arn-and-token-pattern#task#2 (cluster of 5 steps, also bedrock-list-build-workflows-token-length-bound).

Cause 4 of 10: ListModelInvocationJobs / nameContains (length)
AWS: 400 ValidationException "1 validation error detected: Value at 'nameContains' failed to satisfy constraint: Member must have length less than or equal to 63".
Emulator: same, with the 64-character name filter interpolated.
Why: as above.
Fix: ListModelInvocationJobs input validation / shared renderer.
Traces: bedrock-list-model-invocation-jobs-filter-and-page-size-edges#task#1 (cluster of 5 steps across the filter-enum/filter-pattern fixtures).

Cause 5 of 10: PutProjectDataRetentionStorage / storageDestination (required)
AWS: 400 ValidationException "1 validation error detected: Value at 'storageDestination' failed to satisfy constraint: Member must not be null".
Emulator: "1 validation error detected: Value null at 'storageDestination' failed to satisfy constraint: Member must not be null" — it renders the literal "null" where AWS renders nothing.
Why: a null-member refusal is the commonest client assertion; the extra token breaks exact-match handling.
Fix: the null/required branch of the shared renderer.
Traces: bedrock-project-data-retention-storage-refusals#task#6 (cluster of 3 steps, also bedrock-project-retention-storage-destination-mismatch).

Cause 6 of 10: ListProvisionedModelThroughputs / sortBy (enum)
AWS: 400 ValidationException "1 validation error detected: Value at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [CreationTime]" (recorded; Smithy: SortByProvisionedModels values [CreationTime]).
Emulator: same clause with the rejected enum token interpolated after "Value ".
Why: as above.
Fix: the enum branch of the shared renderer.
Traces: bedrock-provisioned-throughputs-sort-by-enum#task#3 (cluster of 2 steps).

Cause 7 of 10: DeleteAutomatedReasoningPolicyTestCase / policyArn (pattern)
AWS: 400 ValidationException "1 validation error detected: Value at 'policyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?" (Smithy: DeleteAutomatedReasoningPolicyTestCase.policyArn @pattern).
Emulator: same, with the ARN (version suffix ":0") interpolated.
Why: as above.
Fix: DeleteAutomatedReasoningPolicyTestCase input validation / shared renderer.
Traces: bedrock-reasoning-test-case-delete-id-and-arn-pattern#task#2.

Cause 8 of 10: ListAutomatedReasoningPolicyTestCases / policyArn (pattern)
AWS: 400 ValidationException with the same 'policyArn' pattern clause and no value.
Emulator: same, with the ARN interpolated.
Why: as above.
Fix: ListAutomatedReasoningPolicyTestCases input validation / shared renderer.
Traces: bedrock-reasoning-test-case-list-arn-and-token-pattern#task#2 (cluster of 5 steps, also bedrock-reasoning-test-case-list-token-length-max).

Cause 9 of 10: GetPromptRouter / promptRouterArn (length)
AWS: 400 ValidationException "1 validation error detected: Value at 'promptRouterArn' failed to satisfy constraint: Member must have length less than or equal to 2048".
Emulator: same, with the over-long prompt-router ARN interpolated.
Why: as above.
Fix: GetPromptRouter input validation / shared renderer.
Traces: prompt-router-get-arn-length-edge#task#1.

Cause 10 of 10: DeletePromptRouter / promptRouterArn (length)
AWS: 400 ValidationException "1 validation error detected: Value at 'promptRouterArn' failed to satisfy constraint: Member must have length less than or equal to 2048".
Emulator: same, with the over-long ARN interpolated.
Why: as above.
Fix: DeletePromptRouter input validation / shared renderer.
Traces: prompt-router-delete-arn-length-edge#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 10 mismatch clusters, all status 400 -> 400 with key $.message. Representative: advanced-prompt-optimization-jobs-next-token-length-edge#task#1 — expected "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2048"; got "1 validation error detected: Value 'tttt...(2049 chars)' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2048". Same shape for policyArn (bedrock-ar-policy-get-arn-length-bound#task#3, bedrock-list-build-workflows-arn-and-token-pattern#task#2, bedrock-reasoning-test-case-delete-id-and-arn-pattern#task#2, bedrock-reasoning-test-case-list-arn-and-token-pattern#task#2), nameContains (bedrock-list-model-invocation-jobs-filter-and-page-size-edges#task#1), sortBy (bedrock-provisioned-throughputs-sort-by-enum#task#3), promptRouterArn (prompt-router-get-arn-length-edge#task#1, prompt-router-delete-arn-length-edge#task#1) and the null case (bedrock-project-data-retention-storage-refusals#task#6: expected "Value at 'storageDestination'", got "Value null at 'storageDestination'").

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the listed wire fixtures (e.g. advanced-prompt-optimization-jobs-next-token-length-edge, step task#1: ListAdvancedPromptOptimizationJobs with a 2049-character nextToken). 3. Compare $.message in the 400 ValidationException body against the recorded response: the emulator inserts "Value '<request value>' at" where AWS renders "Value at".
