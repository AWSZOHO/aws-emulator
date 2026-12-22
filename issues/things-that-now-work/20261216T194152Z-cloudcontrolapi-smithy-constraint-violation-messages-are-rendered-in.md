Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-client-token-empty
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-client-token-empty cloudcontrol-create-resource-type-name-and-version-length-edges cloudcontrol-create-role-arn-length-bounds cloudcontrol-create-type-name-below-minimum-length cloudcontrol-cancel-request-token-length-bounds cloudcontrol-get-resource-length-edges cloudcontrol-list-resources-length-edges cloudcontrol-list-resources-next-token-length-bounds cloudcontrol-update-resource-type-name-version-length-edge update-resource-patch-ops-on-absent-paths cloudcontrol-delete-identifier-length-bounds cloudcontrol-delete-resource-type-name-and-version-length-edges cloudcontrol-list-requests-next-token-length-bounds
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|CreateResource|4xx->4xx|$.message
Issue-Key: cloudcontrolapi|CancelResourceRequest|4xx->4xx|$.message
Issue-Key: cloudcontrolapi|GetResource|4xx->4xx|$.message
Issue-Key: cloudcontrolapi|ListResources|4xx->4xx|$.message
Issue-Key: cloudcontrolapi|UpdateResource|4xx->4xx|$.message
Issue-Key: cloudcontrolapi|DeleteResource|4xx->4xx|$.message
Issue-Key: cloudcontrolapi|ListResourceRequests|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# cloudcontrolapi: Smithy constraint-violation messages are rendered in the wrong order and long rejected values are truncated

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
SEVEN net-new root causes in the Cloud Control API (cloudcontrolapi) input-validation layer. In every one of them the emulator correctly REFUSES the request with HTTP 400 and the correct error type, but renders the `message` body differently from AWS, so a client that reads or matches the message gets the wrong text. Causes 1-5 are one shared defect in the order the constraint violations are emitted; causes 6-7 are one shared defect in how the rejected value is echoed. A fixer must close all seven. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

AWS renders a Smithy constraint failure as a fixed template: "<N> validation error(s) detected: " followed by one clause per violation joined with "; ", each clause being "Value '<rejected value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" or "... Member must have length greater than or equal to <min>" / "... Member must have length less than or equal to <max>". The fixed text is the requirement; <N>, <rejected value>, <memberName>, <pattern> and <min>/<max> are filled from the request and the model. When one member violates BOTH its @pattern and its @length, AWS emits the PATTERN clause FIRST and the LENGTH clause SECOND. The recorded responses show this ordering uniformly across five different operations and three different members, so it is the service's rule and not a per-recording accident.

Cause 1 of 7: CreateResource — ClientToken violating both constraints lists length before pattern.
AWS: Smithy CreateResourceInput.ClientToken targets ClientToken with @length(min:1,max:128) and @pattern(^[-A-Za-z0-9+/=]+$). An empty ClientToken violates both, and the recorded 400 body is "2 validation errors detected: Value '' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [-A-Za-z0-9+/=]+; Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1". Note the member is reported in lowerCamel wire form ('clientToken') and the pattern is rendered WITHOUT the ^...$ anchors.
Emulator: same status and same two clauses, but swapped — the length clause is emitted first and the pattern clause second.
Why: clients and SDK test suites that assert on, log or parse the first reported violation see a different diagnosis than AWS gives for the same request; the caller is told which constraint failed in the wrong priority order.
Fix: the shared constraint-violation collector used by the cloudcontrolapi input validators must order a member's violations pattern-before-length before joining them.
Traces: cloudcontrol-create-client-token-empty#task#1 (also cloudcontrol-create-resource-type-name-and-version-length-edges#task#1, cloudcontrol-create-role-arn-length-bounds#task#1, cloudcontrol-create-role-arn-length-bounds#task#2, cloudcontrol-create-type-name-below-minimum-length#task#1).

