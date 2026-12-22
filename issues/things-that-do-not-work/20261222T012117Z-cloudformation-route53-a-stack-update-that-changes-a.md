Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check
Issue-Key: cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check|run#16|AssertionError|assert updated == "UPDATE_COMPLETE", f"stack update ended {updated!r}"
Issue-Key: cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check|run#18|AssertionError|assert updated == "UPDATE_COMPLETE", f"stack update ended {updated!r}"
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8ab96f8d5654b3a43e86dbf0582ae4fde94eb247

# cloudformation__route53: a stack update that changes a create-only AWS::Route53::HealthCheck property (Type, MeasureLatency) rolls back instead of replacing the health check

> _Note: this issue was identified against the code base at commit `8ab96f8d5654b3a43e86dbf0582ae4fde94eb247`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
1 net-new root cause in the AWS::Route53::HealthCheck CloudFormation resource provider, grounded in two failing behavioral checks. Neither check is marked ALREADY FILED or OWNED in this replay report, so no open issue carries their replay key: the open issue 20261209T124555Z-cloudformation-route53-route-53-cloudformation-replacement-in-place-updates-of.md lists both check ids, but its Issue-Key entries for them bind to the `_endpoint_host#3` function-URL assertion (its Cause 3), which now passes — the checks get past building the health-check endpoint and fail on the stack update itself, which that issue's causes (RecordSet/RecordSetGroup/HostedZone replacement) do not describe. The resolved issue 20261127T125033Z-cloudformation-route53-3-net-new-causes-aws-route53.md covered the IN-PLACE update path of AWS::Route53::HealthCheck (comment/tags); the cause below is the REPLACEMENT path for create-only properties and is distinct from it.

Cause 1 of 1: changing a create-only member of HealthCheckConfig on a deployed AWS::Route53::HealthCheck ends the stack update in UPDATE_ROLLBACK_COMPLETE instead of replacing the health check. Failing checks: cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check (MeasureLatency false -> true), cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check (Type HTTPS -> HTTPS_STR_MATCH with SearchString).

