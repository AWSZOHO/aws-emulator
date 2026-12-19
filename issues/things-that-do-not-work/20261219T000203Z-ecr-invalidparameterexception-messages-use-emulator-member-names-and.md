Issue-Source: trace-sweep-divergence
Issue-Trace: describe-repositories-name-list-count-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: describe-repositories-name-list-count-bound ecr-batch-delete-image-tag-length-bound ecr-set-repository-policy-length-bounds
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|DescribeRepositories|4xx->4xx|$.message
Issue-Key: ecr|BatchDeleteImage|4xx->4xx|$.message
Issue-Key: ecr|SetRepositoryPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# ECR InvalidParameterException messages use emulator member names and constraint wording, not AWS's

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
Three constraint refusals that carry the right error class and HTTP status but a message AWS never emits: the emulator names the input member as spelled in the request (or no path at all) instead of the shape/path AWS names, and prefixes the constraint clause with 'Member must'. The message of an AWS error is part of its contract, so each of these is its own defect. Three causes, all to be closed before submitting. Related but distinct: the open behavioral issue 20261217T001232Z-ecr-control-plane-refusals-are-emulator-worded-or.md covers tag/lifecycle/layer-part/scan wording; it does not cover these three operations.

Cause 1 of 3: DescribeRepositories' repositoryNames count bound names the wrong member and adds 'Member'.
AWS: Smithy — DescribeRepositories.repositoryNames targets RepositoryNameList @length min 1 max 100; the operation models InvalidParameterException (client, HTTP 400). AWS answers a list longer than the bound with HTTP 400 and the message "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must have length less than or equal to 100'" — fixed text apart from the list shape name and the modelled limit.
Emulator: HTTP 400 with the right code but the message "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must have length less than or equal to 100'" — it names the input member rather than the list shape and prepends 'Member must'.
Why: a client that matches on the constraint sentence (or surfaces it to an operator) sees text AWS does not produce for this error class, so error handling keyed on the message does not fire.
Fix: the shared constraint-violation message builder used by DescribeRepositories' input validation (message text only; code and status are already right).
Traces: describe-repositories-name-list-count-bound#task#3.

Cause 2 of 3: BatchDeleteImage reports an over-long imageTag as a regex violation instead of the length bound, and drops the indexed member path.
AWS: Smithy — BatchDeleteImage.imageIds is a required ImageIdentifierList @length 1..100 whose member imageTag is bounded at 300 characters (ImageTag @length 1..300, as PutImage.imageTag also shows); the operation models InvalidParameterException (client, HTTP 400). AWS answers "Invalid parameter at 'imageIds.1.member.imageTag' failed to satisfy constraint: 'Member must have length less than or equal to 300'" — fixed text with the indexed path to the offending list element and the modelled limit substituted.
Emulator: HTTP 400 InvalidParameterException with "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '^[a-zA-Z0-9-_.]{1,300}$''" — it reports a pattern constraint for what AWS reports as a length constraint and omits the indexed member path, so the caller cannot tell WHICH element of imageIds was rejected.
Why: in a 100-element batch the caller is given no way to locate the bad element, and the stated constraint is the wrong one.
Fix: BatchDeleteImage's imageIds member validation — emit the length violation with the indexed member path.
Traces: ecr-batch-delete-image-tag-length-bound#task#9 (same cluster: #task#10).

Cause 3 of 3: SetRepositoryPolicy's policyText length bound names the wrong member and adds 'Member'.
AWS: Smithy — SetRepositoryPolicy.policyText is required, targets RepositoryPolicyText @length min 0 max 10240; the operation models InvalidParameterException (client, HTTP 400). AWS answers "Invalid parameter at 'PolicyText' failed to satisfy constraint: 'Must have length less than or equal to 10240'".
Emulator: HTTP 400 InvalidParameterException with "Invalid parameter at 'policyText' failed to satisfy constraint: 'Member must have length less than or equal to 10240'".
Why: same as cause 1 — the refusal is correct but unrecognizable to a client keying on AWS's sentence.
Fix: SetRepositoryPolicy's policyText validation (message text).
Traces: ecr-set-repository-policy-length-bounds#task#2.

## Evidence
Cause 1: describe-repositories-name-list-count-bound#task#3 — status 400 both sides; $.message expected "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must have length less than or equal to 100'", got "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must have length less than or equal to 100'".
Cause 2: ecr-batch-delete-image-tag-length-bound#task#9 (and #task#10) — status 400 both sides; $.message expected "Invalid parameter at 'imageIds.1.member.imageTag' failed to satisfy constraint: 'Member must have length less than or equal to 300'", got "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '^[a-zA-Z0-9-_.]{1,300}$''".
Cause 3: ecr-set-repository-policy-length-bounds#task#2 — status 400 both sides; $.message expected "Invalid parameter at 'PolicyText' failed to satisfy constraint: 'Must have length less than or equal to 10240'", got "Invalid parameter at 'policyText' failed to satisfy constraint: 'Member must have length less than or equal to 10240'".
In every case __type is InvalidParameterException on both sides — only the message diverges.

## Steps to Reproduce
1. Build and boot the emulator, then replay the wire corpus.
2. Cause 1: DescribeRepositories with 101 names in repositoryNames -> right code, message names 'repositoryNames' / 'Member must have length...'. Fixture describe-repositories-name-list-count-bound, step task#3.
3. Cause 2: BatchDeleteImage with imageIds whose first element carries a 301-character imageTag -> message reports a regex constraint and omits 'imageIds.1.member.imageTag'. Fixture ecr-batch-delete-image-tag-length-bound, step task#9.
4. Cause 3: SetRepositoryPolicy with a policyText longer than 10240 characters -> message names 'policyText' / 'Member must have length...'. Fixture ecr-set-repository-policy-length-bounds, step task#2.
