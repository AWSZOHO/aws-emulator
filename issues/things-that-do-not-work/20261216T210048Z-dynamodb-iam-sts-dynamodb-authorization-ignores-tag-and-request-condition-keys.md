Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__iam__sts.create-table-request-tag-condition-untagged-create-denied dynamodb__iam__sts.create-table-request-tag-explicit-deny-rejected dynamodb__iam__sts.resource-tag-condition-admits-only-the-matching-table-put-denied dynamodb__iam__sts.put-item-return-consumed-capacity-condition-deny-rejected
Issue-Key: dynamodb__iam__sts|CreateTable|AccessDeniedException
Issue-Key: dynamodb|PutItem|AccessDeniedException
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# dynamodb authorization ignores tag and request condition keys: aws:RequestTag, aws:ResourceTag and dynamodb:ReturnConsumedCapacity conditions never match, so permitted calls are refused (3 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Three condition keys DynamoDB must put in the request context are absent, so every conditioned Allow fails closed and calls AWS serves are refused with AccessDeniedException. In each check the control half (the same policy without the condition, or the call the condition is meant to exclude) behaves correctly, so the policy plumbing is live and only the keys are missing. Recorded behavior only — condition-key population is not expressed in the Smithy model; the refusals observed are AccessDeniedException at HTTP 400.

Cause 1 of 3 — aws:RequestTag/<key> is not bound on CreateTable.
AWS: CreateTable puts each Tags entry into the request context as aws:RequestTag/<key> (and the key set as aws:TagKeys), so an Allow conditioned on StringEquals aws:RequestTag/<key> admits a CreateTable that carries that tag, and a Deny conditioned on a tag VALUE fires only for the matching value — a CreateTable tagged stage=open under a Deny on stage=closed is served.
Emulator: both the conditioned Allow and the value-scoped Deny behave as if the key were absent: CreateTable carrying the required tag is still refused with AccessDeniedException for the whole 45 s settle window, and CreateTable tagged stage=open is still refused after 45 s.
Why: tag-on-create governance (the documented way to force tagging at creation) blocks every create instead of only the untagged ones.
Fix: the dynamodb CreateTable handler's authorization context — populate aws:RequestTag/* and aws:TagKeys from the request's Tags before evaluating policy.
Traces: dynamodb__iam__sts.create-table-request-tag-condition-untagged-create-denied, dynamodb__iam__sts.create-table-request-tag-explicit-deny-rejected

Cause 2 of 3 — aws:ResourceTag/<key> is not bound for a table resource.
AWS: data-plane calls put the target table's tags into the request context as aws:ResourceTag/<key>, so an Allow conditioned on the tag admits PutItem to the table carrying the granted value and refuses it on a table tagged otherwise.
Emulator: PutItem to the table tagged with the granted tier is still refused with AccessDeniedException after 43 s.
Why: attribute-based access control over tables grants nothing, so a client cannot scope a role to a subset of tables by tag.
Fix: the dynamodb data-plane authorization context — resolve the target table's tags into aws:ResourceTag/* before evaluating policy.
Traces: dynamodb__iam__sts.resource-tag-condition-admits-only-the-matching-table-put-denied

Cause 3 of 3 — dynamodb:ReturnConsumedCapacity is not bound on write requests.
AWS: the service-specific key dynamodb:ReturnConsumedCapacity carries the value the request sent; a Deny conditioned on it therefore fires only when the request asks for that mode, and a PutItem that omits ReturnConsumedCapacity is served.
Emulator: PutItem WITHOUT ReturnConsumedCapacity is still refused with AccessDeniedException after 43 s, i.e. the conditioned Deny matches a request that provides no value for the key.
Why: a Deny meant to forbid one request option forbids the operation outright — the opposite of the AWS rule that a condition on a key the request does not provide is not met.
Fix: the dynamodb write-path authorization context — populate dynamodb:* request keys from the request, and leave a condition on an unprovided key unmatched.
Traces: dynamodb__iam__sts.put-item-return-consumed-capacity-condition-deny-rejected

## Evidence
- create-table-request-tag-condition-untagged-create-denied: AssertionError: CreateTable carrying the required tag was still refused with AccessDeniedException after 45s
- create-table-request-tag-explicit-deny-rejected: AssertionError: CreateTable tagged stage=open still answered AccessDeniedException after 45s
- resource-tag-condition-admits-only-the-matching-table-put-denied: AssertionError: PutItem to the table tagged with the granted tier was still refused with AccessDeniedException after 43s
- put-item-return-consumed-capacity-condition-deny-rejected: AssertionError: PutItem without ReturnConsumedCapacity was still refused with AccessDeniedException after 43s
Each check's unconditioned control call succeeded, so AssumeRole, policy attachment and the operations themselves work.

## Steps to Reproduce
1. aws:RequestTag: role policy Allow dynamodb:CreateTable on * with Condition StringEquals aws:RequestTag/<key>=<value>; call CreateTable with Tags=[{Key:<key>,Value:<value>}] — observe AccessDeniedException. Repeat with a Deny conditioned on a different tag value and a CreateTable carrying the allowed value.
2. aws:ResourceTag: tag two tables differently; role policy Allow dynamodb:PutItem with Condition StringEquals aws:ResourceTag/tier=<granted>; PutItem to the matching table — observe AccessDeniedException.
3. dynamodb:ReturnConsumedCapacity: role policy Allow dynamodb:PutItem plus a Deny conditioned on StringEquals dynamodb:ReturnConsumedCapacity=TOTAL; PutItem with no ReturnConsumedCapacity — observe AccessDeniedException.
