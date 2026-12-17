Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.create-stack-instances-identical-replay-starts-no-second-operation cloudformation.update-stack-set-identical-operation-id-replay-runs-once cloudformation.update-stack-set-reused-operation-id-with-changed-description-rejected cloudformation.deploy-parameter-allowed-pattern-mismatch-rejected-without-a-stack cloudformation.pseudo-parameter-rule-assertion-mismatch-rolls-back-create-rejected cloudformation.nested-stack-logical-id-over-255-characters-rejected cloudformation.nested-stack-long-logical-id-child-name-cuts-only-the-logical-id cloudformation.execute-change-set-expanded-iam-without-capability-rejected cloudformation.execute-change-set-expanded-named-iam-with-capability-iam-only-rejected cloudformation.create-stack-type-not-offered-in-region-rejected cloudformation.metadata-array-templates-deploy-through-body-and-url cloudformation.deploy-change-set-function-tag-change-propagates-through-getatt-references
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|CreateStackInstances|OperationIdAlreadyExistsException
Issue-Key: cloudformation.update-stack-set-identical-operation-id-replay-runs-once|_settle#11|AssertionError|raise AssertionError(f"operation still {op['Status']!r} at the deadline")
Issue-Key: cloudformation.update-stack-set-reused-operation-id-with-changed-description-rejected|_settle#10|AssertionError|raise AssertionError(f"operation still {op['Status']!r} at the deadline")
Issue-Key: cloudformation.deploy-parameter-allowed-pattern-mismatch-rejected-without-a-stack|_expect_error#5|AssertionError|raise AssertionError(f"expected {want[0]} but the call succeeded: {result!r}")
Issue-Key: cloudformation.pseudo-parameter-rule-assertion-mismatch-rolls-back-create-rejected|_assert_refused_by_rule#20|AssertionError|assert stack["StackStatus"] == "ROLLBACK_COMPLETE", (
Issue-Key: cloudformation.nested-stack-logical-id-over-255-characters-rejected|run#15|AssertionError|raise AssertionError(f"a 256-character logical id was accepted: {resp['StackId']!r}")
Issue-Key: cloudformation.nested-stack-long-logical-id-child-name-cuts-only-the-logical-id|run#23|AssertionError|assert status == "CREATE_COMPLETE", f"parent stack ended {status!r}"
Issue-Key: cloudformation.execute-change-set-expanded-iam-without-capability-rejected|run#7|AssertionError|assert (desc["Status"], desc["ExecutionStatus"]) == ("FAILED", "UNAVAILABLE"), (
Issue-Key: cloudformation.execute-change-set-expanded-named-iam-with-capability-iam-only-rejected|run#6|AssertionError|assert (settled["Status"], settled["ExecutionStatus"]) == ("FAILED", "UNAVAILABLE"), (
Issue-Key: cloudformation.create-stack-type-not-offered-in-region-rejected|_error#11|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: cloudformation|ValidateTemplate|ValidationError
Issue-Key: cloudformation.deploy-change-set-function-tag-change-propagates-through-getatt-references|run#12|AssertionError|assert got == want, f"change set rows {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# CloudFormation: 10 net-new causes — stack-set operation idempotency, template validation (AllowedPattern, Rules, logical-id length, Metadata arrays, ResourceTypes/region gating), change-set IAM capability gating and GetAtt change propagation

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStackInstances

## Description
Ten net-new root causes in CloudFormation's control plane, all grounded in failing behavioral checks of this suite. Each cause is independent and must be closed before submitting.

