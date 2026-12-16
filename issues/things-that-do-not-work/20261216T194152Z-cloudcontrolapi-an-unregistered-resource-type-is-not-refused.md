Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-get-resource-length-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-get-resource-length-edges cloudcontrol-get-resource-pattern-edges cloudcontrol-list-resources-length-edges cloudcontrol-list-resources-pattern-edges cloudcontrol-create-resource-type-name-pattern cloudcontrol-list-resources-next-token-line-break
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|GetResource|4xx->4xx|$.Message
Issue-Key: cloudcontrolapi|GetResource|4xx->4xx|$.__type
Issue-Key: cloudcontrolapi|ListResources|4xx->2xx|$.Message
Issue-Key: cloudcontrolapi|ListResources|4xx->2xx|$.__type
Issue-Key: cloudcontrolapi|ListResources|4xx->2xx|status
Issue-Key: cloudcontrolapi|CreateResource|4xx->2xx|$.Message
Issue-Key: cloudcontrolapi|CreateResource|4xx->2xx|$.__type
Issue-Key: cloudcontrolapi|CreateResource|4xx->2xx|status
Issue-Key: cloudcontrolapi|ListResources|4xx->4xx|$.__type
Issue-Related: 20261216T194152Z-cloudcontrolapi-smithy-constraint-violation-messages-are-rendered-in.md
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# cloudcontrolapi: an unregistered resource type is not refused with TypeNotFoundException and an invalid nextToken is misclassified

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
FOUR net-new root causes in cloudcontrolapi, all of them the emulator classifying a refusal differently from AWS: three are a syntactically valid but UNREGISTERED TypeName, which AWS refuses with TypeNotFoundException before it ever looks at the identifier, and one is a nextToken that fails its @pattern, which AWS refuses as a validation error rather than as a continuation-token error. A fixer must close all four. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json; TypeNotFoundException is modeled on CreateResource, GetResource, ListResources, UpdateResource and DeleteResource alike.

AWS's unregistered-type refusal has a fixed shape, recorded identically on three operations: HTTP 400 with body __type = "com.amazon.cloudapiservice#TypeNotFoundException" and Message = "The type '<TypeName>' cannot be found." The fixed text is "The type '" + "' cannot be found."; the only variable part is the TypeName copied from the request. (The Smithy model annotates TypeNotFoundException with @httpError 404; the recorded wire status for this service is 400, so 400 is the requirement.) Crucially this check runs on the TYPE, ahead of any identifier lookup and ahead of invoking a handler.

Cause 1 of 4: GetResource on an unregistered type reports ResourceNotFoundException from a handler instead of TypeNotFoundException.
AWS: GetResource with TypeName="AWS::Logs::Absentkind" (well-formed against @pattern ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}$ and within @length(10,196), but not a registered type) → 400, __type "com.amazon.cloudapiservice#TypeNotFoundException", Message "The type 'AWS::Logs::Absentkind' cannot be found."
Emulator: 400 but __type "ResourceNotFoundException" with Message "AWS::Logs::Absentkind Handler returned status FAILED: Resource of type 'AWS::Logs::Absentkind' with identifier '<identifier>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)" — i.e. it skipped the type-registry check, dispatched to a handler, and reported the IDENTIFIER as missing.
Why: the two conditions are diagnostically opposite. A client that typo'd a type name is told the resource does not exist, so it retries or creates against a type that can never exist; SDK error handling branching on TypeNotFoundException never fires, and the reply leaks a handler-shaped message plus a RequestToken for a request AWS never accepted.
Fix: the GetResource handler must resolve TypeName against the type registry and raise TypeNotFoundException before any identifier/state lookup.
Traces: cloudcontrol-get-resource-length-edges#task#4 (also cloudcontrol-get-resource-pattern-edges#task#2, #task#4).

Cause 2 of 4: ListResources on an unregistered type answers HTTP 200 with an empty listing instead of refusing.
AWS: ListResources with an unregistered TypeName → 400, __type "com.amazon.cloudapiservice#TypeNotFoundException", Message "The type '<TypeName>' cannot be found."
Emulator: 200 with no error members at all ($.__type and $.Message absent).
Why: "this type does not exist" is reported as "this type exists and has no resources". Any caller that enumerates a mistyped or unsupported type concludes the account is empty of them — inventory, drift-detection and cleanup tooling then take destructive or no-op decisions on a false negative, and never surface the typo.
Fix: ListResources must perform the same type-registry resolution as Cause 1 before building a page.
Traces: cloudcontrol-list-resources-length-edges#task#4 (also cloudcontrol-list-resources-pattern-edges#task#2, #task#4).

