Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.application-status-check-suppression-client-token-replay ec2.application-status-check-suppression-token-reuse-with-new-duration-rejected ec2.disable-application-status-check-suppression-replayed-token-ends-the-newer-window ec2.create-instance-connect-endpoint-repeated-client-token-returns-the-same-endpoint ec2.instance-connect-endpoint-client-token-reuse-with-changed-parameters-rejected ec2.run-instances-client-token-is-scoped-to-the-subnet-zone ec2.create-network-acl-client-token-reused-with-other-tags-rejected ec2.create-route-server-repeated-client-token-returns-the-same-route-server ec2.route-server-endpoint-client-token-replay-creates-one-endpoint ec2.managed-prefix-list-client-token-reuse-with-changed-max-entries-rejected ec2.launch-template-client-token-reused-with-other-data-rejected ec2.network-insights-path-client-token-replay-returns-the-first-path ec2.replace-root-volume-task-client-token-retry-replaces-the-root-once
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.application-status-check-suppression-client-token-replay|_entry#12|AssertionError|assert resp.get("UnsuccessfulResults", []) == [], (
Issue-Key: ec2.application-status-check-suppression-token-reuse-with-new-duration-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: ec2.disable-application-status-check-suppression-replayed-token-ends-the-newer-window|_window#28|AssertionError|assert failed == [] and len(done) == 1, (
Issue-Key: ec2.create-instance-connect-endpoint-repeated-client-token-returns-the-same-endpoint|run#31|AssertionError|assert (code, message) == ("IdempotentParameterMismatch",
Issue-Key: ec2.instance-connect-endpoint-client-token-reuse-with-changed-parameters-rejected|run#17|AssertionError|assert refused == ("IdempotentParameterMismatch", _MISMATCH), (
Issue-Key: ec2|RunInstances|IdempotentParameterMismatch
Issue-Key: ec2.create-network-acl-client-token-reused-with-other-tags-rejected|run#15|AssertionError|assert refused == ("IdempotentParameterMismatch", f"Wrong arguments for request with token {token}"), f"reusing the token with other tags answered {refused!r}"
Issue-Key: ec2.create-route-server-repeated-client-token-returns-the-same-route-server|run#19|AssertionError|assert (code, message) == ("InvalidClientToken", f"Client token {token} is invalid."), (
Issue-Key: ec2.route-server-endpoint-client-token-replay-creates-one-endpoint|run#35|AssertionError|assert [n["NetworkInterfaceId"] for n in enis] == [eni_id], (
Issue-Key: ec2.managed-prefix-list-client-token-reuse-with-changed-max-entries-rejected|run#11|AssertionError|assert (code, message) == ("IdempotentParameterMismatch", _MISMATCH_MESSAGE), (
Issue-Key: ec2.launch-template-client-token-reused-with-other-data-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: ec2.network-insights-path-client-token-replay-returns-the-first-path|run#17|AssertionError|assert replay["NetworkInsightsPathId"] == first_id, "the replayed token minted a second path id"
Issue-Key: ec2.replace-root-volume-task-client-token-retry-replaces-the-root-once|run#25|AssertionError|assert new_root and new_root != original_root, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 5eb4691145a5b5c1041683c37df2dbe1c09d0fb6

# EC2 ClientToken idempotency: a replayed token is answered with a conflict or a duplicate instead of the first result (3 causes)

