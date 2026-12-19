Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.create-hub-content-reference-not-found sagemaker.create-hub-content-reference-source-not-found sagemaker.create-hub-content-reference-missing-hub-not-found
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.create-hub-content-reference-not-found|_error_code_and_message#10|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: sagemaker.create-hub-content-reference-source-not-found|_error_code_and_message#10|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: sagemaker.create-hub-content-reference-missing-hub-not-found|run#12|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2

# sagemaker: 2 net-new causes — CreateHubContentReference never resolves SageMakerPublicHubContentArn, so a nonexistent public-hub source is accepted with 200, and a missing hub is refused with the hub-not-found sentence instead of AWS's source-ARN refusal

> _Note: this issue was identified against the code base at commit `f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHubContentReference

## Description
Two net-new root causes under the `sagemaker` service heading, reached by three failing behavioral checks. This issue bundles TWO causes (Cause 1 of 2 and Cause 2 of 2) and BOTH must be closed before submitting.

Related open issues that do NOT cover these checks: 20261215T224344Z-sagemaker-hub-content-references-are-accepted-and-refused.md (its Cause 1 describes the same accept, but it is a WIRE issue whose replay keys are `sagemaker|CreateHubContentReference|4xx->2xx|...` bound to fixture steps sagemaker-hub-and-hub-content-lifecycle#task#2 / sagemaker-hub-content-reference-errors#task#2 and it carries none of the three check ids below), 20261209T113836Z-sagemaker-10-net-new-causes-public-hub-content.md (its Cause 1 describes the OPPOSITE symptom — every well-formed public ARN refused with `Requested source ARN does not exist.` — and carries different trace ids) and 20261213T161158Z-sagemaker-hub-content-import-update-version-resolution-and.md (hub-content import/update path). The suite report lists all three checks below as neither already filed nor owned.

Cause 1 of 2: CreateHubContentReference accepts a SageMakerPublicHubContentArn that names no existing public-hub content — it mints a ModelReference and answers HTTP 200 instead of refusing.
Failing check ids: sagemaker.create-hub-content-reference-not-found, sagemaker.create-hub-content-reference-source-not-found

AWS:      Smithy: CreateHubContentReference requires HubName (HubNameOrArn) and SageMakerPublicHubContentArn, whose @pattern is `^arn:[a-z0-9-\.]{1,63}:sagemaker:\w+(?:-\w+)+:aws:hub-content\/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}\/Model\/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,63}$` (@length 0..255); it returns the required HubArn + HubContentArn and models ResourceInUse, ResourceLimitExceeded and ResourceNotFound (all HTTP 400). The pattern only constrains the ARN's SHAPE; AWS additionally resolves it against the AWS-managed public hub's content and refuses an unresolvable source. Recorded behavior for the refusal text: HTTP 400, error code `ValidationException`, message `Requested source ARN does not exist.` — that sentence is entirely fixed text, with no variable parts (the offending ARN is not echoed). A source ARN that DOES resolve is accepted with 200 and a reference appears in ListHubContents(HubContentType='ModelReference').
Emulator: any ARN matching the pattern is accepted. The call answers HTTP 200 with `HubArn` = arn:<partition>:sagemaker:<region>:<account>:hub/<HubName> and `HubContentArn` = arn:<partition>:sagemaker:<region>:<account>:hub-content/<HubName>/ModelReference/<last segment of the source ARN> — the reference is written to state against a source that does not exist, and no error is raised.
Why:      this is an overly-permissive accept on a negative class. A client is told a reference to a public model exists; every later describe/deploy of that reference resolves to nothing, and the ValidationException AWS uses to drive "this model id is wrong, pick another" logic never arrives. A negative test, an IaC validation gate or a catalogue-sync loop that depends on the refusal passes wrongly and the bad reference is persisted. It also inflates the hub's content count, which these checks assert against their baseline.
Fix:      CreateHubContentReference's handler validation in the sagemaker service — resolve SageMakerPublicHubContentArn against the managed public-hub catalog in hub state BEFORE writing any reference, and refuse an unresolvable source with HTTP 400 `ValidationException` / `Requested source ARN does not exist.`, leaving the hub's content set unchanged.
Traces:   sagemaker.create-hub-content-reference-not-found, sagemaker.create-hub-content-reference-source-not-found (both mismatch).

Cause 2 of 2: when BOTH the hub and the source ARN are absent, the emulator refuses on hub existence and serves its own hub-not-found sentence, where AWS validates the source ARN first.
Failing check ids: sagemaker.create-hub-content-reference-missing-hub-not-found

AWS:      Smithy as above (HubName is HubNameOrArn; ResourceNotFound is modeled at HTTP 400). Recorded behavior: for CreateHubContentReference(HubName=<never created>, SageMakerPublicHubContentArn=<well-formed but nonexistent public content>), the source-ARN validation fires FIRST, so the refusal is HTTP 400, code `ValidationException`, message `Requested source ARN does not exist.` — all fixed text — and NOT the ResourceNotFound a missing hub alone (with a resolvable source) would get. No hub is created as a side effect: a following DescribeHub on that name still refuses as not found.
Emulator: the status and the code agree (HTTP 400 / `ValidationException`) but the message is the emulator's hub-not-found sentence `Hub with name <HubName> does not exist.` — i.e. the hub lookup is evaluated before the source ARN, so the request's hub name leaks into a message AWS never serves for this input. (Here `<HubName>` is the name from the request; the hashed suffix in the replay is a per-run generated name, not part of the template.)
Why:      the two conditions are distinguishable at AWS and clients branch on them: `Requested source ARN does not exist.` means "the model id is wrong", while a hub-not-found refusal means "create the hub first". A client that breaks two things at once is sent down the wrong remediation path, and error-text matching that works against AWS does not match here. Note that this cause is the mirror image of Cause 1 — once the source ARN IS resolved (Cause 1's fix), the ordering must put that resolution ahead of the hub lookup or this check still fails.
Fix:      the precondition ordering in CreateHubContentReference's handler — resolve/validate SageMakerPublicHubContentArn before looking the target hub up in state, so the source-ARN ValidationException is emitted for this input; the hub-not-found refusal stays reserved for a request whose source ARN resolves.
Traces:   sagemaker.create-hub-content-reference-missing-hub-not-found (mismatch).

## Evidence
Cause 1 — [mismatch] sagemaker.create-hub-content-reference-not-found:
  code, message = _error_code_and_message(lambda: sm.create_hub_content_reference(...))
  AssertionError: expected the call to be rejected, but it SUCCEEDED and returned {'HubArn': 'arn:aws:sagemaker:<region>:<account>:hub/<hub>', 'HubContentArn': 'arn:aws:sagemaker:<region>:<account>:hub-content/<hub>/ModelReference/<model-that-does-not-exist>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
[mismatch] sagemaker.create-hub-content-reference-source-not-found, identical assertion:
  AssertionError: expected the call to be rejected, but it SUCCEEDED and returned {'HubArn': 'arn:aws:sagemaker:<region>:<account>:hub/<hub>', 'HubContentArn': 'arn:aws:sagemaker:<region>:<account>:hub-content/<hub>/ModelReference/<definitely-nonexistent-model>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
Expected in both: HTTP 400, code 'ValidationException', message 'Requested source ARN does not exist.' (fixed text, no variable parts), with the hub's ListHubContents(HubContentType='ModelReference') count unchanged from its baseline and the hub still InService. The hub names, account, region, the minted ARNs and the date header are per-run values; the requirement is the 400/ValidationException/sentence and the unchanged content count.

Cause 2 — [mismatch] sagemaker.create-hub-content-reference-missing-hub-not-found:
  assert message == expected, f"expected message {expected!r}, got {message!r}"
  AssertionError: expected message 'Requested source ARN does not exist.', got 'Hub with name sim2real-hub-missing-5dea0bf0ce8e does not exist.'
The code assertion (ValidationException) passed, so only the message — and the precondition ordering it reveals — diverges. 'sim2real-hub-missing-5dea0bf0ce8e' is the per-run hub name from the request; the template requirement is the fixed sentence 'Requested source ARN does not exist.'. The positive control in the same check (CreateHub + DescribeHub on a real private hub) passed, so hub creation and read-back are fine.

## Steps to Reproduce
Cause 1:
1. CreateHub(HubName=H, HubDescription=...); poll DescribeHub until HubStatus=InService.
2. Record the baseline: ListHubContents(HubName=H, HubContentType='ModelReference') -> N summaries.
3. CreateHubContentReference(HubName=H, SageMakerPublicHubContentArn='arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<a model id that does not exist>').
4. Expected: HTTP 400, code ValidationException, message 'Requested source ARN does not exist.'; ListHubContents still returns N summaries and DescribeHub still reports InService. Observed: HTTP 200 with HubArn + a minted HubContentArn ending '/ModelReference/<that model id>'.
5. Confirm after the fix that a source ARN that DOES resolve is still accepted with 200 and listed as ModelReference content.

Cause 2:
1. Pick a hub name M that was never created (do NOT call CreateHub).
2. CreateHubContentReference(HubName=M, SageMakerPublicHubContentArn='arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<a model id that does not exist>').
3. Expected: HTTP 400, code ValidationException, message 'Requested source ARN does not exist.' — the source-ARN check wins over the missing hub. Observed: HTTP 400 ValidationException 'Hub with name M does not exist.'
4. DescribeHub(HubName=M) must still refuse as not found (no hub was created as a side effect).
