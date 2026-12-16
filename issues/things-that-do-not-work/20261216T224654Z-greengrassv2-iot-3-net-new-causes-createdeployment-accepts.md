Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: greengrassv2__iot.colon-thing-name-core-device-deployment-rejected greengrassv2__iot.create-deployment-colon-thing-group-target-rejected greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected greengrassv2__iot.deployment-to-colon-named-thing-group-rejected greengrassv2__iot.subdeployment-thing-target-rejected greengrassv2__iot.subdeployment-to-thing-target-rejected greengrassv2__iot.csr-certificate-left-inactive-refused-by-greengrass-data-plane-until-activated greengrassv2__iot.csr-certificate-set-active-authenticates-core-device-component-resolution greengrassv2__iot.discover-thing-policy-variable-resource-forbidden greengrassv2__iot.discover-without-greengrass-discover-permission-forbidden greengrassv2__iot.fleet-provisioned-device-inherits-thing-group-deployment greengrassv2__iot.fleet-provisioning-into-missing-thing-group-rejected
Issue-Key: greengrassv2__iot.colon-thing-name-core-device-deployment-rejected|_refused#12|AssertionError|raise AssertionError(f"expected a refusal, got a success with keys {sorted(answer)!r}")
Issue-Key: greengrassv2__iot.create-deployment-colon-thing-group-target-rejected|_refused#9|AssertionError|raise AssertionError(f"the deployment was expected to be refused but was created: {result!r}")
Issue-Key: greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected the request to be refused, it returned {result!r}")
Issue-Key: greengrassv2__iot.deployment-to-colon-named-thing-group-rejected|_refusal#27|AssertionError|raise AssertionError(f"expected the request to be refused, it returned {result!r}")
Issue-Key: greengrassv2__iot.subdeployment-thing-target-rejected|_error_of#18|AssertionError|raise AssertionError(f"the subdeployment was accepted: deploymentId present={'deploymentId' in resp}")
Issue-Key: greengrassv2__iot.subdeployment-to-thing-target-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {sorted(accepted)!r}")
Issue-Key: greengrassv2__iot.csr-certificate-left-inactive-refused-by-greengrass-data-plane-until-activated|run#26|AssertionError|assert control.status_code == 200, (
Issue-Key: greengrassv2__iot.csr-certificate-set-active-authenticates-core-device-component-resolution|run#39|AssertionError|assert resp.status_code == 200, (
Issue-Key: greengrassv2__iot.discover-thing-policy-variable-resource-forbidden|run#22|AssertionError|assert allowed == (404, "ResourceNotFoundException:", {"errorMessage": _NOT_FOUND}), (
Issue-Key: greengrassv2__iot.discover-without-greengrass-discover-permission-forbidden|run#19|AssertionError|assert (status, kind) == (403, "ForbiddenException:"), (
Issue-Key: greengrassv2__iot.fleet-provisioned-device-inherits-thing-group-deployment|run#58|AssertionError|assert groups == [group], f"the template should place the thing in the deployment's group, got {groups!r}"
Issue-Key: greengrassv2__iot.fleet-provisioning-into-missing-thing-group-rejected|run#49|AssertionError|assert outcome == "rejected", f"RegisterThing into a missing thing group was accepted: {refused!r}"
Issue-Finder-Service: com.amazonaws.greengrassv2#GreengrassV2
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2 com.amazonaws.iot#AWSIotService
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# greengrassv2__iot: 3 net-new causes — CreateDeployment accepts colon-bearing thing and thing-group targets and a thing-targeted subdeployment instead of refusing them, and the greengrass data plane (ResolveComponentCandidates, Discover) answers 404 UnknownService at the published IoT data endpoint

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Four net-new root causes under the report heading `### greengrassv2__iot`, split from this service's other bundle to keep each bundle within the ten-cause limit. None of these checks is marked ALREADY FILED or OWNED.

