Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__kms.decrypt-method-with-other-encryption-context-rejected-matching-context-opens
Issue-Key: apigateway__kms.decrypt-method-with-other-encryption-context-rejected-matching-context-opens|_signed_until_ok#19|Timeout|time.sleep(min(2 * 1.6**attempt, 15))
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.kms#TrentService
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# A KMS Decrypt method integration never answers: the encryption-context check never completes

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Decrypt

## Description
Cause 1 of 1: the flow that proves a KMS Decrypt behind an API Gateway method refuses a mismatched encryption context never reaches an answer.

AWS: Decrypt with an EncryptionContext that differs from the one used at Encrypt is refused (InvalidCiphertextException), while the matching context decrypts and returns the plaintext; driven through a deployed stage this completes in seconds.

Emulator: the check is killed after its 60 s budget (Check timed out after 60.0s) — no answer is produced for either the mismatched or the matching context, so neither the refusal nor the success path can be observed. Recorded behavior only: the replay shows no status or error code because nothing was answered in time.

Why: a client calling Decrypt through a stage gets no response at all rather than a refusal or a plaintext, which is indistinguishable from a hung service.

Fix: the apigateway-to-kms integration path for Decrypt (the AWS-service integration's request/response handling) — it must answer within a normal request budget.

Traces: the failing check below.

## Evidence
Expected: Decrypt through the stage with a non-matching EncryptionContext -> a refusal; with the matching context -> the plaintext, both within the request budget.
Actual: Error: Check timed out after 60.0s — the check's process was killed with no answer recorded.

## Steps to Reproduce
1. Create a KMS key and Encrypt a value with an EncryptionContext.
2. Build a REST API method whose AWS-service integration calls kms Decrypt and deploy it.
3. Invoke the stage with a different EncryptionContext, then with the matching one, and observe that neither call is answered within 60 s.