Cause 2 of 7: CancelResourceRequest — RequestToken violating both constraints lists length before pattern.
AWS: Smithy CancelResourceRequestInput.RequestToken is @required, @length(min:1,max:128), @pattern(^[-A-Za-z0-9+/=]+$). The recorded 400 body for an empty token is "2 validation errors detected: Value '' at 'requestToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [-A-Za-z0-9+/=]+; Value '' at 'requestToken' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: the two clauses are emitted in the opposite order (length first).
Why: same as Cause 1, on the request-cancellation path.
Fix: CancelResourceRequest's input validation must use the ordered collector.
Traces: cloudcontrol-cancel-request-token-length-bounds#task#4.

Cause 3 of 7: GetResource — TypeName violating both constraints lists length before pattern.
AWS: Smithy GetResourceInput.TypeName is @required, @length(min:10,max:196), @pattern(^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}$). A type name whose first segment exceeds 64 characters and whose total length exceeds 196 violates both; AWS emits "2 validation errors detected: Value '<typeName>' at 'typeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}; Value '<typeName>' at 'typeName' failed to satisfy constraint: Member must have length less than or equal to 196".
Emulator: length clause first, pattern clause second.
Why: same as Cause 1, on the read path.
Fix: GetResource's input validation must use the ordered collector.
Traces: cloudcontrol-get-resource-length-edges#task#1.

Cause 4 of 7: ListResources — TypeName violating both constraints lists length before pattern.
AWS: Smithy ListResourcesInput.TypeName carries the same @length/@pattern pair and the same pattern-first message.
Emulator: length clause first, pattern clause second.
Why: same as Cause 1, on the list path.
Fix: ListResources' input validation must use the ordered collector.
Traces: cloudcontrol-list-resources-length-edges#task#1 (also cloudcontrol-list-resources-next-token-length-bounds#task#4, #task#5).

Cause 5 of 7: UpdateResource — TypeName violating both constraints lists length before pattern.
AWS: Smithy UpdateResourceInput.TypeName, same constraint pair, same pattern-first message.
Emulator: length clause first, pattern clause second.
Why: same as Cause 1, on the update path.
Fix: UpdateResource's input validation must use the ordered collector.
Traces: cloudcontrol-update-resource-type-name-version-length-edge#task#1 (also update-resource-patch-ops-on-absent-paths#task#2, #task#3).

Cause 6 of 7: DeleteResource — the over-long Identifier is not echoed in full in the violation clause.
AWS: Smithy DeleteResourceInput.Identifier is @required, @length(min:1,max:1024), @pattern(^.+$). When the identifier exceeds 1024 characters AWS echoes the ENTIRE rejected value inside the clause: "1 validation error detected: Value '<the complete rejected identifier>' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 1024". There is no elision however long the value is.
Emulator: emits the same template but replaces the tail of the value with a byte-count placeholder, e.g. "Value 'sim2real-probe-ccdel-wwww...wwww... [1025 bytes]' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 1024".
Why: the echoed value is how a caller identifies WHICH of its inputs was rejected; substituting a summary means the message no longer round-trips the offending value, and any client comparing the reported value to the one it sent sees a mismatch.
Fix: the validation-message serializer must interpolate the rejected value verbatim with no length cap or placeholder.
Traces: cloudcontrol-delete-identifier-length-bounds#task#1 (also #task#2, #task#3, cloudcontrol-delete-resource-type-name-and-version-length-edges#task#3).

Cause 7 of 7: ListResourceRequests — the over-long NextToken violation message is not rendered as AWS renders it.
AWS: Smithy ListResourceRequestsInput.NextToken is @length(min:1,max:2048) with @pattern(^[-A-Za-z0-9+/=]+$). A token longer than 2048 characters yields exactly one violation and AWS echoes the whole rejected token: "1 validation error detected: Value '<the complete rejected nextToken>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2048".
Emulator: returns 400 but with a differently rendered message body for this step (the replay reports a value_mismatch on $.message against the full-value expectation); this is the same rendering defect class as Cause 6, where the emulator substitutes a '... [N bytes]' placeholder for the tail of the echoed value.
Why: same as Cause 6 — the pagination-token value a caller must correct is not reported back to it intact.
Fix: same serializer as Cause 6; verify ListResourceRequests' nextToken validation emits the full value.
Traces: cloudcontrol-list-requests-next-token-length-bounds#task#1 (also #task#2).

