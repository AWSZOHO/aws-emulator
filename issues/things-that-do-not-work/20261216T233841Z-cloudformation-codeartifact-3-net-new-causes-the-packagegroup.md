Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codeartifact.deploy-package-group-pattern-replacement-onto-a-held-pattern-rejected cloudformation__codeartifact.deploy-repository-domain-owner-change-plans-replacement cloudformation__codeartifact.deploy-repository-malformed-domain-owner-rejected
Issue-Key: cloudformation__codeartifact.deploy-package-group-pattern-replacement-onto-a-held-pattern-rejected|run#23|AssertionError|assert (len(reasons) == 1 and f"'{taken}'" in reasons[0]
Issue-Key: cloudformation__codeartifact.deploy-repository-domain-owner-change-plans-replacement|run#19|AssertionError|assert plan == ("Modify", "True", [("DomainOwner", "Always")]), (
Issue-Key: cloudformation__codeartifact.deploy-repository-malformed-domain-owner-rejected|run#22|AssertionError|assert graded == ("InvalidRequest", True), f"handler refusal graded {graded!r}"
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# cloudformation__codeartifact: 3 net-new causes — the PackageGroup provisioner reports ResourceConflict instead of AlreadyExists, Repository.DomainOwner is not create-only in change sets, and a malformed DomainOwner refusal does not name the property

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Behavioral replay of simparity-behavioral-aws-v1 leaves cloudformation__codeartifact at 3/6 (50%); none of the three failures is owned by an open issue. All three are defects in how the CodeArtifact resource provisioners report to CloudFormation. THIS ISSUE HAS 3 CAUSES; all three must be closed before submitting.

Cause 1 of 3: a stack update that must create an AWS::CodeArtifact::PackageGroup on a pattern another group already holds fails with HandlerErrorCode ResourceConflict instead of AlreadyExists.
AWS: recorded behavior — a resource handler that cannot create a resource because one already exists under the requested identifier reports the primary-identifier conflict through the AlreadyExists handler error code. The UPDATE_FAILED event's ResourceStatusReason is the handler envelope 'Resource handler returned message: "<the service refusal>" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)', naming the held pattern. The stack then ends UPDATE_ROLLBACK_COMPLETE with both groups untouched, which the emulator does get right.
Emulator: the reason is '... (RequestToken: <token>, HandlerErrorCode: ResourceConflict)' — the envelope and the underlying 409 CodeArtifact refusal are present, but the handler error code classifies an already-exists as a generic conflict.
Why: HandlerErrorCode is the structured field clients and the Cloud Control API branch on; AlreadyExists is the code that tells a caller the identifier is taken (and is retriable only by choosing another), while ResourceConflict says the resource is busy and the call may succeed later. A deploy pipeline reading the event classifies a permanent naming collision as a transient conflict and retries forever.
Fix: the error mapping of the AWS::CodeArtifact::PackageGroup create handler in the CloudFormation provisioner — map the service's 409 already-exists refusal to HandlerErrorCode AlreadyExists.
Traces: cloudformation__codeartifact.deploy-package-group-pattern-replacement-onto-a-held-pattern-rejected.

Cause 2 of 3: AWS::CodeArtifact::Repository DomainOwner is not treated as a create-only property, so a change set plans an in-place modify instead of a replacement.
AWS: recorded behavior — DomainOwner is create-only on AWS::CodeArtifact::Repository. Adding it to a deployed repository (even naming the owner the repository already has) plans ResourceChange Action 'Modify' with Replacement 'True' and a property-level Detail whose Target is {Name: 'DomainOwner', RequiresRecreation: 'Always'}. The twin case is the control: editing Description plans Action 'Modify', Replacement 'False', Target {Name: 'Description', RequiresRecreation: 'Never'} and executing it keeps the same repository ARN and createdTime.
Emulator: the DomainOwner change plans ('Modify', 'False', [('DomainOwner', 'Never')]) — the property is classified as updatable in place.
Why: the change set is what an operator reviews before executing. A property that in fact forces a new repository is presented as a safe in-place edit, so a reviewer approves an update believing no resource is replaced; worse, an execution that then does update in place leaves the stack's model and the real resource disagreeing about the domain owner.
Fix: the resource-schema metadata / change-impact computation for AWS::CodeArtifact::Repository in the CloudFormation provisioner — mark DomainOwner create-only so change-set details carry RequiresRecreation 'Always' and the change carries Replacement 'True'.
Traces: cloudformation__codeartifact.deploy-repository-domain-owner-change-plans-replacement.