> _Note: this issue was identified against the code base at commit `5eb4691145a5b5c1041683c37df2dbe1c09d0fb6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartApplicationStatusCheckSuppression

## Description
Three net-new root causes in one service, all in the client-token (idempotency) path of create-style operations. No open issue carries these replay keys.

Cause 1 of 3: an application-status-check suppression replayed with the same ClientToken is reported as a conflict.
AWS: a request replayed with the same client token and the same parameters is idempotent — it returns the first call's result, i.e. the instance appears under SuccessfulResults and UnsuccessfulResults is empty; a replay with the SAME token but a CHANGED duration is refused with IdempotentParameterMismatch, and ending the suppression with a replayed token acts on the window the first call made.
Emulator: the replay is answered 200 with the instance under UnsuccessfulResults and Reason 'Application status check suppression is already in effect for this instance' (SuccessfulResults empty) — the token is ignored and the call is treated as a fresh, conflicting request; the changed-duration replay is likewise accepted (200) instead of refused.
Why: a client retrying a timed-out call (every SDK retry does) is told its suppression failed when it succeeded, and a genuinely inconsistent replay is accepted.
Fix: client-token handling in the StartApplicationStatusCheckSuppression / DisableApplicationStatusCheckSuppression handlers and their state.
Traces: ec2.application-status-check-suppression-client-token-replay, ec2.application-status-check-suppression-token-reuse-with-new-duration-rejected, ec2.disable-application-status-check-suppression-replayed-token-ends-the-newer-window.

Cause 2 of 3: a replay whose parameters match is refused as IdempotentParameterMismatch.
AWS: the comparison is against the parameters of the first request; a member whose value equals the first call's (including one the first call defaulted) is NOT a mismatch — the first result is returned. IdempotentParameterMismatch ('Parameters on this idempotent request are inconsistent with parameters used in previous request(s)' / RunInstances: 'Arguments on this idempotent request are inconsistent with arguments used in previous request(s).') is reserved for a real difference.
Emulator: raises IdempotentParameterMismatch for a matching replay — CreateInstanceConnectEndpoint replayed with PreserveClientIp at its first-call value, and RunInstances replayed with the same token in the same subnet/zone.
Why: a retried create fails permanently instead of returning the resource the first call made, and the caller cannot tell whether the resource exists.
Fix: the idempotency comparison (normalise defaults before comparing) in those handlers.
Traces: ec2.create-instance-connect-endpoint-repeated-client-token-returns-the-same-endpoint, ec2.run-instances-client-token-is-scoped-to-the-subnet-zone, ec2.instance-connect-endpoint-client-token-reuse-with-changed-parameters-rejected.

Cause 3 of 3: create operations whose ClientToken is not honoured at all.
AWS: CreateNetworkAcl, CreateRouteServer / CreateRouteServerEndpoint, CreateManagedPrefixList, CreateLaunchTemplate, CreateNetworkInsightsPath and CreateReplaceRootVolumeTask are all idempotent on ClientToken: a replay with the same token returns the first resource (one resource, one id), and a replay with the same token but different parameters is refused with IdempotentParameterMismatch.
Emulator: the replays do not round-trip to the first resource and the inconsistent replays are not refused, as the checks below record.
Why: a retried create mints a second resource (a second prefix list, a second route server, a second root-volume replacement), which is the one failure idempotency tokens exist to prevent.
Fix: ClientToken storage and lookup in those create handlers.
Traces: ec2.create-network-acl-client-token-reused-with-other-tags-rejected, ec2.create-route-server-repeated-client-token-returns-the-same-route-server, ec2.route-server-endpoint-client-token-replay-creates-one-endpoint, ec2.managed-prefix-list-client-token-reuse-with-changed-max-entries-rejected, ec2.launch-template-client-token-reused-with-other-data-rejected, ec2.network-insights-path-client-token-replay-returns-the-first-path, ec2.replace-root-volume-task-client-token-retry-replaces-the-root-once.

## Evidence
Expected (AWS) vs Actual (emulator):
1) replayed suppression returns the first result (SuccessfulResults names the instance) vs 200 with UnsuccessfulResults [{'InstanceId': 'i-...', 'Reason': 'Application status check suppression is already in effect for this instance'}] and SuccessfulResults []; the changed-duration replay is accepted the same way instead of being refused.
2) matching replay returns the first resource vs ClientError IdempotentParameterMismatch 'Parameters on this idempotent request are inconsistent with parameters used in previous request(s)' (CreateInstanceConnectEndpoint) and 'Arguments on this idempotent request are inconsistent with arguments used in previous request(s).' (RunInstances).
3) replayed create returns the first id / inconsistent replay refused with IdempotentParameterMismatch vs neither, per the listed checks.

## Steps to Reproduce
1) StartApplicationStatusCheckSuppression(ClientToken=t, ...) twice with identical parameters; then once more with the same token and a different duration.
2) CreateInstanceConnectEndpoint(ClientToken=t, SubnetId=s) then replay with the same token adding PreserveClientIp at its first-call value; RunInstances(ClientToken=t) twice in the same subnet.
3) CreateNetworkAcl / CreateRouteServer / CreateManagedPrefixList / CreateLaunchTemplate / CreateNetworkInsightsPath / CreateReplaceRootVolumeTask with a repeated ClientToken, once identical and once with a changed member.
