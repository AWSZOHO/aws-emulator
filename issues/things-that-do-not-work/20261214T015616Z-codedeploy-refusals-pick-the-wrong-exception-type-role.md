Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-create-deployment-group-without-service-role-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-create-deployment-group-without-service-role-rejected codedeploy-get-application-revision-refusals codedeploy-list-deployments-group-name-characters-refused
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->4xx|$.__type
Issue-Key: codedeploy|GetApplicationRevision|4xx->4xx|$.__type
Issue-Key: codedeploy|ListDeployments|4xx->4xx|$.__type
Issue-Related: 20261209T141401Z-codedeploy-name-constraint-refusals-return-generic-framework-validation.md
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 5cab2a482a91cbdd9bed46bef623960311246250

# CodeDeploy refusals pick the wrong exception type: role ARN format, revision sha256 mismatch, and application-existence precedence

> _Note: this issue was identified against the code base at commit `5cab2a482a91cbdd9bed46bef623960311246250`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeploymentGroup

## Description
Three CodeDeploy refusals are classified under the wrong modeled exception, so the `__type` a client switches on (and the message beside it) names a different failure than the one that occurred. All three are the same defect shape: the handler decides which error to raise before (or instead of) the check AWS actually applies. This bundle carries 3 causes; all three must be closed.

Cause 1 of 3: CreateDeploymentGroup — a serviceRoleArn that is present but not an ARN is reported as missing.
AWS: Smithy: CreateDeploymentGroup.serviceRoleArn is @required, target Role; the operation models both InvalidRoleException ("The service role ARN was specified in an invalid format...") and RoleRequiredException ("The role ID was not specified."). When the member is PRESENT but its value is not an ARN (including an empty string), AWS applies the format check, not the presence check, and answers HTTP 400 with __type `InvalidRoleException` and message "ARNs must start with 'arn:': " — fixed text "ARNs must start with 'arn:': " followed by the serviceRoleArn value exactly as supplied in the request (empty in this recording, hence the trailing space and nothing after it).
Emulator: HTTP 400 with __type `RoleRequiredException` and message "Service role ARN is missing" — it folds an empty/ill-formed value into its required-member check.
Why: a client that distinguishes "you forgot the role" from "the role ARN is malformed" (retry-with-prompt vs. fix-the-template) branches on the wrong arm, and anything matching on InvalidRoleException never fires for a malformed ARN.
Fix: CreateDeploymentGroup's input validation — the presence check must only fire when serviceRoleArn is absent; a present value goes to the ARN-format check that raises InvalidRoleException.
Traces: codedeploy-create-deployment-group-without-service-role-rejected#task#3.

Cause 2 of 3: GetApplicationRevision — a revision whose declared sha256 does not match its content is reported as not found.
AWS: Smithy: GetApplicationRevision.revision is @required (RevisionLocation, whose `string` member is a RawString carrying content plus sha256); the operation models InvalidRevisionException ("The revision was specified in an invalid format.") and RevisionDoesNotExistException ("The named revision does not exist..."). AWS validates the revision's self-consistency before resolving it against stored revisions, and answers HTTP 400 with __type `InvalidRevisionException` and message "sha256 value of the String doesn't match the content sha256 value" — entirely fixed text, no request- or state-derived parts.
Emulator: HTTP 400 with __type `RevisionDoesNotExistException` and message "No application revision found for revision." — it keys a lookup on the supplied (inconsistent) revision and reports the miss.
Why: the caller is told its revision is unknown to the account when in fact the request it sent is self-contradictory; registering the revision will not help, and retry loops driven by RevisionDoesNotExistException never terminate.
Fix: GetApplicationRevision's validation — validate RevisionLocation (string content vs. sha256) and raise InvalidRevisionException before the revision lookup that can raise RevisionDoesNotExistException.
Traces: codedeploy-get-application-revision-refusals#task#8.