Cause 1 of 4: CreateDeployment accepts a targetArn whose thing or thing-group name contains a colon, creating the deployment, instead of refusing it with ValidationException.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment models ValidationException (client error, HTTP 400). IoT itself accepts a colon in a thing name and in a thing-group name (CreateThing/CreateThingGroup succeed and DescribeThing/DescribeThingGroup read the ARN back), but Greengrass refuses such a resource as a deployment target: HTTP 400 ValidationException whose Message OPENS with the fixed text "targetArn is invalid: ", contains the fixed restriction wording "we currently do not support `:` in the Greengrass core device name or the Iot thing group name", and CLOSES with the targetArn taken from the request (the message ends "...thing group name<targetArn>"). No deployment is recorded for the colon-named target, and a colon-free thing or group deployed immediately afterwards is accepted.
Emulator: the colon target is accepted. Observed, verbatim: `AssertionError: expected the request to be refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': '...', 'iotJobId': '...', 'iotJobArn': 'arn:aws:iot:...:job/...'}` and `AssertionError: expected a refusal, got a success with keys ['deploymentId', 'iotJobArn', 'iotJobId']` — HTTP 201 with a created deployment where AWS gives HTTP 400 ValidationException with the message above. The ids and the account/region are per-run values; the divergence is the 201 and the missing error code and message.
Why: a client provisioning core devices from an existing IoT thing inventory gets no signal that a colon-bearing name is unusable — it sees a successful deployment that can never be delivered, instead of the 400 that tells it to rename the thing or group. The emulator also leaves a stray deployment on a target AWS would have left clean.
Fix: the greengrassv2 CreateDeployment handler's input validation — reject a targetArn whose thing or thinggroup name contains ':' with the modeled ValidationException (400) and the message described above, before any deployment or job state is created.
Note: the open issue 20261216T214549Z-greengrassv2-iot-iot-data-a-deployment-to-a.md reports the same restriction as its Cause 2, but it is scoped to the heading `### greengrassv2__iot__iot-data` and owns only that heading's checks; the four checks here are listed under `### greengrassv2__iot` and are marked neither ALREADY FILED nor OWNED.
Traces: greengrassv2__iot.colon-thing-name-core-device-deployment-rejected, greengrassv2__iot.create-deployment-colon-thing-group-target-rejected, greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected, greengrassv2__iot.deployment-to-colon-named-thing-group-rejected.

Cause 2 of 4: a SUBDEPLOYMENT (parentTargetArn set) whose targetArn names a THING is accepted instead of refused.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment accepts an optional parentTargetArn (ThingGroupARN), and models ValidationException (client error, HTTP 400). A subdeployment must itself target a thing GROUP: a subdeployment whose targetArn is a thing ARN is refused with HTTP 400 ValidationException whose Message is exactly "Invalid Input: Subdeployment target must be a thing group." (entirely fixed text, no variable part). The refusal leaves no deployment on the thing, while a subdeployment that targets a subgroup of the parent is accepted and is listed under ListDeployments(parentTargetArn=<parent>).
Emulator: the thing-targeted subdeployment is accepted. Observed, verbatim: `AssertionError: the subdeployment was accepted: deploymentId present=True` and `AssertionError: the call was expected to be refused but returned ['deploymentId', 'iotJobArn', 'iotJobId']` — HTTP 201 with a deployment where AWS gives 400 ValidationException with that message.
Why: a client building a parent/child fleet hierarchy relies on this refusal to catch a mis-scoped target (a device ARN where a sub-group ARN belongs). Accepted, the mistake produces a deployment recorded against the thing and silently absent from the parent's subdeployment listing, so the hierarchy the client believes it built does not exist.
Fix: the greengrassv2 CreateDeployment handler's input validation — when parentTargetArn is present, require the targetArn to name a thinggroup and otherwise answer the modeled ValidationException (400) with Message "Invalid Input: Subdeployment target must be a thing group.", recording nothing.
Traces: greengrassv2__iot.subdeployment-thing-target-rejected, greengrassv2__iot.subdeployment-to-thing-target-rejected.

