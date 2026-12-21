Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: imagebuilder__kms.workflow-under-a-key-policy-denying-generate-data-key-rejected imagebuilder__kms.get-workflow-under-a-key-policy-denying-decrypt-rejected
Issue-Key: imagebuilder__kms.workflow-under-a-key-policy-denying-generate-data-key-rejected|_refusal#15|AssertionError|raise AssertionError(f"workflow {name!r} was created under the denying key policy: {arn!r}")
Issue-Key: imagebuilder__kms.get-workflow-under-a-key-policy-denying-decrypt-rejected|_until#13|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder com.amazonaws.kms#TrentService
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# imagebuilder__kms: workflow documents are never encrypted with the customer key — CreateWorkflow and GetWorkflow ignore the KMS key policy, so neither the GenerateDataKey nor the Decrypt deny is honored

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflow

## Description
Image Builder stores a workflow document encrypted under the key named by kmsKeyId, which means it must obtain a data key on write and decrypt it on read as the caller. The emulator keeps the document in the clear, so a key policy that denies those KMS actions changes nothing. Two causes, one per call direction.

Cause 1 of 2: CreateWorkflow with kmsKeyId does not obtain a data key, so a key policy denying kms:GenerateDataKey for that workflow's ARN does not refuse the create.
AWS: CreateWorkflow accepts kmsKeyId (Smithy: CreateWorkflow.kmsKeyId, NonEmptyString length 1..1024) and encrypts `data` under it (https://docs.aws.amazon.com/imagebuilder/latest/userguide/data-protection.html). When the key policy denies GenerateDataKey for the workflow being created, the call is refused with HTTP 400 `InvalidParameterValueException` and the message "The value supplied for parameter 'kmsKeyId' is not valid. Master Key <kmsKeyId> unable to generate data key" (recorded behavior only — the operation's modeled errors do not name it). Fixed text apart from the key ARN, which is the value the request sent in kmsKeyId; a sibling workflow outside the deny is created normally, and the refused name is not readable afterwards.
Emulator: HTTP 200 — the workflow is created under the denying key policy ('arn:aws:imagebuilder:<region>:<account>:workflow/test/<name>/1.0.0/1' in the replay).
Traces: imagebuilder__kms.workflow-under-a-key-policy-denying-generate-data-key-rejected.

Cause 2 of 2: GetWorkflow does not decrypt the document as the caller, so a key policy denying kms:Decrypt never refuses the read.
AWS: GetWorkflow returns workflow.data by decrypting it under the workflow's key; once the key policy denies Decrypt for that workflow's ARN, the read is refused with HTTP 400 `InvalidParameterValueException` and the wholly fixed message "The value supplied for parameter 'kmsKeyId' is not valid. Unable to decrypt any data key", while a sibling workflow outside the deny keeps reading back its document and lifting the deny restores the read (recorded behavior only).
Emulator: GetWorkflow keeps answering HTTP 200 with the plaintext document forever; the check polls for the refusal and the check is killed at its 60 s budget (replay verdict: "Check timed out after 60.0s" on the poll of GetWorkflow after PutKeyPolicy).
Why: a client relying on Image Builder's customer-managed-key protection sees workflow documents that remain readable after access to the key has been revoked, and gets no refusal to handle — a confidentiality behavior reported as working when it is absent. The create side also lets a workflow exist that AWS would never have stored.
Fix: the kmsKeyId path of the CreateWorkflow and GetWorkflow handlers — the cross-service calls into the kms store (GenerateDataKey on write, Decrypt on read, evaluated against the key policy in force) and the refusal wording minted when they are denied.

## Evidence
Cause 1 expected: ('InvalidParameterValueException', "The value supplied for parameter 'kmsKeyId' is not valid. Master Key <key-arn> unable to generate data key"); actual: HTTP 200, AssertionError "workflow '<name>' was created under the denying key policy: 'arn:aws:imagebuilder:us-west-2:<account>:workflow/test/<name>/1.0.0/1'".
Cause 2 expected: ('InvalidParameterValueException', "The value supplied for parameter 'kmsKeyId' is not valid. Unable to decrypt any data key") once the Decrypt deny is in force; actual: GetWorkflow keeps returning the document, the check's poll never terminates and the replay reports "Check timed out after 60.0s".

## Steps to Reproduce
1. imagebuilder__kms.workflow-under-a-key-policy-denying-generate-data-key-rejected: kms.create_key, CreateWorkflow(kmsKeyId=key) for a control name, put_key_policy denying kms:GenerateDataKey for the sealed workflow's ARN, then CreateWorkflow for the sealed name.
2. imagebuilder__kms.get-workflow-under-a-key-policy-denying-decrypt-rejected: create two workflows under one key, put_key_policy denying kms:Decrypt for one workflow's ARN, then poll GetWorkflow on it.