Cause 3 of 3: ListDeployments — an unknown application is masked by a deploymentGroupName length refusal.
AWS: Smithy: ListDeployments.applicationName and .deploymentGroupName are both @length(min 1, max 100) @pattern ^[A-Za-z0-9+=,.@_-]*$, and the operation models ApplicationDoesNotExistException alongside InvalidDeploymentGroupNameException. Recorded behavior: with a syntactically valid applicationName that names no application and an over-length (101-character) deploymentGroupName, AWS resolves the application first and answers HTTP 400 with __type `ApplicationDoesNotExistException` and message "No application found for name: <applicationName>" — fixed text "No application found for name: " plus the applicationName taken verbatim from the request. (The same fixture's earlier step shows the deploymentGroupName character-pattern refusal does precede this, so it is specifically the length bound that is applied after application resolution.)
Emulator: HTTP 400 with __type `InvalidDeploymentGroupNameException` and the generic framework text "Value '<name>' at 'deploymentGroupName' failed to satisfy constraint: Member must have length less than or equal to 100" — the length bound is enforced ahead of application resolution.
Why: the real fault — the application does not exist — is never surfaced, so a client that creates-on-missing-application cannot tell it needs to create one, and the diagnostic it does get points at a field that is not the blocking problem.
Fix: ListDeployments' validation ordering — resolve applicationName (ApplicationDoesNotExistException) before applying the deploymentGroupName length bound. Note the generic wording itself is the separate open issue 20261209T141401Z-codedeploy-name-constraint-refusals-return-generic-framework-validation.md; that issue does not cover this ordering/type defect, which is why this cause is filed here.
Traces: codedeploy-list-deployments-group-name-characters-refused#task#3.

## Evidence
Cause 1 — fixture codedeploy-create-deployment-group-without-service-role-rejected, step task#3, CreateDeploymentGroup:
  expected 400 {"__type": "InvalidRoleException", "message": "ARNs must start with 'arn:': "}
  actual   400 {"__type": "RoleRequiredException", "message": "Service role ARN is missing"}
  replay detail: $.__type: value_mismatch (expected 'InvalidRoleException', got 'RoleRequiredException'); $.message: value_mismatch (expected "ARNs must start with 'arn:': ", got 'Service role ARN is missing')

Cause 2 — fixture codedeploy-get-application-revision-refusals, step task#8, GetApplicationRevision:
  expected 400 {"__type": "InvalidRevisionException", "message": "sha256 value of the String doesn't match the content sha256 value"}
  actual   400 {"__type": "RevisionDoesNotExistException", "message": "No application revision found for revision."}
  replay detail: $.__type: value_mismatch (expected 'InvalidRevisionException', got 'RevisionDoesNotExistException'); $.message: value_mismatch

Cause 3 — fixture codedeploy-list-deployments-group-name-characters-refused, step task#3, ListDeployments:
  expected 400 {"__type": "ApplicationDoesNotExistException", "message": "No application found for name: <applicationName>"}
  actual   400 {"__type": "InvalidDeploymentGroupNameException", "message": "Value '<101-char name>' at 'deploymentGroupName' failed to satisfy constraint: Member must have length less than or equal to 100"}
  replay detail: $.__type: value_mismatch (expected 'ApplicationDoesNotExistException', got 'InvalidDeploymentGroupNameException'); $.message: value_mismatch

Model used: services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json — CreateDeploymentGroup (serviceRoleArn @required; errors InvalidRoleException, RoleRequiredException), GetApplicationRevision (revision @required RevisionLocation; errors InvalidRevisionException, RevisionDoesNotExistException), ListDeployments (applicationName/deploymentGroupName @length 1..100 @pattern; errors ApplicationDoesNotExistException, InvalidDeploymentGroupNameException).

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus against the emulator (replay_wire_corpus) and inspect:
1. codedeploy-create-deployment-group-without-service-role-rejected step task#3 — CreateDeploymentGroup with applicationName and deploymentGroupName set and serviceRoleArn present but not an ARN (empty string): expect 400 InvalidRoleException "ARNs must start with 'arn:': <value>"; the emulator returns 400 RoleRequiredException "Service role ARN is missing".
2. codedeploy-get-application-revision-refusals step task#8 — GetApplicationRevision for an existing application with revision.revisionType=String and a RawString whose sha256 does not match its content: expect 400 InvalidRevisionException "sha256 value of the String doesn't match the content sha256 value"; the emulator returns 400 RevisionDoesNotExistException "No application revision found for revision.".
3. codedeploy-list-deployments-group-name-characters-refused step task#3 — ListDeployments with an applicationName that names no application and a 101-character deploymentGroupName: expect 400 ApplicationDoesNotExistException "No application found for name: <applicationName>"; the emulator returns 400 InvalidDeploymentGroupNameException with the generic length-constraint text.