AWS: Smithy (com.amazonaws.route53#AWSDnsV20130401) states these members are immutable on an existing health check — HealthCheckConfig.Type (required enum HealthCheckType) documents "You can't change the value of Type after you create a health check.", and HealthCheckConfig.MeasureLatency (boolean) documents "You can't change the value of MeasureLatency after you create a health check." (the same note is on RequestInterval and EndpointType). Because the Route 53 API cannot mutate them, they are create-only properties of the CloudFormation resource, so an UpdateStack that changes either one REPLACES the resource: CloudFormation creates a new health check with the new configuration, the stack's Ref/Outputs carry the NEW health-check id (a different uuid), the stack reaches UPDATE_COMPLETE, and the superseded health check is deleted — reading the old id then answers the modeled error NoSuchHealthCheck (Smithy: NoSuchHealthCheck, client error, httpError 404) whose message is the fixed sentence "A health check with id <id> does not exist." with <id> being the requested HealthCheckId. The replacement keeps the unchanged members: Type/FullyQualifiedDomainName/Port/ResourcePath as declared, MeasureLatency true, SearchString set for HTTPS_STR_MATCH.

Emulator: UpdateStack is accepted, but the stack settles at UPDATE_ROLLBACK_COMPLETE, so no new health check is created, the stack's ProbeId output still names the original health check, and the old health check is still readable through GetHealthCheck. Hypothesis (from the sibling NotImplemented reasons this provider family emits, e.g. "NotImplemented: this emulator does not change the properties of an existing AWS::Route53::<Type> in place; the resource was left as it is."): the provider has no replacement (create-new-then-delete-old) plan for a create-only property change and fails the resource update instead.

Why: a client can never evolve a deployed Route 53 health check's type, its string match, or its latency measurement through CloudFormation. Every such deploy reports failure and rolls back, the infrastructure is pinned to the configuration it was first created with, and the replacement semantics a template author relies on (new id in Ref/GetAtt, old id gone with NoSuchHealthCheck) are unobservable.

Fix: the replacement path of the AWS::Route53::HealthCheck resource provider in the CloudFormation provisioning engine — a change to a create-only member of HealthCheckConfig must be planned as a replacement (CreateHealthCheck for the new configuration, re-point the logical id and the stack outputs at the new physical id, DeleteHealthCheck for the superseded one) rather than failing the resource update; the create-only set must at least include Type, MeasureLatency, RequestInterval and EndpointType, and the in-place path must stay for the mutable members.

Traces: cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check, cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check.

## Evidence
Replay report, service heading '### cloudformation__route53':

  #### [mismatch] cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check
  File "check_...measure_latency_change_replaces_the_health_check.py", line 210, in run
  assert updated == "UPDATE_COMPLETE", f"stack update ended {updated!r}"
  AssertionError: stack update ended 'UPDATE_ROLLBACK_COMPLETE'

  #### [mismatch] cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check
  File "check_...type_change_replaces_the_health_check.py", line 212, in run
  assert updated == "UPDATE_COMPLETE", f"stack update ended {updated!r}"
  AssertionError: stack update ended 'UPDATE_ROLLBACK_COMPLETE'

Both checks reach CREATE_COMPLETE first and read the deployed health check back correctly (MeasureLatency false / Type HTTPS with no SearchString), so only the update leg diverges.

Expected (AWS), per check:
- MeasureLatency false -> true: DescribeStacks reports StackStatus 'UPDATE_COMPLETE'; the ProbeId output is a NEW uuid-shaped health-check id different from the old one; GetHealthCheck(new id) reports HealthCheckConfig with MeasureLatency=true and (Type, FullyQualifiedDomainName, Port) unchanged at ('HTTPS', <the endpoint host>, 443); GetHealthCheck(old id) is refused with Code 'NoSuchHealthCheck' and Message 'A health check with id <id> does not exist.' — fixed text apart from <id>, which is the HealthCheckId from the request.
- Type HTTPS -> HTTPS_STR_MATCH: StackStatus 'UPDATE_COMPLETE'; a new health-check id; GetHealthCheck(new id) reports Type 'HTTPS_STR_MATCH' with SearchString equal to the template's search string and (FullyQualifiedDomainName, Port, ResourcePath) unchanged at (<the endpoint host>, 443, '/'); GetHealthCheck(old id) refused with 'NoSuchHealthCheck' / 'A health check with id <id> does not exist.'

Actual (emulator): StackStatus settles at 'UPDATE_ROLLBACK_COMPLETE' in both cases, so none of the post-update reads are reached: no replacement health check exists, the stack output still names the original id, and the original health check is still readable.

Model evidence (com-amazonaws-route53-awsdnsv20130401.json): HealthCheckConfig.Type (required, enum HealthCheckType incl. HTTPS and HTTPS_STR_MATCH) — "You can't change the value of Type after you create a health check."; HealthCheckConfig.MeasureLatency (boolean) — "You can't change the value of MeasureLatency after you create a health check."; HealthCheckConfig.SearchString (length 0-255) applies when Type is HTTP_STR_MATCH or HTTPS_STR_MATCH; NoSuchHealthCheck is a client error with httpError 404.

The endpoint host, the stack name, the health-check uuids and the per-run search string are values from the request/environment, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), checks cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check and cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check.
2. Publish an HTTPS endpoint (the checks use a Lambda function URL host) and CreateStack with a single AWS::Route53::HealthCheck whose HealthCheckConfig is {Type: HTTPS, FullyQualifiedDomainName: <host>, Port: 443, ResourcePath: '/', RequestInterval: 30, FailureThreshold: 3} (the MeasureLatency check adds MeasureLatency: false), with Outputs.ProbeId = {"Ref": "Probe"}. Poll DescribeStacks to CREATE_COMPLETE and note the ProbeId.
3. UpdateStack with the same template but one create-only member changed: MeasureLatency: true (first check), or Type: HTTPS_STR_MATCH plus SearchString: 'up' (second check).
4. Poll DescribeStacks: the stack settles at UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE. Read the stack's resource status reason to see the provider's failure reason for the Probe resource.
5. Expected after a fix: UPDATE_COMPLETE, a new uuid-shaped ProbeId different from the old one, GetHealthCheck(new id) reflecting the changed create-only member with every other member unchanged, and GetHealthCheck(old id) refused with 'NoSuchHealthCheck' / 'A health check with id <id> does not exist.'
