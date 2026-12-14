Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.update-hosted-zone-features-limits-exceeded-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.update-hosted-zone-features-limits-exceeded-rejected|run#5|AssertionError|assert baseline is None, f"expected a fresh zone to report no status yet, got {baseline!r}"
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: e2032517f1feda613a48a48c01d76e46796cb492

# route53 GetHostedZone reports Features.AcceleratedRecoveryStatus = DISABLED on a brand-new hosted zone, where AWS reports no accelerated-recovery status at all until the feature has been used

> _Note: this issue was identified against the code base at commit `e2032517f1feda613a48a48c01d76e46796cb492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
1 net-new root cause, grounded in the one failing route53 check the replay report marks neither ALREADY FILED nor OWNED.

Related but NOT covering: open issue 20261212T061815Z-route53-hosted-zone-features-subtree-is-unreadable-on.md reports the OPPOSITE direction on the same serializer (Features and HostedZoneTier ABSENT where AWS renders them, and armed guardrails rendered DISABLED), and open issue 20261209T094905Z-route53-hosted-zone-responses-omit-hostedzonetier-and-misreport.md the same serializer family. Neither claims the member reported here: an AcceleratedRecoveryStatus PRESENT where AWS emits none. A fixer closing either must still re-replay the check named below, because a 'always render the whole Features block' fix makes this divergence worse.

Cause 1 of 1: GetHostedZone renders HostedZone.Features.AcceleratedRecoveryStatus = 'DISABLED' for a hosted zone created moments earlier whose accelerated-recovery feature has never been touched. AWS leaves that member unset for such a zone: the status appears only once a request has moved the feature (ENABLING/ENABLED/DISABLING/DISABLED and the failure variants are all states a toggle puts the zone INTO), so its absence is how a client distinguishes 'this zone has never had accelerated recovery configured' from 'it is configured off'. The emulator seeds the member with a fixed default instead of leaving it unset.
Failing check ids: route53.update-hosted-zone-features-limits-exceeded-rejected

AWS: Smithy (com.amazonaws.route53#AWSDnsV20130401) — GetHostedZone is GET /2013-04-01/hostedzone/{Id}, success 200, returning the required HostedZone; HostedZone.Features -> HostedZoneFeatures is OPTIONAL, and its member AcceleratedRecoveryStatus -> enum AcceleratedRecoveryStatus [ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED] is optional too, documented only as "The current status of accelerated recovery for the hosted zone." The model therefore does not mandate a value, and that a FRESH zone carries none is recorded behavior only: the behavioral check reads GetHostedZone on a just-created zone and requires HostedZone.Features.AcceleratedRecoveryStatus to be absent (its helper returns None when either Features or the member is missing), before any UpdateHostedZoneFeatures call is made. Downstream of that read the same recorded behavior has UpdateHostedZoneFeatures(HostedZoneId=<fresh zone>, EnableAcceleratedRecovery=False) refused HTTP 400 InvalidInput with Message exactly "Accelerated recovery is already disabled for this hosted zone" (all fixed text, no variable part), and UpdateHostedZoneFeatures against a nonexistent zone id refused 404 NoSuchHostedZone with Message "No hosted zone found with ID: <HostedZoneId>" — fixed text "No hosted zone found with ID: " plus the id taken from the request — with neither refusal changing the zone's feature state. Those two legs were never reached in this run and are not separately graded here; a fixer should expect them to be graded once the read is corrected.

Emulator: the first GetHostedZone on the newly created zone already reports an accelerated-recovery status. Replay verdict mismatch, verbatim:
  File "check_route53_update_hosted_zone_features_limits_exceeded_rejected.py", line 32, in run
    assert baseline is None, f"expected a fresh zone to report no status yet, got {baseline!r}"
  AssertionError: expected a fresh zone to report no status yet, got 'DISABLED'

Why: the member's presence is the signal that the feature has been configured. A client that reads the zone and branches on 'AcceleratedRecoveryStatus present' sees an unconfigured zone as configured-off, so it skips the enable it would otherwise perform, or reports drift against a desired state that legitimately omits the field. Worse, it reads back a value AWS would not have given it and then submits a redundant disable believing it is a transition, which AWS refuses 400 InvalidInput — so the client's error handling for that refusal is never exercised against the emulator while live traffic hits it immediately.

Fix: the GetHostedZone handler's HostedZone/HostedZoneFeatures serializer and the hosted-zone feature state CreateHostedZone seeds — the accelerated-recovery status must be unset on a zone no features request has touched, and rendered only from a real recorded transition, rather than defaulted to DISABLED at creation. The UpdateHostedZoneFeatures handler's refusals for a redundant disable and an unknown zone id share that same state and should be checked while in the file.

Traces: route53.update-hosted-zone-features-limits-exceeded-rejected (mismatch). Component files: services/service-com-amazonaws-route53-awsdnsv20130401/src/state.rs (the hosted-zone feature state and its Default/creation seeding, around the accelerated-recovery constants near line 194), services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/get_hosted_zone.rs and src/ops/update_hosted_zone_features.rs.

## Evidence
Expected (AWS): CreateHostedZone(Name=<fresh name>, CallerReference=<uuid>) followed immediately by GetHostedZone(Id=<new zone id>) returns 200 whose HostedZone carries no accelerated-recovery status — either no Features element or a Features element without AcceleratedRecoveryStatus — so a reader resolves the status to None. Only after an UpdateHostedZoneFeatures that actually moves the feature does a status appear.

Actual (emulator): the first GetHostedZone on that zone reports HostedZone.Features.AcceleratedRecoveryStatus = 'DISABLED'. Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout, check route53.update-hosted-zone-features-limits-exceeded-rejected, verdict mismatch:
  File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_route53_update_hosted_zone_features_limits_exceeded_rejected.py", line 32, in run
    assert baseline is None, f"expected a fresh zone to report no status yet, got {baseline!r}"
  AssertionError: expected a fresh zone to report no status yet, got 'DISABLED'
The check stops there, so the two refusal legs it goes on to grade were not observed in this run: UpdateHostedZoneFeatures(EnableAcceleratedRecovery=False) on that zone must be 400 InvalidInput with Message "Accelerated recovery is already disabled for this hosted zone", UpdateHostedZoneFeatures(HostedZoneId='Z00000000000000000000', EnableAcceleratedRecovery=True) must be 404 NoSuchHostedZone with Message "No hosted zone found with ID: Z00000000000000000000" (the id is request-derived; the sentence prefix is fixed), and neither may change the real zone's feature state.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZoneFeatures {AcceleratedRecoveryStatus (optional, enum AcceleratedRecoveryStatus), PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}; AcceleratedRecoveryStatus values [ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED]; member doc "The current status of accelerated recovery for the hosted zone." Nothing in the model makes the member mandatory or gives it a default.

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. route53: CreateHostedZone(Name='<unique>.zone-features-test.com', CallerReference=<uuid>) and note HostedZone.Id.
3. route53: GetHostedZone(Id=<that id>) immediately and read HostedZone.Features.AcceleratedRecoveryStatus. Observe 'DISABLED'; AWS reports no such status for a zone whose accelerated-recovery feature has never been configured (the member, or the whole Features element, is absent).
4. Then (currently unreached): UpdateHostedZoneFeatures(HostedZoneId=<that id>, EnableAcceleratedRecovery=False) must be refused 400 InvalidInput "Accelerated recovery is already disabled for this hosted zone"; UpdateHostedZoneFeatures(HostedZoneId='Z00000000000000000000', EnableAcceleratedRecovery=True) must be refused 404 NoSuchHostedZone "No hosted zone found with ID: Z00000000000000000000"; re-read the zone after each refusal and confirm its feature state is unchanged.
5. Replay route53.update-hosted-zone-features-limits-exceeded-rejected to confirm.