Cause 3 of 4: the greengrass data plane at the published IoT data endpoint is not routed — both the core-device component resolution and the Greengrass discovery API answer HTTP 404 UnknownService.
AWS: Smithy com.amazonaws.greengrassv2#ResolveComponentCandidates is called by a core device over mutual TLS at the account's iot:Data endpoint; with an ACTIVE device certificate whose policy grants the action it answers HTTP 200 with resolvedComponentVersions, and while the certificate is INACTIVE the same request is refused rather than resolved. The Greengrass discovery API (GET /greengrass/discover/thing/{thingName} on the same address) is governed by the greengrass:Discover action: with no such grant it answers HTTP 403 ForbiddenException, and under a wildcard/policy-variable grant that does not resolve to the connecting thing it answers HTTP 404 ResourceNotFoundException with the discovery not-found body (errorMessage only). Those codes — 200, 403 ForbiddenException, 404 ResourceNotFoundException — are the authorization verdicts a device depends on.
Emulator: every request on that address is answered by the generic router. Observed, verbatim: `AssertionError: resolution with the active certificate answered 404: '{"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"}'`, `AssertionError: the active twin certificate answered 404: '{...same body...}'`, `AssertionError: discovery without greengrass:Discover answered (404, 'UnknownService')` and `AssertionError: discovery under the wildcard grant answered (404, 'UnknownService', {'__type': 'UnknownService', 'message': 'could not resolve a target service from the request ...'})` — a router-level 404 UnknownService where AWS answers 200 / 403 ForbiddenException / 404 ResourceNotFoundException.
Why: this is how a Greengrass core device bootstraps — it discovers its connectivity information and resolves the component versions it must download. Unroutable, no device can come up; worse, the router's 404 is indistinguishable from a genuine ResourceNotFoundException, so a client cannot tell "not authorized", "not found" and "this service is not served here" apart, and every certificate-status and policy-authorization verdict on this plane passes or fails vacuously.
Fix: the request router's service resolution for certificate-authenticated requests on the published data endpoint, plus the greengrassv2 data-plane handlers behind it (ResolveComponentCandidates and GET /greengrass/discover/thing/{thingName}) — dispatch an mTLS request carrying no SigV4 credential scope and no X-Amz-Target to greengrassv2 instead of refusing it as an unknown service, and have those handlers evaluate certificate status and the IoT policy to produce 200 / 403 ForbiddenException / 404 ResourceNotFoundException.
Note: the open issue 20261127T092749Z-greengrassv2-data-plane-resolvecomponentcandidates-is-unroutable-a-core.md reports the same 404 for ResolveComponentCandidates but owns only three checks under the `### greengrassv2` heading; these four are under `### greengrassv2__iot` and are unowned, and two of them are the Discover API rather than ResolveComponentCandidates.
Traces: greengrassv2__iot.csr-certificate-left-inactive-refused-by-greengrass-data-plane-until-activated, greengrassv2__iot.csr-certificate-set-active-authenticates-core-device-component-resolution, greengrassv2__iot.discover-thing-policy-variable-resource-forbidden, greengrassv2__iot.discover-without-greengrass-discover-permission-forbidden.

Cause 4 of 4: fleet provisioning ignores the provisioning template's thing-group placement — RegisterThing neither adds the thing to the named group nor refuses a group that does not exist.
AWS: recorded behavior of the IoT fleet-provisioning RegisterThing workflow (over MQTT on $aws/provisioning-templates/<template>/provision/json). A template whose AWS::IoT::Thing resource names ThingGroups places the registered thing in that group, so iot ListThingGroupsForThing(<thing>) returns exactly that group — and because the group is the target of a Greengrass deployment, the newly provisioned device inherits that deployment as a QUEUED job execution. When the named group does NOT exist the registration is REJECTED: the reply on the template's rejected topic carries statusCode 400, errorCode "ProvisioningFailed" and an errorMessage of the form "Register thing workflow execution terminates due to: ThingGroup <account>:<groupName> not found. (Service: AWSIot; Status Code: 400; Error Code: ResourceRegistrationFailureException; Request ID: <id>; Proxy: null)" — the fixed text is "Register thing workflow execution terminates due to: ThingGroup ", " not found. (Service: AWSIot; Status Code: 400; Error Code: ResourceRegistrationFailureException; Request ID: ", "; Proxy: null)", with the account and group name from the request and the request id a per-run value — and no thing is created (DescribeThing answers ResourceNotFoundException "Thing <account>:<thing> not found.").
Emulator: the thing-group clause of the template is a no-op in both directions. Observed, verbatim: `AssertionError: the template should place the thing in the deployment's group, got []` (the provisioned thing is in no group, so it inherits no deployment) and `AssertionError: RegisterThing into a missing thing group was accepted: {'thingName': 'sim2real-xsvc-fp-core-d762351becc3', 'deviceConfiguration': {}}` (an accepted reply where AWS rejects). The generated thing and group names are per-run values; the requirements are the group MEMBERSHIP after a successful registration and the REJECTION when the group is absent.
Why: fleet provisioning into a thing group is the standard way a new Greengrass core device inherits its fleet's deployment. With the placement dropped, a device provisions successfully and then sits with no deployment and no group, and because a missing group is accepted rather than rejected, a typo in a template is never surfaced — the fleet silently grows devices that belong to nothing.
Fix: the iot RegisterThing / provisioning-template handler — apply the template's AWS::IoT::Thing ThingGroups placement to the registered thing (so group membership and the group's Greengrass deployment are inherited), and reject the registration on the rejected topic with statusCode 400 / errorCode ProvisioningFailed and the message above when a named group does not exist, creating no thing.
Traces: greengrassv2__iot.fleet-provisioned-device-inherits-thing-group-deployment, greengrassv2__iot.fleet-provisioning-into-missing-thing-group-rejected.

