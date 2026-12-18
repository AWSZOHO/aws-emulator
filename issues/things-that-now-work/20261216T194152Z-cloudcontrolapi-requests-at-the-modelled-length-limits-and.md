Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-desired-state-over-modelled-length-accepted
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-desired-state-over-modelled-length-accepted cloudcontrol-list-resources-resource-model-length-bounds update-resource-patch-ops-on-absent-paths
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|CreateResource|2xx->4xx|$.ProgressEvent
Issue-Key: cloudcontrolapi|CreateResource|2xx->4xx|status
Issue-Key: cloudcontrolapi|GetResource|2xx->4xx|$.ResourceDescription
Issue-Key: cloudcontrolapi|GetResource|2xx->4xx|$.TypeName
Issue-Key: cloudcontrolapi|GetResource|2xx->4xx|status
Issue-Key: cloudcontrolapi|GetResourceRequestStatus|2xx->2xx|$.ProgressEvent.OperationStatus
Issue-Key: cloudcontrolapi|ListResources|2xx->4xx|$.ResourceDescriptions
Issue-Key: cloudcontrolapi|ListResources|2xx->4xx|$.TypeName
Issue-Key: cloudcontrolapi|ListResources|2xx->4xx|status
Issue-Key: cloudcontrolapi|UpdateResource|2xx->4xx|$.ProgressEvent
Issue-Key: cloudcontrolapi|UpdateResource|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# cloudcontrolapi: requests at the modelled length limits and patches on absent paths are rejected with HTTP 400 that AWS accepts

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
FIVE net-new root causes in cloudcontrolapi where the emulator REFUSES with HTTP 400 (or drives a request to FAILED) a call that AWS accepts with HTTP 200. Causes 2 and 3 are the downstream consequences of Cause 1 inside the same fixture, but each is its own replay cluster and must be closed and re-replayed separately. A fixer must close all five. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

Cause 1 of 5: CreateResource rejects a DesiredState at/over the modelled length that AWS accepts.
AWS: Smithy CreateResourceInput.DesiredState targets Properties with @length(min:1,max:262144) and @pattern(^[\s\S]*$). The recorded response for this request is HTTP 200 carrying ProgressEvent with Operation="CREATE", OperationStatus="IN_PROGRESS", the Identifier taken from the desired state, TypeName="AWS::Logs::LogGroup", and a generated EventTime/RequestToken. In other words AWS does NOT reject the payload at this size — the only properties that matter are the ones the type schema recognises; padding the document does not make the request invalid.
Emulator: HTTP 400 and no ProgressEvent member at all.
Why: a legitimate create is refused, so the resource is never provisioned and every later step of the caller's workflow operates against a resource that does not exist. Because the refusal is synchronous, the caller cannot even poll a request to learn what happened.
Fix: the CreateResource input validation / DesiredState length check must use the modelled bound (max 262144) and must not impose a tighter limit of its own.
Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#task#1.

Cause 2 of 5: GetResource cannot read back the resource the rejected create should have produced.
AWS: after the create of Cause 1, GetResource(TypeName="AWS::Logs::LogGroup", Identifier=<the created log group>) answers HTTP 200 with TypeName echoed and ResourceDescription = {Identifier, Properties}, Properties being the full rendered resource model.
Emulator: HTTP 400 with $.ResourceDescription and $.TypeName absent.
Why: the read path reports a client error for a resource whose creation the emulator itself refused — the caller gets a 400 instead of either the resource or a clean not-found, so it cannot distinguish "bad request" from "never created".
Fix: follows from Cause 1 (the resource must exist); verify GetResource answers 200 once the create is accepted, and that it never answers 400 for a well-formed read.
Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#task#3.

