Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs
Issue-Step: teardown#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs imagebuilder-create-distribution-configuration-rejects-an-unknown-region imagebuilder-distribution-configuration-accepts-an-empty-distribution-list imagebuilder-ibp-traj-cleanup-in-dependency-order imagebuilder-ibp-traj-distribution-config-mistakes
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|GetDistributionConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: cc245cf1de38c034cc4683fe042881995646344b

# imagebuilder: GetDistributionConfiguration not-found refusal serves the resource-labelled template where the wire corpus requires AWS's bare-ARN wording

> _Note: this issue was identified against the code base at commit `cc245cf1de38c034cc4683fe042881995646344b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
This issue carries ONE net-new root cause (Cause 1 of 1), found on the wire corpus simparity-wire-aws-v1. The divergence cluster was marked neither blocked by an unimplemented scaffold stub nor OWNED by any open issue, so nothing already filed carries its replay key. The cluster has 6 members across 6 fixtures, all the same cause.

RELATED OPEN ISSUES, named up front so the fixer reconciles instead of flipping the shared wording a further time:
- 20261202T193036Z-ec2-iam-imagebuilder-getdistributionconfiguration-on-a-directly-deleted.md (open, behavioral corpus) requires exactly the same wording this wire cluster requires (the bare-ARN text on a direct own read of a deleted distribution configuration), but its Issue-Trace-Ids/Issue-Key name a behavioral check, not a wire fixture step, so it does not carry this cluster's replay key.
- 20261201T123631Z-ec2-iam-imagebuilder-distribution-configuration-not-found-refusal.md (open) requires the OPPOSITE template (resource-labelled) for a distribution configuration deleted as a pipeline's REQUIRED REFERENCE. Both requirements have to hold at once, so the template must be selected per call site, not by one global per-resource-type entry.
The global formatter has already been flipped repeatedly in both directions (resolved 20261118T174922Z -> labelled, 20261125T084656Z -> bare-ARN, 20261130T191241Z -> labelled, 20261208T210452Z / 20261213T051757Z -> labelled again); the emulator currently serves the labelled template everywhere. Do NOT flip it globally again.

=== Cause 1 of 1: a direct GetDistributionConfiguration on an ARN this account created and then deleted is refused with the resource-labelled template instead of the bare-ARN text ===
Fixture: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs, step teardown#6.

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): GetDistributionConfiguration is GET /GetDistributionConfiguration (success 200) with one required httpQuery member distributionConfigurationArn (pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$). Its modeled errors are CallRateLimitExceededException (429), ClientException (400), ForbiddenException (403), InvalidRequestException (400), ServiceException (500) and ServiceUnavailableException (503) — ResourceNotFoundException is NOT bound to this operation, so the model states nothing about this refusal and the requirement here is recorded behavior only. The recording requires, for a read of a distribution-configuration ARN that no longer exists: HTTP 404 with error code ResourceNotFoundException and the message "The resource ARN '<distributionConfigurationArn>' was not found." The fixed text of that template is "The resource ARN '" and "' was not found."; the only variable part is the ARN, echoed back from the request's distributionConfigurationArn. The region, 12-digit account id and generated configuration name inside the recorded ARN (…:us-west-2:000000000000:distribution-configuration/sim2real-probe-ib-dist-license-8be3f215) are per-run values filling that template and are NOT part of the requirement.

Emulator: the HTTP status is correct (404) and so is the error code; only the message text diverges. The emulator answers the resource-labelled template instead: "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." — i.e. fixed text "The following required resource '", the resource label "DistributionConfiguration", "' cannot be found: '" and "'.". This is reported by the replay as $.message value_mismatch on 6 steps across 6 fixtures (teardown reads of a deleted distribution configuration, plus one dependency-ordered cleanup task).

Why: an HTTP status, an error code and an error message are all requirements. A client, deployment tool or operator that matches AWS's fixed not-found text — or that distinguishes an unresolvable REQUIRED REFERENCE from a plain read miss by precisely this wording — sees a mismatch on an otherwise correct refusal, and any text captured against the emulator is not portable back to real AWS. Because the divergence falls on teardown/cleanup steps, scripted teardown that treats "already gone" as success by matching the bare-ARN message instead reports an unexpected error and leaves cleanup looking failed.

Fix: the not-found branch of the GetDistributionConfiguration handler in the imagebuilder service crate, and the shared not-found message formatter it calls. Make the template a property of the CALL SITE (a direct own read of a deleted configuration -> bare-ARN text; resolution of a required reference held by another resource -> resource-labelled text) rather than one global entry per resource type, so this requirement and the contradicting one in 20261201T123631Z can both hold. File and line citations belong under Traces, never a patch.

Traces: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs#teardown#6 (representative) and the 5 other members of the same cluster: #teardown#7 of the same fixture, imagebuilder-create-distribution-configuration-rejects-an-unknown-region#teardown#5, imagebuilder-distribution-configuration-accepts-an-empty-distribution-list#teardown#4, imagebuilder-ibp-traj-cleanup-in-dependency-order#task#19, imagebuilder-ibp-traj-distribution-config-mistakes#teardown#9.

## Evidence
One replay of the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout: 530 steps total, 473 passed (89.2%), 52 mismatched, 0 errored, 5 blocked, 61 fixtures replayed, bootstrap_signal false — so the service answers and this is a fidelity divergence, not a bootstrap gap. 7 divergence clusters were reported; 6 are marked OWNED by open issues (logs DeleteLogGroup by 20261103T165236Z, and four imagebuilder maxResults/clientToken/nextToken clusters by 20261216T234518Z) and are not part of this issue. The cluster below is the unowned remainder.

[mismatch] service=imagebuilder | GetDistributionConfiguration | status 404 -> 404 | keys=$.message
  fixture: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs
  step:    teardown#6
  affected_count: 6
  detail:  $.message: value_mismatch

Expected (recording), reading a deleted distribution configuration:
  HTTP 404, code ResourceNotFoundException
  message "The resource ARN '<distributionConfigurationArn>' was not found."
Observed:
  HTTP 404, code ResourceNotFoundException
  message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'."   <- DIVERGES

Status and error code match on every member of the cluster; only the message text diverges. The ARN quoted in the raw replay output (arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-probe-ib-dist-license-8be3f215) is generated per run — its region, account id and name fill the template and are not part of the requirement.

Note for the fixer: the SAME wording requirement is already described, from the behavioral corpus, in open issue 20261202T193036Z, and the OPPOSITE wording is required by open issue 20261201T123631Z for the pipeline-required-reference call site. Correcting this cluster must not re-break that one.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. imagebuilder CreateDistributionConfiguration(name=<tok>, distributions=[{region: <region>, amiDistributionConfiguration: {name: "<tok>-{{ imagebuilder:buildDate }}"}}]) — a standalone configuration that no image pipeline references.
3. DeleteDistributionConfiguration(distributionConfigurationArn=<that arn>).
4. GetDistributionConfiguration(distributionConfigurationArn=<that same, now dead, arn>).
   Expected (this recording): HTTP 404, x-amzn-errortype ResourceNotFoundException, message "The resource ARN '<distributionConfigurationArn>' was not found." with the ARN echoed from the request.
   Observed: HTTP 404, ResourceNotFoundException, message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'.".
5. Before changing anything, reconcile with open issues 20261202T193036Z (same requirement, behavioral key) and 20261201T123631Z (requires the resource-labelled template where the dead ARN is a pipeline's required reference). Select the template per call site — own read of a directly deleted configuration vs. resolution of a required reference — instead of flipping the shared formatter globally again.
6. Re-replay the wire corpus and confirm all 6 members of this cluster pass: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs#teardown#6 and #teardown#7, imagebuilder-create-distribution-configuration-rejects-an-unknown-region#teardown#5, imagebuilder-distribution-configuration-accepts-an-empty-distribution-list#teardown#4, imagebuilder-ibp-traj-cleanup-in-dependency-order#task#19, imagebuilder-ibp-traj-distribution-config-mistakes#teardown#9 — and confirm the checks named in the issues above have not been re-broken.