Cause 1 of 10: CreateStackInstances replayed with the same OperationId is refused instead of being idempotent.
AWS: Smithy: CreateStackInstances.OperationId is an idempotency token (@idempotencyToken); replaying the identical request with the same OperationId starts no second operation and returns the same OperationId. OperationIdAlreadyExistsException is reserved for a DIFFERENT request reusing an in-flight/known OperationId.
Emulator: the identical replay is refused — `OperationIdAlreadyExistsException: An error occurred (OperationIdAlreadyExistsException) when calling the CreateStackInstances operation: Operation with Id <operation-id> already exists` (the id is a per-run value; the fixed text is "Operation with Id <id> already exists").
Why: a client that retries on a dropped connection (the SDK's default behaviour) gets a hard error instead of the original operation id, and cannot tell a retry from a conflict.
Fix: the CreateStackInstances handler's operation-id bookkeeping — compare the replayed request body to the recorded operation and return it unchanged when identical.
Traces: cloudformation.create-stack-instances-identical-replay-starts-no-second-operation

Cause 2 of 10: an UpdateStackSet operation never leaves RUNNING.
AWS: recorded behavior only — UpdateStackSet's operation reaches a terminal OperationStatus (SUCCEEDED/FAILED/STOPPED) and DescribeStackSetOperation reports it; a reused OperationId with a changed request is then refused.
Emulator: the operation is still `RUNNING` when the check's deadline expires, so neither the success path nor the reuse refusal can be reached.
Why: any client that waits on DescribeStackSetOperation for a stack-set update hangs forever.
Fix: the UpdateStackSet handler / stack-set operation state machine — settle the operation to a terminal status.
Traces: cloudformation.update-stack-set-identical-operation-id-replay-runs-once, cloudformation.update-stack-set-reused-operation-id-with-changed-description-rejected

Cause 3 of 10: a template parameter value that violates AllowedPattern is accepted by CreateStack.
AWS: CreateStack validates each parameter against its AllowedPattern BEFORE any stack exists and refuses with ValidationError (HTTP 400, Sender); no stack id is returned and no stack is created.
Emulator: CreateStack succeeds and returns a StackId (HTTP 200).
Why: a typo'd parameter deploys instead of being refused, and the client never learns the value was out of pattern.
Fix: template/parameter validation in the CreateStack handler (Parameters section: AllowedPattern, and the same path covers AllowedValues/Min/Max constraints).
Traces: cloudformation.deploy-parameter-allowed-pattern-mismatch-rejected-without-a-stack

Cause 4 of 10: the template Rules section is not evaluated, so a false rule assertion still reaches CREATE_COMPLETE.
AWS: a Rules assertion that evaluates false fails the create — the stack rolls back (CREATE_FAILED/ROLLBACK_COMPLETE) with the rule's AssertDescription as the reason.
Emulator: the stack reaches `CREATE_COMPLETE` with the false assertion ignored.
Why: templates that rely on Rules to gate pseudo-parameter/parameter combinations deploy invalid stacks.
Fix: template processing in the create path — evaluate Rules after parameter resolution and fail the operation on a false assertion.
Traces: cloudformation.pseudo-parameter-rule-assertion-mismatch-rolls-back-create-rejected

Cause 5 of 10: a logical id longer than 255 characters is accepted.
AWS: logical ids are alphanumeric and at most 255 characters; a 256-character logical id is refused by CreateStack with ValidationError and no stack is created.
Emulator: the stack is created and a StackId is returned.
Why: a template real AWS rejects deploys here, so the emulator cannot be used to validate id-length limits.
Fix: template structural validation (logical-id length/charset) in the CreateStack handler.
Traces: cloudformation.nested-stack-logical-id-over-255-characters-rejected

Cause 6 of 10: a nested stack with a long (but legal) logical id rolls the parent back instead of deploying.
AWS: the child stack's generated name is built from the parent name, the logical id and a random suffix, truncating only the logical-id portion; the parent reaches CREATE_COMPLETE.
Emulator: the parent stack ends `ROLLBACK_COMPLETE`.
Why: legal CDK/nested-stack templates with long construct paths cannot be deployed at all.
Fix: child-stack name generation for AWS::CloudFormation::Stack in the nested-stack provisioner.
Traces: cloudformation.nested-stack-long-logical-id-child-name-cuts-only-the-logical-id

Cause 7 of 10: a change set whose transform expands IAM resources is created AVAILABLE without the required capability.
AWS: when the expanded template contains IAM resources, CreateChangeSet/ExecuteChangeSet require CAPABILITY_IAM (and CAPABILITY_NAMED_IAM when any IAM resource is custom-named); without it the change set settles FAILED with ExecutionStatus UNAVAILABLE and a StatusReason naming the missing capability.
Emulator: both change sets settle `('CREATE_COMPLETE', 'AVAILABLE')` — the capability is never checked after expansion.
Why: the capability guard that stops unreviewed privilege creation is absent; a client gets no InsufficientCapabilitiesException and the IAM resources are created.
Fix: the capability check in the change-set creation path — run it against the POST-transform template, and distinguish named from unnamed IAM resources.
Traces: cloudformation.execute-change-set-expanded-iam-without-capability-rejected, cloudformation.execute-change-set-expanded-named-iam-with-capability-iam-only-rejected

Cause 8 of 10: CreateStack accepts a resource type that is not offered in the target region.
AWS: CreateStack in a region where the resource type is not offered is refused with ValidationError and no stack is created.
Emulator: the call succeeds and returns a StackId (HTTP 200) in us-west-1.
Why: region-availability differences silently disappear, so templates that would fail in a region appear to deploy.
Fix: the type registry / region-availability gate consulted by the CreateStack handler.
Traces: cloudformation.create-stack-type-not-offered-in-region-rejected

Cause 9 of 10: ValidateTemplate rejects a template whose Metadata holds an array as malformed.
AWS: Metadata values are arbitrary JSON, including arrays; ValidateTemplate accepts the template and the stack deploys from both TemplateBody and TemplateURL.
Emulator: `ValidationError: Template format error: not well-formed.` (HTTP 400) from ValidateTemplate.
Why: any template with array-valued Metadata (common in CDK and tool-generated templates) is unusable.
Fix: the template parser used by ValidateTemplate/CreateStack — accept arrays (and any JSON value) under Metadata.
Traces: cloudformation.metadata-array-templates-deploy-through-body-and-url

Cause 10 of 10: change-set ResourceChange details omit the resources that reference a changed resource's attribute.
AWS: when a resource's property changes, the change set also lists every dependent resource whose properties read that resource through Fn::GetAtt, each with an Evaluation of Dynamic and a ChangeSource of ResourceAttribute naming the referenced attribute (e.g. Function.Arn), plus the Replacement classification for those resources.
Emulator: only the directly modified resource appears — the dependent rows (ChangeSource ResourceAttribute / Evaluation Dynamic) are missing entirely.
Why: a client reviewing a change set before execution cannot see that dependent resources will be modified or replaced.
Fix: change-set computation — propagate GetAtt references into dependent ResourceChange details.
Traces: cloudformation.deploy-change-set-function-tag-change-propagates-through-getatt-references

## Evidence
All ten causes are grounded in failing checks of the suite run (service heading `### cloudformation`), none of which is marked ALREADY FILED or OWNED:
1. `OperationIdAlreadyExistsException ... Operation with Id <id> already exists` on an identical CreateStackInstances replay (expected: idempotent, same OperationId, no second operation).
2. `AssertionError: operation still 'RUNNING' at the deadline` (x2) for UpdateStackSet.
3. `AssertionError: expected ValidationError but the call succeeded: {'StackId': 'arn:aws:cloudformation:...:stack/<name>/<id>', 'HTTPStatusCode': 200 ...}`.
4. `AssertionError: a false rule assertion must roll the create back; got 'CREATE_COMPLETE'`.
5. `AssertionError: a 256-character logical id was accepted: 'arn:aws:cloudformation:...:stack/<name>/<id>'`.
6. `AssertionError: parent stack ended 'ROLLBACK_COMPLETE'`.
7. `AssertionError: change set without CAPABILITY_IAM settled as ('CREATE_COMPLETE', 'AVAILABLE'), expected ('FAILED', 'UNAVAILABLE')` and `AssertionError: CAPABILITY_IAM-only change set settled as ('CREATE_COMPLETE', 'AVAILABLE'), expected ('FAILED', 'UNAVAILABLE')`.
8. `AssertionError: the call was expected to be refused but succeeded: {'StackId': 'arn:aws:cloudformation:us-west-1:...', 'HTTPStatusCode': 200 ...}`.
9. `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the ValidateTemplate operation: Template format error: not well-formed.`
10. `AssertionError: change set rows {'Function': ('Modify','False',[('Properties','Tags','Never','Static','DirectModification',None)])}, expected {... 'Rule': ('Modify','False',[('Properties','Targets','Never','Dynamic','ResourceAttribute','Function.Arn')]), 'Permission': ('Modify','Conditional',[('Properties','FunctionName','Always','Dynamic','ResourceAttribute','Function.Arn'), ('Properties','SourceArn','Always','Dynamic','ResourceAttribute','Rule.Arn')])}`.
Stack ids, operation ids, stack names and timestamps above are per-run values; the fixed text of each status, code and message is the requirement.

## Steps to Reproduce
Boot the emulator and replay the behavioral suite; the listed cloudformation checks fail. Individually:
1. CreateStackInstances with an explicit OperationId, then repeat the identical call -> expect the same OperationId and no second operation.
2. UpdateStackSet, then poll DescribeStackSetOperation -> expect a terminal OperationStatus.
3. CreateStack with a parameter whose value violates its AllowedPattern -> expect ValidationError, no stack.
4. CreateStack with a Rules assertion that evaluates false -> expect rollback.
5. CreateStack with a 256-character logical id -> expect ValidationError.
6. CreateStack with a nested AWS::CloudFormation::Stack under a long logical id -> expect CREATE_COMPLETE.
7. CreateChangeSet for a template whose transform expands IAM resources, without CAPABILITY_IAM (and with CAPABILITY_IAM only, for named IAM) -> expect the change set to settle FAILED/UNAVAILABLE.
8. CreateStack in a region where the resource type is not offered -> expect ValidationError.
9. ValidateTemplate on a template whose Metadata value is a JSON array -> expect success.
10. CreateChangeSet for a tag change on a resource other resources reference via Fn::GetAtt, then DescribeChangeSet -> expect dependent ResourceChange rows with ChangeSource=ResourceAttribute.