Cause 3 of 5: the teardown DeleteResource request terminates FAILED instead of succeeding.
AWS: GetResourceRequestStatus for the teardown delete polls to a terminal OperationStatus of SUCCESS (the fixture's poll declares FAILED a fail_on state); a delete of a resource the account owns is not a failing request.
Emulator: ProgressEvent.OperationStatus reaches 'FAILED' after 3 polls.
Why: cleanup is reported as failed, so a caller retries or leaks the resource; a FAILED terminal state is also the signal callers use to alarm, so this manufactures false failures.
Fix: follows from Cause 1 (the target was never created), but the delete path must also not terminate FAILED for a target the service itself refused to create — verify after Cause 1 is fixed.
Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#teardown#6.

Cause 4 of 5: ListResources rejects a ResourceModel filter at the modelled length that AWS accepts.
AWS: Smithy ListResourcesInput.ResourceModel targets Properties with @length(min:1,max:262144) and @pattern(^[\s\S]*$). The recorded response is HTTP 200 with TypeName="AWS::Logs::LogStream" and ResourceDescriptions listing the matching resources (each {Identifier, Properties}, the identifier being the composite "<logGroupName>|<logStreamName>" form for AWS::Logs::LogStream).
Emulator: HTTP 400 with $.ResourceDescriptions and $.TypeName absent.
Why: the documented way to list child resources — supplying the parent in ResourceModel — fails for any model document near the modelled bound, so the caller cannot enumerate those resources at all.
Fix: ListResources' input validation must use the modelled ResourceModel bound (max 262144) rather than a tighter internal limit.
Traces: cloudcontrol-list-resources-resource-model-length-bounds#task#5.

Cause 5 of 5: UpdateResource rejects a patch document whose operations target paths absent from the stored model.
AWS: Smithy UpdateResourceInput.PatchDocument is @required with @length(min:1,max:262144). The patch is applied to the resource's CURRENT model as the handler materialises it — including properties the owning service defaults and never echoed back at create time — so an op on a path the create's DesiredState did not mention is valid. The recorded response is HTTP 200 with ProgressEvent {Operation="UPDATE", OperationStatus="IN_PROGRESS", Identifier, TypeName="AWS::Logs::LogGroup", ResourceModel carrying the patched model, plus generated EventTime/RequestToken}.
Emulator: HTTP 400 with no ProgressEvent.
Why: changing one property of an existing resource — the primary use of UpdateResource — is impossible unless the caller happens to know which properties are physically present in the emulator's stored document; AWS imposes no such requirement.
Fix: the UpdateResource handler must materialise the complete current resource model (service defaults and read-only properties included) before applying the JSON Patch, instead of patching the stored DesiredState.
Traces: update-resource-patch-ops-on-absent-paths#task#5.

Related open issues that do NOT cover these causes: 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are is a behavioral issue whose Cause 9 describes patching the stored DesiredState rather than the full model, but it is grounded in different (behavioral) check ids and carries no replay key for the wire steps above, so Cause 5 here is not exercised by it; 20261209T122229Z-cloudcontrolapi-the-resource-model-is-rendered-incompletely-updateresource concerns the CONTENT of ProgressEvent.ResourceModel/GetResource Properties on successful calls, not these 400 refusals.

## Evidence
Replayed against the emulator (trace set simparity-wire-aws-v1); all five clusters are verdict=mismatch. Identifiers, request tokens and event times below are per-run fill-ins.

Cause 1 — CreateResource, cloudcontrol-create-desired-state-over-modelled-length-accepted#task#1: status expected 200, got 400; $.ProgressEvent missing — expected {'EventTime': <generated>, 'Identifier': 'sim2real-probe-ccds-be3b0b4c', 'Operation': 'CREATE', 'OperationStatus': 'IN_PROGRESS', 'RequestToken': <generated>, 'TypeName': 'AWS::Logs::LogGroup'}, got None.

Cause 2 — GetResource, cloudcontrol-create-desired-state-over-modelled-length-accepted#task#3: status expected 200, got 400; $.ResourceDescription missing (expected {'Identifier': 'sim2real-probe-ccds-be3b0b4c', 'Properties': '{"FieldIndexPolicies":[],"BearerTokenAuthenticationEnabled":false,"LogGroupClass":"STANDARD","LogGroupName":…,"Arn":…,"LogGroupArn":…,"DeletionProtectionEnabled":false,"DataProtectionPolicy":{}}'}); $.TypeName missing (expected 'AWS::Logs::LogGroup').

Cause 3 — GetResourceRequestStatus, cloudcontrol-create-desired-state-over-modelled-length-accepted#teardown#6: status 200/200; $.ProgressEvent.OperationStatus = poll: 'FAILED' is in fail_on after 3 attempt(s) (expected a non-FAILED terminal state, got 'FAILED').

Cause 4 — ListResources, cloudcontrol-list-resources-resource-model-length-bounds#task#5: status expected 200, got 400; $.ResourceDescriptions missing (expected [{'Identifier': 'sim2real-probe-cc-9a15cda8|sim2real-probe-ccs-15ee5b3c', 'Properties': '{"LogStreamName":…,"LogGroupName":…}'}]); $.TypeName missing (expected 'AWS::Logs::LogStream').

Cause 5 — UpdateResource, update-resource-patch-ops-on-absent-paths#task#5: status expected 200, got 400; $.ProgressEvent missing — expected {'EventTime': <generated>, 'Identifier': 'sim2real-probe-ccabs-7f2ad21a', 'Operation': 'UPDATE', 'OperationStatus': 'IN_PROGRESS', 'RequestToken': <generated>, 'ResourceModel': '{"FieldIndexPolicies":[],"RetentionInDays":14,"BearerTokenAuthenticationEnabled":false,"LogGroupClass":"STANDARD","LogGroupName":…,"DeletionProtectionEnabled":false,"DataProtectionPolicy":{}}', 'TypeName': 'AWS::Logs::LogGroup'}, got None.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>).

Cause 1: cc.create_resource(TypeName="AWS::Logs::LogGroup", DesiredState=<a JSON document whose length approaches the modelled DesiredState maximum of 262144 bytes, carrying a valid LogGroupName>) → must be HTTP 200 with ProgressEvent Operation=CREATE / OperationStatus=IN_PROGRESS; observed HTTP 400.
Cause 2: with that create accepted, cc.get_resource(TypeName="AWS::Logs::LogGroup", Identifier=<the log group name>) → must be HTTP 200 with TypeName and ResourceDescription{Identifier,Properties}; observed HTTP 400.
Cause 3: cc.delete_resource on the same resource, then poll cc.get_resource_request_status(RequestToken=…) → must reach a terminal OperationStatus of SUCCESS, never FAILED.
Cause 4: create an AWS::Logs::LogGroup and an AWS::Logs::LogStream in it, then cc.list_resources(TypeName="AWS::Logs::LogStream", ResourceModel=<a JSON model naming the parent LogGroupName, sized near the modelled 262144 maximum>) → must be HTTP 200 with ResourceDescriptions; observed HTTP 400.
Cause 5: create an AWS::Logs::LogGroup whose DesiredState mentions only LogGroupName, then cc.update_resource(TypeName="AWS::Logs::LogGroup", Identifier=<name>, PatchDocument=<ops targeting paths the create did not mention, e.g. /RetentionInDays>) → must be HTTP 200 with ProgressEvent Operation=UPDATE and the patched ResourceModel; observed HTTP 400.