Related open issues that do NOT cover these causes: 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are concerns MISSING schema validation of DesiredState/PatchDocument, not the wording of constraint refusals the emulator already makes; 20261209T122229Z-cloudcontrolapi-the-resource-model-is-rendered-incompletely-updateresource concerns ResourceModel/Properties rendering on success paths.

## Evidence
Replayed against the emulator (trace set simparity-wire-aws-v1); all seven clusters are verdict=mismatch with expected_status 400 and actual_status 400 — only $.message diverges. Rejected values below are per-run fill-ins of the template, not requirements.

Cause 1 (CreateResource, cloudcontrol-create-client-token-empty#task#1, 5 steps in cluster):
  expected $.message = "2 validation errors detected: Value '' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [-A-Za-z0-9+/=]+; Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   $.message = "2 validation errors detected: Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [-A-Za-z0-9+/=]+"

Cause 2 (CancelResourceRequest, cloudcontrol-cancel-request-token-length-bounds#task#4): identical swap on member 'requestToken' with pattern [-A-Za-z0-9+/=]+ and "Member must have length greater than or equal to 1".

Cause 3 (GetResource, cloudcontrol-get-resource-length-edges#task#1): expected "...failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}; ... Member must have length less than or equal to 196"; actual emits the length clause first, pattern clause second.

Cause 4 (ListResources, cloudcontrol-list-resources-length-edges#task#1, 3 steps) and Cause 5 (UpdateResource, cloudcontrol-update-resource-type-name-version-length-edge#task#1, 3 steps): the same two typeName clauses in the same swapped order.

Cause 6 (DeleteResource, cloudcontrol-delete-identifier-length-bounds#task#1, 4 steps):
  expected $.message = "1 validation error detected: Value 'sim2real-probe-ccdel-wwww…<1045-character identifier echoed in full>…5c740083' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 1024"
  actual   $.message = "1 validation error detected: Value 'sim2real-probe-ccdel-wwww…wwww... [1025 bytes]' at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 1024"  ← the tail of the value is replaced by "... [1025 bytes]"

Cause 7 (ListResourceRequests, cloudcontrol-list-requests-next-token-length-bounds#task#1, 2 steps): expected $.message = "1 validation error detected: Value '<full over-2048-character nextToken>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2048"; the emulator's $.message for this step diverges from that full-value rendering.

## Steps to Reproduce
Boot the emulator and point a client at it: cc = boto3.client("cloudcontrol", endpoint_url=<emulator>).

Cause 1: cc.create_resource(TypeName="AWS::Logs::LogGroup", DesiredState='{"LogGroupName":"x"}', ClientToken="") → 400 ValidationException; read the message and check the clause order: AWS puts the regular-expression-pattern clause first, the length clause second.
Cause 2: cc.cancel_resource_request(RequestToken="") → same check on member 'requestToken'.
Cause 3: cc.get_resource(TypeName="A"*65+"::"+"B"*64+"::"+"C"*64, Identifier="anything") → same check on member 'typeName'.
Cause 4: cc.list_resources(TypeName=<that same over-long type name>) → same check.
Cause 5: cc.update_resource(TypeName=("Edge"*16)+"::"+("Edge"*16)+"::"+("Edge"*16)+"X", Identifier="anything", PatchDocument="[]") → same check.
Cause 6: cc.delete_resource(TypeName="AWS::Logs::LogGroup", Identifier="a"*1045) → 400; the message must echo all 1045 characters of the identifier, not "... [1025 bytes]".
Cause 7: cc.list_resource_requests(NextToken="K"*2049) → 400; the message must echo the whole token.
