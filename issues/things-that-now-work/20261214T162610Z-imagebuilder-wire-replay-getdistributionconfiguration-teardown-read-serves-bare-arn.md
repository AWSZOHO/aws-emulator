Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-distribution-config-multi-region
Issue-Step: teardown#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-distribution-config-multi-region
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|GetDistributionConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: fa99b0a58205bf646e721ce6138d352de7fc8ed6

# Wire replay: GetDistributionConfiguration teardown read serves bare-ARN not-found message where the recording requires the resource-labelled template

> _Note: this issue was identified against the code base at commit `fa99b0a58205bf646e721ce6138d352de7fc8ed6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
This issue carries ONE net-new root cause (Cause 1 of 1), observed on the WIRE corpus simparity-wire-aws-v1. The diverging step carries no stub_path (no unimplemented operation blocks it) and an EMPTY owned_by, so no open issue carries its replay key.

RELATED OPEN ISSUES, named up front so the fixer reconciles instead of flipping one shared formatter yet again — none of them carries this fixture/step binding, so none covers this failure:
- 20261213T051757Z-imagebuilder-image-builder-distribution-configuration-not-found-refusal-serves--r2.md (open) requires this SAME resource-labelled template, but from two BEHAVIORAL checks (imagebuilder.create-distribution-configuration-get-roundtrip, imagebuilder.update-distribution-configuration-persists-new-region), not from this wire fixture.
- 20261201T123631Z-ec2-iam-imagebuilder-distribution-configuration-not-found-refusal.md (open) requires the labelled template from the pipeline-reference call site.
- 20261202T193036Z-ec2-iam-imagebuilder-getdistributionconfiguration-on-a-directly-deleted.md (open) requires the OPPOSITE bare-ARN wording for a direct own read of a standalone-deleted configuration. The recordings therefore require BOTH templates for distribution configurations, so the template has to be selected per CALL SITE and not by flipping the single global per-resource-type entry again.

=== Cause 1 of 1: after the multi-region distribution configuration is deleted in teardown, GetDistributionConfiguration on its ARN is refused with the correct 404 and code but with the bare-ARN message instead of AWS's resource-labelled not-found template ===
Fixture: imagebuilder-distribution-config-multi-region, step teardown#6.

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): GetDistributionConfiguration is GET /GetDistributionConfiguration, success 200, with one required httpQuery member distributionConfigurationArn (target DistributionConfigurationArn, pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$); its modeled errors are CallRateLimitExceededException (429), ClientException (400), ForbiddenException (403), InvalidRequestException (400), ServiceException (500) and ServiceUnavailableException (503). ResourceNotFoundException is NOT bound to this operation, so the model states nothing about this refusal and the requirement here is recorded behavior only. The recording requires, for a read of a distribution configuration ARN after that configuration has been deleted on this path: HTTP 404 with the message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." Its FIXED text is "The following required resource '", "' cannot be found: '" and "'."; its VARIABLE parts are the resource label of the resource being resolved (DistributionConfiguration here) and the ARN echoed from the request's distributionConfigurationArn member. The partition, region, 12-digit account id and generated configuration name inside any recorded ARN are per-run values that fill the template and are not part of the requirement.

Emulator: the HTTP status is correct (expected 404, got 404) and the refusal itself is correct; only $.message diverges. The emulator serves the bare-ARN template "The resource ARN '<distributionConfigurationArn>' was not found." — fixed text "The resource ARN '" and "' was not found.", with the request's ARN as its only variable part. The resource label is dropped entirely, so the message does not identify which resource type failed to resolve.

Why: an HTTP status, an error code and an error message are all requirements. A client, deployment tool or operator that matches AWS's fixed not-found text — or that tells a missing REQUIRED REFERENCE apart from a plain read miss by exactly that wording — sees a mismatch on an otherwise correct refusal, and error text captured against the emulator is not portable back to real AWS. Teardown-time reconciliation loops that branch on the resource label never see it.

Fix: the not-found branch of the GetDistributionConfiguration handler in the imagebuilder service crate and the shared not-found message formatter it calls. Make the wording a property of the call site (resolution of a configuration deleted on this multi-region distribution path, versus the standalone-residue own read that open issue 20261202T193036Z requires the bare-ARN text for) rather than one global entry per resource type, so this requirement and the contradicting open one can both hold. File and line citations belong under Traces, never a patch or a recorded value.

Traces: imagebuilder-distribution-config-multi-region#teardown#6.

## Evidence
One replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 53 fixtures replayed, 479 steps total, 441 passed (score 92.1%), 33 mismatched, 5 blocked, 0 errored, bootstrap_signal false, emulator_up true (/__admin/health answered 200 and the :41235 data listener accepts). Two unowned divergence clusters were reported; the other one (logs DeleteLogGroup) is marked OWNED by an open issue and is excluded. get_bootstrap_status reports the imagebuilder crate bootstrapped and nothing pending, so this is a fidelity divergence, not a bootstrap gap.

[mismatch] fixture imagebuilder-distribution-config-multi-region, step teardown#6, service imagebuilder, operation GetDistributionConfiguration
  expected_status 404, actual_status 404 — status matches
  $.message: value_mismatch
    expected: "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'."
    actual:   "The resource ARN '<distributionConfigurationArn>' was not found."
  divergence_key: service=imagebuilder|GetDistributionConfiguration|status=404->404|keys=$.message
  affected (1): imagebuilder-distribution-config-multi-region#teardown#28 is not involved; the cluster's sole member is this step.
  stub_path: empty (not blocked by an unimplemented operation). owned_by: empty (no open issue carries this replay key).

Required template's fixed text: "The following required resource '" + <resource label> + "' cannot be found: '" + <arn echoed from the request> + "'." — served template's fixed text: "The resource ARN '" + <arn echoed from the request> + "' was not found." The ARN printed in the raw replay output (arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-probe-imagebuilder-ib-dist-multi-ecca2561) is generated per run: its partition, region, account id and generated name fill the template and are not part of the requirement.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it; confirm /__admin/health answers 200 and the data listener accepts.
2. imagebuilder CreateDistributionConfiguration(name=<generated name>, distributions=[{region: <region A>, amiDistributionConfiguration: {name: "<generated>-{{ imagebuilder:buildDate }}"}}, {region: <region B>, amiDistributionConfiguration: {...}}], clientToken=<uuid>) and keep the returned distributionConfigurationArn.
3. Exercise the multi-region fixture body (Get/Update/List round-trips) as recorded; those steps pass today.
4. In teardown, DeleteDistributionConfiguration(distributionConfigurationArn=<that arn>).
5. GetDistributionConfiguration(distributionConfigurationArn=<that same arn>).
   Expected (this recording): HTTP 404 with message "The following required resource 'DistributionConfiguration' cannot be found: '<that arn>'."
   Observed: HTTP 404 with message "The resource ARN '<that arn>' was not found."
6. Before changing anything, reconcile with open issue 20261202T193036Z (requires the BARE-ARN wording for a directly deleted standalone configuration read by its own Get*) and open issues 20261201T123631Z / 20261213T051757Z (both require the resource-labelled wording from other call sites). Select the template per call site instead of flipping the single shared formatter again.
7. Re-replay fixture imagebuilder-distribution-config-multi-region step teardown#6 and confirm it passes, and that the checks named in the open issues above are not re-broken.