## Evidence
Suite: 79/132 passed (59.8%). Per-service: greengrassv2__iot 3/34 (9%), 31 failed.

Cause 1:
[mismatch] greengrassv2__iot.colon-thing-name-core-device-deployment-rejected
  AssertionError: expected a refusal, got a success with keys ['deploymentId', 'iotJobArn', 'iotJobId']
[mismatch] greengrassv2__iot.create-deployment-colon-thing-group-target-rejected
  AssertionError: the deployment was expected to be refused but was created: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': 'cee7fd0b-...', 'iotJobId': 'a110ddcd-...', 'iotJobArn': 'arn:aws:iot:us-west-2:000000000000:job/a110ddcd-...'}
[mismatch] greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected
  AssertionError: expected the request to be refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': 'fffd4283-...', 'iotJobId': 'ab2df09f-...', 'iotJobArn': 'arn:aws:iot:us-west-2:000000000000:job/ab2df09f-...'}
[mismatch] greengrassv2__iot.deployment-to-colon-named-thing-group-rejected
  AssertionError: expected the request to be refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': 'abf5c366-...', 'iotJobId': 'e457e645-...', 'iotJobArn': 'arn:aws:iot:us-west-2:000000000000:job/e457e645-...'}
  Expected (all four): HTTP 400 ValidationException whose Message starts "targetArn is invalid: ", contains "we currently do not support `:` in the Greengrass core device name or the Iot thing group name" and ends with the request's targetArn; no deployment recorded for the colon-named target; a colon-free target deployed next is accepted.
  Actual: HTTP 201 with a created deployment. Ids/account/region are per-run values.

Cause 2:
[mismatch] greengrassv2__iot.subdeployment-thing-target-rejected
  AssertionError: the subdeployment was accepted: deploymentId present=True
[mismatch] greengrassv2__iot.subdeployment-to-thing-target-rejected
  AssertionError: the call was expected to be refused but returned ['deploymentId', 'iotJobArn', 'iotJobId']
  Expected: HTTP 400 ValidationException, Message == "Invalid Input: Subdeployment target must be a thing group."; ListDeployments(targetArn=<thingArn>) left empty; a subgroup-targeted subdeployment accepted and listed under ListDeployments(parentTargetArn=<parent>).
  Actual: HTTP 201 with a deployment on the thing.

Cause 3:
[mismatch] greengrassv2__iot.csr-certificate-set-active-authenticates-core-device-component-resolution
  AssertionError: resolution with the active certificate answered 404: '{"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"}'
[mismatch] greengrassv2__iot.csr-certificate-left-inactive-refused-by-greengrass-data-plane-until-activated
  AssertionError: the active twin certificate answered 404: '{"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"}'
[mismatch] greengrassv2__iot.discover-without-greengrass-discover-permission-forbidden
  AssertionError: discovery without greengrass:Discover answered (404, 'UnknownService')
  Expected: (403, 'ForbiddenException:')
[mismatch] greengrassv2__iot.discover-thing-policy-variable-resource-forbidden
  AssertionError: discovery under the wildcard grant answered (404, 'UnknownService', {'__type': 'UnknownService', 'message': 'could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)'})
  Expected: (404, 'ResourceNotFoundException:', {'errorMessage': <the discovery not-found message>})
  Actual in all four: the router's 404 UnknownService body.

