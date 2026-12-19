Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.create-deployment-rejects-malformed-appspec-content
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.create-deployment-rejects-malformed-appspec-content|run#10|AssertionError|assert sync_message == _EMPTY_CONTENT_MESSAGE, (
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: b19f83f365394b0707732ccb779dab0a1cd4fcd2

# CreateDeployment: InvalidRevisionException for an empty appSpecContent returns the wrong message text

> _Note: this issue was identified against the code base at commit `b19f83f365394b0707732ccb779dab0a1cd4fcd2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
This issue carries 1 cause; it must be closed before submitting.

Cause 1 of 1: CreateDeployment refuses a revision whose `appSpecContent` carries neither `content` nor `sha256` with the right exception type but the wrong message, so the refusal does not say what is missing.

AWS:      Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json): CreateDeployment.revision targets RevisionLocation, whose `appSpecContent` member targets AppSpecContent with the two optional members `content` (RawStringContent) and `sha256` (RawStringSha256); the operation models InvalidRevisionException ("The revision was specified in an invalid format.", client error, HTTP 400). Recorded behavior: when `revision.revisionType = AppSpecContent` and the supplied AppSpecContent has an empty/absent `content` AND no `sha256`, AWS refuses the call SYNCHRONOUSLY with HTTP 400, error code `InvalidRevisionException`, and the message "Content and Sha256 value of the string can't both be empty". That message is entirely fixed text — it names the two AppSpecContent members that may not both be empty and interpolates nothing from the request or from state. It is specifically distinguishable from the ASYNCHRONOUS appspec-content failures (deployment ends Failed with errorInformation code INVALID_LAMBDA_CONFIGURATION), which is why the exact wording matters.

Emulator: returns HTTP 400 with the correct code `InvalidRevisionException`, but the message 'Content can not be empty when registering new revision'. Two divergences in one string: it is a RegisterApplicationRevision-flavoured sentence ("when registering new revision") emitted from a CreateDeployment path, and it mentions only `content`, never the `sha256` alternative — so it does not state the actual rule (that content and sha256 may not BOTH be empty).

Why:      A client that matches on the refusal text — or a human reading it — is told to supply `content` when supplying `sha256` alone would equally have satisfied the service, and the wording implies the caller was registering a revision rather than creating a deployment. Fixture- and snapshot-based assertions on the error message (the only discriminator between this synchronous refusal and the asynchronous INVALID_LAMBDA_CONFIGURATION content failures, which share no code with it) fail against the emulator even though the error code matches.

Fix:      CreateDeployment's input validation for RevisionLocation/AppSpecContent — the empty-appSpecContent branch must raise InvalidRevisionException with the service's own message "Content and Sha256 value of the string can't both be empty" instead of reusing the register-revision "Content can not be empty when registering new revision" text. Related but distinct: the open issue 20261214T015616Z-codedeploy-refusals-pick-the-wrong-exception-type-role.md covers CodeDeploy refusals that pick the wrong EXCEPTION TYPE (including a RevisionLocation sha256-mismatch case); here the type is already correct and only the message diverges, so that issue does not cover this.

Traces:   codedeploy.create-deployment-rejects-malformed-appspec-content (behavioral check, assertion at check line 82).

## Evidence
Failing check: codedeploy.create-deployment-rejects-malformed-appspec-content (verdict: mismatch).

Request: CreateDeployment with applicationName=<Lambda-platform application>, deploymentGroupName=<group>, deploymentConfigName="CodeDeployDefault.LambdaAllAtOnce", revision={"revisionType": "AppSpecContent", "appSpecContent": {"content": ""}}.

  expected: HTTP 400, code "InvalidRevisionException", message "Content and Sha256 value of the string can't both be empty"
  actual:   HTTP 400, code "InvalidRevisionException", message "Content can not be empty when registering new revision"

Replay detail:
  AssertionError: the synchronous rejection must say what is missing, so it is distinguishable from the async content failures below; expected "Content and Sha256 value of the string can't both be empty", got 'Content can not be empty when registering new revision'

The error code assertion (sync_code == "InvalidRevisionException") passed; only the message assertion failed, so the defect is confined to the message text. The check's remaining assertions (malformed and Resources-less appspecs accepted synchronously, then the deployment ending Failed with INVALID_LAMBDA_CONFIGURATION and a cause-specific message, with the alias never moved) were never reached and are not claimed here.

Message anatomy — fixed text: the whole string "Content and Sha256 value of the string can't both be empty". Request- or state-derived parts: none.

Model used: services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json — AppSpecContent{content: RawStringContent, sha256: RawStringSha256}; InvalidRevisionException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite (simparity-behavioral-aws-v1), check codedeploy.create-deployment-rejects-malformed-appspec-content.
2. Or by hand with a codedeploy client:
   a. CreateApplication with computePlatform="Lambda".
   b. CreateDeploymentGroup for that application with deploymentConfigName="CodeDeployDefault.LambdaAllAtOnce" and a valid service role.
   c. CreateDeployment(applicationName=<app>, deploymentGroupName=<group>, deploymentConfigName="CodeDeployDefault.LambdaAllAtOnce", revision={"revisionType": "AppSpecContent", "appSpecContent": {"content": ""}}).
3. Observe the refusal: expected HTTP 400 InvalidRevisionException with message "Content and Sha256 value of the string can't both be empty"; the emulator returns HTTP 400 InvalidRevisionException with message "Content can not be empty when registering new revision".
4. The same refusal and message are expected when appSpecContent is supplied with neither `content` nor `sha256` at all.