Cause 3 of 3: the CREATE_FAILED refusal for a malformed DomainOwner does not name the offending property.
AWS: recorded behavior — a template giving AWS::CodeArtifact::Repository a DomainOwner that is not a 12-digit account id fails property-schema validation before any service call: the stack ends ROLLBACK_COMPLETE with exactly one Store CREATE_FAILED whose ResourceStatusReason is the handler envelope with HandlerErrorCode InvalidRequest and a message that names the failing property path as '#/DomainOwner: <the constraint that failed>'. The '#/<PropertyName>:' prefix is the fixed, graded part; the constraint wording after it describes the pattern the value violated. Nothing of the refused stack survives the rollback (neither the repository nor the domain).
Emulator: the handler error code is InvalidRequest (correct) but the message does not contain '#/DomainOwner:', so the refusal does not identify which property was rejected. (The Smithy model backs the constraint itself: CodeArtifact's AccountId is length 12-12, pattern ^[0-9]{12}$.)
Why: for a failed deploy the ResourceStatusReason is the only diagnosis the operator gets. Without the '#/<property>' path a template author cannot tell which of the resource's properties CloudFormation refused, and tooling that parses the property path to annotate the template line has nothing to match.
Fix: the property-schema validation of the AWS::CodeArtifact::Repository handler in the CloudFormation provisioner — emit the JSON-pointer property path in the InvalidRequest message.
Traces: cloudformation__codeartifact.deploy-repository-malformed-domain-owner-rejected.

## Evidence
Suite: simparity-behavioral-aws-v1; cloudformation__codeartifact 3/6 (50%), 3 failed.

Cause 1 — deploy-package-group-pattern-replacement-onto-a-held-pattern-rejected: AssertionError: UPDATE_FAILED reasons ['Resource handler returned message: "Package Group \'/generic/pgc-taken-509d8e2f67d7/*\' already exists in domain sim2real-xsvc-pgc-029235b3749b owned by account 000000000000 (Service: Codeartifact, Status Code: 409, Request ID: d050a7a6-...) (SDK Attempt Count: 1)" (RequestToken: 4a713fca-..., HandlerErrorCode: ResourceConflict)'] do not name AlreadyExists on '/generic/pgc-taken-509d8e2f67d7/*'. The check grades only that the reason names the held pattern and 'HandlerErrorCode: AlreadyExists'; the stack did reach UPDATE_ROLLBACK_COMPLETE with an UPDATE_FAILED row for the PackageGroup.

Cause 2 — deploy-repository-domain-owner-change-plans-replacement: AssertionError: DomainOwner change plans ('Modify', 'False', [('DomainOwner', 'Never')]); expected ('Modify', 'True', [('DomainOwner', 'Always')]). The plan tuple is (ResourceChange.Action, ResourceChange.Replacement, sorted (Target.Name, Target.RequiresRecreation) over the property-level details).

Cause 3 — deploy-repository-malformed-domain-owner-rejected: AssertionError: handler refusal graded ('InvalidRequest', False) — the graded pair is (handler error code, whether '#/DomainOwner:' appears in the handler message); expected ('InvalidRequest', True). The stack did end ROLLBACK_COMPLETE with exactly one Store CREATE_FAILED carrying a resource-handler reason, and the DomainOwner supplied was the 12-character non-numeric value 'twelve-chars'.

The pattern, domain, account, request ids and request tokens above are per-run values; the requirements are the handler error codes, the Replacement/RequiresRecreation verdicts and the property path in the message.

## Steps to Reproduce
Cause 1:
1. Create a domain D; create package group '/generic/<held>/*' directly with CodeArtifact (the holder).
2. CreateStack with an AWS::CodeArtifact::PackageGroup whose Pattern is a free pattern '/generic/<owned>/*'; wait for CREATE_COMPLETE.
3. UpdateStack changing the Pattern to '/generic/<held>/*' (a replacement, since Pattern is create-only); wait for a terminal status.
4. DescribeStackEvents -> expect the PackageGroup UPDATE_FAILED ResourceStatusReason to name '/generic/<held>/*' and 'HandlerErrorCode: AlreadyExists'; observe 'HandlerErrorCode: ResourceConflict'. The stack must end UPDATE_ROLLBACK_COMPLETE with both groups unchanged.

Cause 2:
1. CreateStack with an AWS::CodeArtifact::Domain and an AWS::CodeArtifact::Repository (Description 'first words', no DomainOwner); wait for CREATE_COMPLETE.
2. CreateChangeSet with the same template plus DomainOwner: <this account>; wait CREATE_COMPLETE and read the single ResourceChange -> expect Action 'Modify', Replacement 'True', property detail Target {Name 'DomainOwner', RequiresRecreation 'Always'}; observe Replacement 'False' / 'Never'.
3. Control: a change set that only edits Description must plan Action 'Modify', Replacement 'False', Target {Name 'Description', RequiresRecreation 'Never'}, and executing it must keep the repository's ARN and createdTime.

Cause 3:
1. CreateStack with an AWS::CodeArtifact::Domain and an AWS::CodeArtifact::Repository whose DomainOwner is a 12-character non-numeric string (e.g. 'twelve-chars').
2. Wait for a terminal status -> expect ROLLBACK_COMPLETE with exactly one CREATE_FAILED for the repository whose ResourceStatusReason is a resource-handler failure with HandlerErrorCode InvalidRequest and a message containing '#/DomainOwner:'; observe a message with no property path.
3. After the rollback, describe_repository and describe_domain must both answer ResourceNotFoundException "Domain not found. Domain '<domain>' owned by account '<account>' does not exist.".
