Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.update-hosted-zone-features-limits-exceeded-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.update-hosted-zone-features-limits-exceeded-rejected|run#5|AssertionError|assert baseline is None, f"expected a fresh zone to report no status yet, got {baseline!r}"
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 46b1631ad5cae1302ee6614ed55e72f6068ec28e

# route53 GetHostedZone reports Features.AcceleratedRecoveryStatus=DISABLED on a brand-new hosted zone instead of omitting the member until accelerated recovery is configured

> _Note: this issue was identified against the code base at commit `46b1631ad5cae1302ee6614ed55e72f6068ec28e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
1 net-new cause, in service route53.

Cause 1 of 1: a hosted zone that has never had accelerated recovery configured is served a concrete HostedZone.Features.AcceleratedRecoveryStatus value, so a client cannot tell "this zone has no accelerated-recovery state yet" from "accelerated recovery was configured and is now off".
Failing check ids: route53.update-hosted-zone-features-limits-exceeded-rejected.

AWS:      Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): GetHostedZone is GET /2013-04-01/hostedzone/{Id}, success 200, output {HostedZone @required, DelegationSet, VPCs}; HostedZone.Features -> com.amazonaws.route53#HostedZoneFeatures, whose AcceleratedRecoveryStatus member is OPTIONAL (not @required) and targets the AcceleratedRecoveryStatus enum [ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED], documented "The current status of accelerated recovery for the hosted zone." Because the member is optional and every value in the enum describes a configured or transitioning state, AWS leaves it OUT of the Features element for a zone created by CreateHostedZone on which UpdateHostedZoneFeatures has never run: recorded behavior shows the Features element present but carrying no AcceleratedRecoveryStatus until accelerated recovery has been requested on that zone. (Hypothesis: the member is populated only once a feature transition has been recorded for the zone; the model does not state the rule, the recording is what shows the member absent on a fresh zone.) No status code or error code is at issue in this cause: the recorded and emulated responses are both HTTP 200.
Emulator: GetHostedZone on a hosted zone created moments earlier by CreateHostedZone (public zone, Name <unique>.zone-features-test.com, a fresh CallerReference, no UpdateHostedZoneFeatures call in between) returns 200 whose HostedZone.Features carries AcceleratedRecoveryStatus = "DISABLED". The value is emitted for every zone regardless of whether any accelerated-recovery request has ever touched it, which is the same "constant table" shape reported for the sibling members in open issue 20261215T022652Z-route53-hostedzone-features-is-rendered-from-a-fixed.md.
Why:      a client that polls GetHostedZone to decide whether it must disable accelerated recovery before deleting a zone (an enabled zone blocks deletion) reads an authoritative "DISABLED" on a zone that has no accelerated-recovery state at all. On AWS the absent member is the signal that nothing has been configured; the emulator erases that distinction, so convergence loops that wait for the member to appear after an enable request see it already present, and tooling that records feature state for drift comparison stores a status AWS does not report and reports permanent drift against a real account. It also hides the related write-path behavior: the suite check halts on this read, so the redundant-disable refusal and the NoSuchHostedZone refusal on the same operation were never reached and are NOT part of this cause.
Fix:      the GetHostedZone handler's HostedZone/Features serializer and the per-zone feature state it reads — AcceleratedRecoveryStatus must be rendered only when the zone's stored feature state actually holds an accelerated-recovery status (seeded as absent at CreateHostedZone, set by UpdateHostedZoneFeatures), not emitted as a constant for every zone.
Traces:   behavioral check route53.update-hosted-zone-features-limits-exceeded-rejected (assertion at check_route53_update_hosted_zone_features_limits_exceeded_rejected.py line 32).

Related but not covering: open issue 20261215T022652Z-route53-hostedzone-features-is-rendered-from-a-fixed.md reports the OPPOSITE symptom for this member (AcceleratedRecoveryStatus MISSING where a recording reports it) and open issue 20261212T061815Z-route53-hosted-zone-features-subtree-is-unreadable-on.md reports an entirely absent Features element plus an unenforced UpdateHostedZoneFeatures guardrail write. Neither claims this check (the replay reports it with no owner and no stub path), and neither states the rule this cause needs: the member must track whether the zone has any accelerated-recovery state, so it is absent on a fresh zone and present once a transition has been recorded. A fixer closing either of those must still re-replay the check named here.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 216/243 passed (88.9%), 23 mismatched, 4 errored, 0 skipped, 0 unloadable, bootstrap_signal=false. Service route53: 186/190 (98%), 4 failed — three of them are OWNED by 20261214T200315Z-route53-2-net-new-causes-an-endpoint-health.md; the check below is reported with NO owning issue and no stub path.

[mismatch] route53.update-hosted-zone-features-limits-exceeded-rejected
  File "check_route53_update_hosted_zone_features_limits_exceeded_rejected.py", line 32, in run
    assert baseline is None, f"expected a fresh zone to report no status yet, got {baseline!r}"
  AssertionError: expected a fresh zone to report no status yet, got 'DISABLED'

The check's own words (docstring and inline comment): "A brand-new zone omits AcceleratedRecoveryStatus rather than reporting 'DISABLED'." The value is read as
  route53.get_hosted_zone(Id=zone_id)["HostedZone"].get("Features", {}).get("AcceleratedRecoveryStatus")
Expected: None (member absent from the Features element). Actual: 'DISABLED'.

No HTTP status, error code or error message diverges in this cause — both the recorded and the emulated GetHostedZone are 200; the divergence is the presence of an optional member in a success body. 'DISABLED' is not a value a fixer should special-case away: the requirement is that the member is rendered from the zone's stored accelerated-recovery state and is absent while that state is unset.

NOT exercised, and therefore not filed here: the same check goes on to assert that UpdateHostedZoneFeatures(HostedZoneId=<fresh zone>, EnableAcceleratedRecovery=False) is refused with InvalidInput / "Accelerated recovery is already disabled for this hosted zone", and that UpdateHostedZoneFeatures against a nonexistent id is refused with NoSuchHostedZone / "No hosted zone found with ID: <id>". The check aborts at line 32 before either call, so the emulator's behavior on them was never observed.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json):
- com.amazonaws.route53#HostedZoneFeatures {AcceleratedRecoveryStatus (optional, enum AcceleratedRecoveryStatus), PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}
- com.amazonaws.route53#AcceleratedRecoveryStatus enum values [ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED]
- AcceleratedRecoveryStatus member doc: "The current status of accelerated recovery for the hosted zone."
- GetHostedZone: GET /2013-04-01/hostedzone/{Id}, code 200, output {HostedZone @required, DelegationSet, VPCs}; errors InvalidInput(400), NoSuchHostedZone(404).

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 against it, or run check route53.update-hosted-zone-features-limits-exceeded-rejected on its own.
3. Call route53 CreateHostedZone with a fresh Name (e.g. <unique>.zone-features-test.com) and a fresh CallerReference; take HostedZone.Id from the 201 body.
4. Call route53 GetHostedZone with that Id and read HostedZone.Features.AcceleratedRecoveryStatus without having called UpdateHostedZoneFeatures on the zone.
5. Expected: the Features element carries no AcceleratedRecoveryStatus member (the client-side lookup yields None). Actual: the emulator returns 200 with AcceleratedRecoveryStatus = 'DISABLED', and the check fails with "expected a fresh zone to report no status yet, got 'DISABLED'".
6. Re-run the check after the fix: it must get past line 32 and go on to exercise the two UpdateHostedZoneFeatures refusals, which this issue does not cover.