Cause 4:
[mismatch] greengrassv2__iot.fleet-provisioned-device-inherits-thing-group-deployment
  AssertionError: the template should place the thing in the deployment's group, got []
  Expected: ListThingGroupsForThing(<provisioned thing>) == [<the deployment's group>], and the device then holds a QUEUED execution of that group deployment's IoT job.
[mismatch] greengrassv2__iot.fleet-provisioning-into-missing-thing-group-rejected
  AssertionError: RegisterThing into a missing thing group was accepted: {'thingName': 'sim2real-xsvc-fp-core-d762351becc3', 'deviceConfiguration': {}}
  Expected: the rejected reply (statusCode 400, errorCode 'ProvisioningFailed', errorMessage "Register thing workflow execution terminates due to: ThingGroup <account>:<group> not found. (Service: AWSIot; Status Code: 400; Error Code: ResourceRegistrationFailureException; Request ID: <id>; Proxy: null)") and no thing created (DescribeThing -> ResourceNotFoundException "Thing <account>:<thing> not found.").
  Actual: an accepted reply naming the thing. The thing/group names and the request id are per-run values.

## Steps to Reproduce
Cause 1:
1. iot CreateThing with a name containing ':' (and separately CreateThingGroup with a ':' in its name); confirm DescribeThing/DescribeThingGroup read the ARN back.
2. greengrassv2 CreateDeployment(targetArn=<that ARN>, deploymentName=<name>): observe HTTP 201 with deploymentId/iotJobId instead of HTTP 400 ValidationException "targetArn is invalid: ... we currently do not support `:` in the Greengrass core device name or the Iot thing group name<targetArn>".
3. Confirm no deployment is recorded for the colon target and that a colon-free target is accepted.
4. Re-replay greengrassv2__iot.colon-thing-name-core-device-deployment-rejected, greengrassv2__iot.create-deployment-colon-thing-group-target-rejected, greengrassv2__iot.deployment-to-colon-named-core-device-thing-rejected, greengrassv2__iot.deployment-to-colon-named-thing-group-rejected.

Cause 2:
1. iot CreateThingGroup(<parent>), CreateThingGroup(<subset>), CreateThing(<device>); greengrassv2 CreateDeployment(targetArn=<parentArn>) as the parent deployment.
2. CreateDeployment(targetArn=<deviceArn>, parentTargetArn=<parentArn>, deploymentName=<name>): observe HTTP 201 instead of HTTP 400 ValidationException "Invalid Input: Subdeployment target must be a thing group.".
3. Confirm ListDeployments(targetArn=<deviceArn>) is empty after a correct refusal, and that CreateDeployment(targetArn=<subsetArn>, parentTargetArn=<parentArn>) is accepted and listed under ListDeployments(parentTargetArn=<parentArn>).
4. Re-replay greengrassv2__iot.subdeployment-thing-target-rejected and greengrassv2__iot.subdeployment-to-thing-target-rejected.

Cause 3:
1. iot DescribeEndpoint(endpointType='iot:Data-ATS'); CreateThing, create a certificate from a CSR, attach a policy granting greengrass:ResolveComponentCandidates (and separately one granting / withholding greengrass:Discover), attach the certificate to the thing.
2. With the certificate ACTIVE, POST the ResolveComponentCandidates body to that address over mutual TLS: observe HTTP 404 {"__type":"UnknownService",...} instead of HTTP 200 with resolvedComponentVersions.
3. GET /greengrass/discover/thing/<thingName> on the same address over mutual TLS with no greengrass:Discover grant: observe 404 UnknownService instead of 403 ForbiddenException; with a wildcard/policy-variable grant that does not resolve to the connecting thing: observe 404 UnknownService instead of 404 ResourceNotFoundException with the discovery errorMessage body.
4. Re-replay greengrassv2__iot.csr-certificate-left-inactive-refused-by-greengrass-data-plane-until-activated, greengrassv2__iot.csr-certificate-set-active-authenticates-core-device-component-resolution, greengrassv2__iot.discover-thing-policy-variable-resource-forbidden, greengrassv2__iot.discover-without-greengrass-discover-permission-forbidden.

Cause 4:
1. iot CreateThingGroup(<group>); greengrassv2 CreateDeployment(targetArn=<groupArn>).
2. Create a provisioning template whose AWS::IoT::Thing resource names ThingGroups: [<group>]; connect a claim certificate over MQTT, CreateKeysAndCertificate via $aws/certificates/create/json, then publish to $aws/provisioning-templates/<template>/provision/json with parameters ThingName/ThingGroupName.
3. Observe the accepted reply but ListThingGroupsForThing(<thing>) == [] (no placement) and no QUEUED execution of the group deployment's job for the new device.
4. Repeat with a ThingGroupName that does not exist: observe an ACCEPTED reply instead of the rejected reply (statusCode 400, errorCode 'ProvisioningFailed', the "Register thing workflow execution terminates due to: ThingGroup <account>:<group> not found. ..." message) and no thing left behind.
5. Re-replay greengrassv2__iot.fleet-provisioned-device-inherits-thing-group-deployment and greengrassv2__iot.fleet-provisioning-into-missing-thing-group-rejected.