Cause 3 of 4: CreateResource against an unregistered type answers HTTP 200 and starts a request.
AWS: CreateResource with TypeName="AWS::Logs::LogGroupItem" (well-formed, unregistered) → 400, __type "com.amazon.cloudapiservice#TypeNotFoundException", Message "The type 'AWS::Logs::LogGroupItem' cannot be found."
Emulator: 200 with no error members, i.e. it accepts the create and mints a request for a type that does not exist.
Why: this is the most damaging of the three — a caller is told provisioning of an unknown type has begun, so it polls a request that can never correspond to a real resource, and a template naming a non-existent type deploys "successfully".
Fix: CreateResource must resolve TypeName against the type registry and refuse with TypeNotFoundException before recording a request.
Traces: cloudcontrol-create-resource-type-name-pattern#task#3.

Cause 4 of 4: a nextToken violating its @pattern is reported as a continuation-token error instead of a validation error.
AWS: Smithy ListResourcesInput.NextToken targets HandlerNextToken with @length(min:1,max:4096) and @pattern(^.+$). A carriage return "\r" has length 1 but does not match ^.+$ (dot excludes line terminators), so AWS refuses it in the input-validation plane: HTTP 400, __type "com.amazon.coral.validate#ValidationException", message "1 validation error detected: Value '<value>' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .+" (fixed text as shown, with the rejected value and the member name filled from the request and the pattern rendered without ^...$ anchors).
Emulator: HTTP 400 but __type "InvalidRequestException" with message "Invalid request provided: NextToken is not a continuation token of this listing" — it never applies the member's @pattern and instead fails the token in the pagination plane.
Why: the client is told its token belongs to a different listing (suggesting it retry the listing from the start) when in fact the token is syntactically invalid and no listing would ever accept it; code that distinguishes ValidationException from InvalidRequestException takes the wrong branch, and the member name that identifies the bad input is lost.
Fix: ListResources' input validation must enforce NextToken's @length and @pattern and emit ValidationException before the token is handed to the continuation-token decoder.
Traces: cloudcontrol-list-resources-next-token-line-break#task#6.

Related open issues that do NOT cover these causes: 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are concerns DesiredState/PatchDocument schema validation and the refusal PLANE for absent identifiers, not the type-registry check or nextToken classification.

## Evidence
Replayed against the emulator (trace set simparity-wire-aws-v1); all four clusters are verdict=mismatch. Type names, identifiers and request tokens below are per-run fill-ins of the template.

Cause 1 — GetResource, cloudcontrol-get-resource-length-edges#task#4 (3 steps), expected_status 400 / actual_status 400:
  $.__type: expected 'com.amazon.cloudapiservice#TypeNotFoundException', got 'ResourceNotFoundException'
  $.Message: expected "The type 'AWS::Logs::Absentkind' cannot be found.", got "AWS::Logs::Absentkind Handler returned status FAILED: Resource of type 'AWS::Logs::Absentkind' with identifier 'sim2real-probe-cc-absent-c9677c4f' was not found. (HandlerErrorCode: NotFound, RequestToken: d0c89f72-14eb-48e5-8b84-9a69ebc98738)"

Cause 2 — ListResources, cloudcontrol-list-resources-length-edges#task#4 (3 steps), expected_status 400 / actual_status 200:
  status: expected 400, got 200
  $.__type: expected 'com.amazon.cloudapiservice#TypeNotFoundException', got None (absent)
  $.Message: expected "The type 'AWS::Logs::Absentkind' cannot be found.", got None (absent)

Cause 3 — CreateResource, cloudcontrol-create-resource-type-name-pattern#task#3, expected_status 400 / actual_status 200:
  status: expected 400, got 200
  $.__type: expected 'com.amazon.cloudapiservice#TypeNotFoundException', got None
  $.Message: expected "The type 'AWS::Logs::LogGroupItem' cannot be found.", got None

Cause 4 — ListResources, cloudcontrol-list-resources-next-token-line-break#task#6, expected_status 400 / actual_status 400:
  $.__type: expected 'com.amazon.coral.validate#ValidationException', got 'InvalidRequestException'
  $.message: expected "1 validation error detected: Value '\r' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .+", got 'Invalid request provided: NextToken is not a continuation token of this listing'

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>).

Cause 1: cc.get_resource(TypeName="AWS::Logs::Absentkind", Identifier="anything") → must be 400 TypeNotFoundException (__type com.amazon.cloudapiservice#TypeNotFoundException) with Message "The type 'AWS::Logs::Absentkind' cannot be found."; observed ResourceNotFoundException with a handler-wrapped not-found message.
Cause 2: cc.list_resources(TypeName="AWS::Logs::Absentkind") → must be the same 400 TypeNotFoundException; observed HTTP 200 with an empty listing.
Cause 3: cc.create_resource(TypeName="AWS::Logs::LogGroupItem", DesiredState='{"LogGroupName":"x"}') → must be the same 400 TypeNotFoundException; observed HTTP 200 with a ProgressEvent.
Cause 4: cc.list_resources(TypeName="AWS::Logs::LogGroup", NextToken="\r") → must be 400 ValidationException with "1 validation error detected: Value '\r' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .+"; observed InvalidRequestException "Invalid request provided: NextToken is not a continuation token of this listing".
