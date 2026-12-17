Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.create-resource-without-cloudformation-create-resource-grant-refused cloudcontrol.get-resource-through-role-without-describe-log-groups-refused cloudcontrol.list-resources-through-role-without-describe-log-groups-refused cloudcontrol.compound-identifier-json-resolves-in-either-key-order cloudcontrol.compound-identifier-string-in-reversed-order-rejected cloudcontrol.list-resources-next-token-at-length-limit-reaches-handler cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied cloudcontrol.cancel-held-update-request-reaches-cancel-complete-while-stack-update-continues cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol.create-resource-without-cloudformation-create-resource-grant-refused|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused, yet it returned {answer!r}")
Issue-Key: cloudcontrol.get-resource-through-role-without-describe-log-groups-refused|_refusal#11|AssertionError|raise AssertionError(f"expected the read to be refused, but it returned {result!r}")
Issue-Key: cloudcontrol.list-resources-through-role-without-describe-log-groups-refused|_refused#11|AssertionError|raise AssertionError(f"expected the listing to be refused, but it returned {result!r}")
Issue-Key: cloudcontrol.compound-identifier-json-resolves-in-either-key-order|run#22|AssertionError|assert code == "ResourceNotFoundException" and message.startswith(head) and message.endswith(
Issue-Key: cloudcontrol.compound-identifier-string-in-reversed-order-rejected|run#17|AssertionError|assert code == "ResourceNotFoundException" and message.startswith(lead) and message.endswith(
Issue-Key: cloudcontrol.list-resources-next-token-at-length-limit-reaches-handler|_uuid_between#17|AssertionError|assert start in message, f"message lacks {start!r}: {message!r}"
Issue-Key: cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies|run#17|AssertionError|assert got == ("InvalidRequestException", expected), (
Issue-Key: cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected|_refusal#5|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {result!r}")
Issue-Key: cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied|run#13|AssertionError|assert got == want, f"moving from an absent member: expected {want!r}, got {got!r}"
Issue-Key: cloudcontrol|UpdateResource|ValidationException
Issue-Key: cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running|_until#6|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol: nine net-new causes — caller identity and RoleArn are never authorized, downstream handler errors are not relayed, and ARN/patch refusals are misclassified

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
NINE net-new root causes in the cloudcontrol emulator, covering the authorization plane, the way downstream handler errors are relayed, and three misclassified refusals. A fixer must close all nine. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

Cause 1 of 9: the caller's identity is not authorized — CreateResource is served for a principal with no cloudformation:CreateResource grant.
AWS: Cloud Control authorizes its actions under the cloudformation: prefix, on resource arn:<partition>:cloudformation:<region>:<account>:resource/*. A principal without that grant is refused: AccessDeniedException with Message "User: <caller ARN> is not authorized to perform: cloudformation:CreateResource on resource: arn:<partition>:cloudformation:<region>:<account>:resource/* because no identity-based policy allows the cloudformation:CreateResource action". The fixed text is "User: ", " is not authorized to perform: ", " on resource: ", " because no identity-based policy allows the ", " action"; the variable parts are the caller ARN of the signing session, the action name, and the resource scope built from partition/region/account. Nothing is provisioned.
Emulator: HTTP 200 with a ProgressEvent (Operation CREATE, OperationStatus IN_PROGRESS) and the log group really is created.
Why: this is an authorization bypass. A caller that must be denied is served, so a least-privilege policy is not enforced anywhere in the Cloud Control plane, and tests that assert a deny pass against the emulator and fail in production.
Traces: cloudcontrol.create-resource-without-cloudformation-create-resource-grant-refused.
Fix: the Cloud Control request path's authorization step, ahead of request admission.

Cause 2 of 9: the RoleArn a read is made under is ignored — GetResource answers from the service's own privileges.
AWS: GetResource(RoleArn=<role>) runs the read handler under that role. When the role lacks logs:DescribeLogGroups the request is refused with AccessDeniedException and Message "AWS::Logs::LogGroup Handler returned status FAILED: Access denied for operation 'logs:DescribeLogGroups'. (HandlerErrorCode: AccessDenied, RequestToken: <token>)" — fixed text apart from the type name, the denied operation and the generated RequestToken.
Emulator: HTTP 200 with the full ResourceDescription for the group.
Why: the documented way to scope a Cloud Control call to a role has no effect, so a caller cannot verify that a service role is sufficient (or insufficient) before relying on it; an under-privileged role appears to work and fails only in production.
Traces: cloudcontrol.get-resource-through-role-without-describe-log-groups-refused.
Fix: the GetResource handler's RoleArn assumption/authorization, which must gate the downstream call.

Cause 3 of 9: the RoleArn a listing is made under is ignored — ListResources enumerates regardless.
AWS: with a RoleArn whose policy denies logs:DescribeLogGroups, ListResources is refused with InvalidRequestException whose Message relays the downstream denial verbatim: "AWS::Logs::LogGroup Handler returned status FAILED: User: <assumed-role ARN> is not authorized to perform: logs:DescribeLogGroups on resource: arn:<partition>:logs:<region>:<account>:log-group::log-stream: because no identity-based policy allows the logs:DescribeLogGroups action (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)".
Emulator: HTTP 200 with the listing ({'sim2real-cclist-...'}).
Why: as Cause 2, for enumeration — and additionally the caller never sees which downstream action was denied, which is the only actionable part of the message.
Traces: cloudcontrol.list-resources-through-role-without-describe-log-groups-refused.
Fix: the ListResources handler's RoleArn assumption/authorization.

Cause 4 of 9: a not-found message renders a compound identifier in joined form instead of the /properties pointer document.
AWS: when the identifier of a multi-part type was supplied as JSON, the NotFound message echoes it in pointer form — "AWS::Logs::LogStream Handler returned status FAILED: Resource of type 'AWS::Logs::LogStream' with identifier '{\"/properties/LogGroupName\":\"<group>\",\"/properties/LogStreamName\":\"<stream>\"}' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)". Fixed text apart from the type name, the pointer-keyed identifier document built from the request, and the generated token.
Emulator: the same message with the identifier rendered as the pipe-joined string '<group>|<stream>'.
Why: the message is the only place the service says which identifier it looked up; a caller (or a human) diffing the echoed identifier against what it sent sees a different form and cannot tell whether its JSON identifier was understood.
Traces: cloudcontrol.compound-identifier-json-resolves-in-either-key-order.
Fix: the NotFound message formatter in the Cloud Control handler wrapper.

Cause 5 of 9: the downstream service's error is not relayed — a missing parent is reported as a generic resource-not-found.
AWS: reading AWS::Logs::LogStream with the parts in the wrong order names a log group that does not exist, and the read handler surfaces CloudWatch Logs' own error: ResourceNotFoundException with Message "AWS::Logs::LogStream Handler returned status FAILED: The specified log group does not exist. (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>)". The fixed text is the type name, " Handler returned status FAILED: ", the downstream message, and the "(Service: <svc>, Status Code: <code>, Request ID: <id>)" suffix.
Emulator: ResourceNotFoundException with the generic "Resource of type 'AWS::Logs::LogStream' with identifier '<stream>|<group>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)" — the downstream cause (the GROUP is missing, not the stream) is lost.
Why: the two diagnoses are different: one says the parent is absent, the other says the child is. A caller is sent to create the stream in a group that does not exist, and no Service/Status Code/Request ID is available for correlation.
Traces: cloudcontrol.compound-identifier-string-in-reversed-order-rejected.
Fix: the handler-error wrapper, which must carry the downstream service error through instead of substituting a generic not-found.

Cause 6 of 9: a NextToken at the modelled maximum is refused in the pagination plane instead of reaching the handler.
AWS: ListResourcesInput.NextToken is @length(min:1,max:4096); a token of exactly 4096 characters passes input validation and reaches the type's list handler, which refuses it as a token no earlier call issued: InvalidRequestException with Message "AWS::Logs::LogStream Handler returned status FAILED: Pagination token in request is invalid. Only token from previous list call or null is valid. (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)".
Emulator: InvalidRequestException with Message "Invalid request provided: NextToken is not a continuation token of this listing" — the right error code, but a message carrying none of the handler framing, no Service/Status Code/Request ID and no RequestToken.
Why: the caller cannot tell that the request reached the resource type at all, and loses the request id and token it needs to correlate or report the failure.
Traces: cloudcontrol.list-resources-next-token-at-length-limit-reaches-handler.
Fix: ListResources' continuation-token path, which must hand a length-valid token to the list handler and render the handler's refusal.

Cause 7 of 9: an ARN supplied as Identifier for AWS::Logs::LogGroup is passed through as a name prefix.
AWS: the log group's primary identifier is its name; its ARN is not an identifier, and the read/update handler refuses it as an invalid ARN: InvalidRequestException with Message "AWS::Logs::LogGroup Handler returned status FAILED: Invalid resourceArn (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)".
Emulator: InvalidRequestException with Message "AWS::Logs::LogGroup Handler returned status FAILED: 1 validation error detected: Value at 'logGroupNamePrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\.\\-_/#A-Za-z0-9]+ (HandlerErrorCode: InvalidRequest, RequestToken: <token>)" — the ARN was spliced into a DescribeLogGroups prefix filter instead of being validated as an identifier.
Why: the message blames a member ('logGroupNamePrefix') the caller never sent, so the caller cannot see that its mistake was using the ARN where the name belongs; it also leaks an internal call shape.
Traces: cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies.
Fix: identifier parsing in the AWS::Logs::LogGroup handler, ahead of the downstream describe call.

Cause 8 of 9: a DesiredState whose Tags item is missing a nested required key is accepted.
AWS: DesiredState is validated against the resource type schema including nested required keys, so a Tags entry lacking its required member is refused before the request is admitted, with nothing provisioned.
Emulator: HTTP 200 with a ProgressEvent (Operation CREATE, OperationStatus IN_PROGRESS) for AWS::Logs::LogGroup, and the resource is created.
Why: a malformed desired state provisions a resource whose tags are not what the caller described; the caller is never told its document was wrong, and the divergence only surfaces when something reads the tags back.
Traces: cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected.
Fix: DesiredState schema validation in CreateResource, which must recurse into object members of arrays. (Open issue 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are describes top-level DesiredState validation but does not carry this check's replay key or the nested-required-key case.)

Cause 9 of 9: a JSON Patch `move` from an absent path is refused in the patch engine instead of by the resource's validation.
AWS: `move` from a path the current model does not hold leaves the target member without a value, and the document is then refused by the resource's own validation: ValidationException with Message "'Key' in tag must be a non-null string." — and none of the document's later operations apply.
Emulator: ValidationException (so the status and code agree, and the resource is indeed unchanged) with Message "[MOVE Operation] noSuchPath in source, path provided : //Tags/1/Owner" — a patch-library message, with a doubled slash, naming an internal operation label.
Why: the caller is told the patch is structurally impossible when AWS's rule is about the resulting value, so it rewrites the patch rather than the value; message-matching clients break, and the doubled-slash path is not a pointer the caller supplied.
Traces: cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied.
Fix: UpdateResource's patch application, which must apply `move` against the materialised model and let resource validation produce the refusal.

Cause 10 is deliberately absent; the two remaining failing checks in this service both stem from Cause 10a below, recorded here as part of Cause 9's fix area only for traceability — see Traces. (Stack-update patching:) cloudcontrol.cancel-held-update-request-reaches-cancel-complete-while-stack-update-continues is refused with ValidationException "Invalid patch update: writeOnlyProperties [/TemplateBody] can only be updated using 'add' operation" where AWS accepts a `replace` of AWS::CloudFormation::Stack's TemplateBody and runs the stack update, and cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running does not complete within the harness budget (60 s) because the CancelResource request it issues never reaches a terminal CANCEL_COMPLETE while the downstream stack create is still running. Both belong in the AWS::CloudFormation::Stack handler and the request-cancellation path respectively, and a fixer must close them along with the nine causes above.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1). Caller ARNs, identifiers, request ids, request tokens and generated names below are per-run fill-ins of the template.

Cause 1 — cloudcontrol.create-resource-without-cloudformation-create-resource-grant-refused: expected ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: cloudformation:CreateResource on resource: arn:aws:cloudformation:<region>:<account>:resource/* because no identity-based policy allows the cloudformation:CreateResource action'); got HTTP 200 {'ProgressEvent': {'TypeName': 'AWS::Logs::LogGroup', 'Identifier': 'sim2real-cc-denied-5bf48c8e11f2', 'Operation': 'CREATE', 'OperationStatus': 'IN_PROGRESS', ...}}.

Cause 2 — cloudcontrol.get-resource-through-role-without-describe-log-groups-refused: expected AccessDeniedException "AWS::Logs::LogGroup Handler returned status FAILED: Access denied for operation 'logs:DescribeLogGroups'. (HandlerErrorCode: AccessDenied, RequestToken: <token>)"; got HTTP 200 {'TypeName': 'AWS::Logs::LogGroup', 'ResourceDescription': {'Identifier': 'sim2real-ccread-dc0cb1a5e733', 'Properties': '{"LogGroupName":...}'}}.

Cause 3 — cloudcontrol.list-resources-through-role-without-describe-log-groups-refused: expected the relayed InvalidRequestException above; got HTTP 200 with {'sim2real-cclist-d22bc897c8c0'}.

Cause 4 — cloudcontrol.compound-identifier-json-resolves-in-either-key-order: expected message head "AWS::Logs::LogStream Handler returned status FAILED: Resource of type 'AWS::Logs::LogStream' with identifier '{\"/properties/LogGroupName\":\"<group>\",\"/properties/LogStreamName\":\"<stream>\"}' was not found. (HandlerErrorCode: NotFound, RequestToken: "; got the same message with identifier 'sim2real-cc-cmpd-group-9ffbd460bd75|sim2real-cc-cmpd-stream-08fe63f5c40c'.

Cause 5 — cloudcontrol.compound-identifier-string-in-reversed-order-rejected: expected ('ResourceNotFoundException', "AWS::Logs::LogStream Handler returned status FAILED: The specified log group does not exist. (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>)"); got ('ResourceNotFoundException', "AWS::Logs::LogStream Handler returned status FAILED: Resource of type 'AWS::Logs::LogStream' with identifier 'sim2real-cc-order-stream-d3acbfe87ad7|sim2real-cc-order-group-3b119c8074a5' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)").

Cause 6 — cloudcontrol.list-resources-next-token-at-length-limit-reaches-handler: AssertionError "message lacks 'Request ID: ': 'Invalid request provided: NextToken is not a continuation token of this listing'".

Cause 7 — cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies: got ('InvalidRequestException', "AWS::Logs::LogGroup Handler returned status FAILED: 1 validation error detected: Value at 'logGroupNamePrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\.\\-_/#A-Za-z0-9]+ (HandlerErrorCode: InvalidRequest, RequestToken: <token>)" where the handler's "Invalid resourceArn" refusal is required.

Cause 8 — cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected: "the call was expected to be refused but was accepted: {'ProgressEvent': {'TypeName': 'AWS::Logs::LogGroup', 'Identifier': 'sim2real-cc-nestreq-3d3751446caf', 'Operation': 'CREATE', 'OperationStatus': 'IN_PROGRESS', ...}}".

Cause 9 — cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied: expected ('ValidationException', "'Key' in tag must be a non-null string."); got ('ValidationException', '[MOVE Operation] noSuchPath in source, path provided : //Tags/1/Owner').

Stack-update items — cloudcontrol.cancel-held-update-request-reaches-cancel-complete-while-stack-update-continues: ClientError (ValidationException) from UpdateResource, 'Invalid patch update: writeOnlyProperties [/TemplateBody] can only be updated using \'add\' operation'. cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running: "Check timed out after 60.0s" while polling the cancelled request for CANCEL_COMPLETE.

## Steps to Reproduce
Boot the emulator. Unless stated otherwise, cc = boto3.client("cloudcontrol", endpoint_url=<emulator>).

Cause 1: create an IAM role whose policy does NOT allow cloudformation:CreateResource, assume it with sts, build a cloudcontrol client from those credentials and call create_resource(TypeName="AWS::Logs::LogGroup", DesiredState='{"LogGroupName":"<name>"}') → must be AccessDeniedException "User: <session ARN> is not authorized to perform: cloudformation:CreateResource on resource: arn:aws:cloudformation:<region>:<account>:resource/* because no identity-based policy allows the cloudformation:CreateResource action", and no log group may exist afterwards; observed HTTP 200 and the group created.
Cause 2: create a log group; create a role allowed to read Cloud Control but NOT logs:DescribeLogGroups; cc.get_resource(TypeName="AWS::Logs::LogGroup", Identifier=<name>, RoleArn=<that role>) → must be AccessDeniedException "... Access denied for operation 'logs:DescribeLogGroups'. (HandlerErrorCode: AccessDenied, RequestToken: <token>)"; observed HTTP 200 with the resource.
Cause 3: same role, cc.list_resources(TypeName="AWS::Logs::LogGroup", RoleArn=<that role>) → must be the relayed InvalidRequestException; observed the listing.
Cause 4: create a log stream through Cloud Control, delete it with a JSON identifier, then cc.get_resource(TypeName="AWS::Logs::LogStream", Identifier="<group>|<stream>") → the NotFound message must echo the identifier as {"/properties/LogGroupName":...,"/properties/LogStreamName":...}; observed the pipe-joined form.
Cause 5: with a live stream, cc.get_resource(TypeName="AWS::Logs::LogStream", Identifier="<stream>|<group>") (parts reversed) → must be ResourceNotFoundException "... The specified log group does not exist. (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>)"; observed the generic handler not-found.
Cause 6: cc.list_resources(TypeName="AWS::Logs::LogStream", ResourceModel='{"LogGroupName":"<group>"}', NextToken="Tk"*2048) → must be InvalidRequestException with the handler-framed "Pagination token in request is invalid. Only token from previous list call or null is valid. (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)"; observed "Invalid request provided: NextToken is not a continuation token of this listing".
Cause 7: cc.get_resource/update_resource(TypeName="AWS::Logs::LogGroup", Identifier=<the group's ARN>) → must be InvalidRequestException "... Invalid resourceArn (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)"; observed a logGroupNamePrefix pattern violation.
Cause 8: cc.create_resource(TypeName="AWS::Logs::LogGroup", DesiredState='{"LogGroupName":"<name>","Tags":[{"Value":"x"}]}') (Tags item missing its required Key) → must be refused with nothing created; observed HTTP 200 and the group created.
Cause 9: create a log group with two tags, then cc.update_resource(..., PatchDocument='[{"op":"move","from":"/Tags/1/Owner","path":"/Tags/1/Key"},{"op":"add","path":"/Tags/1/Value","value":"moved"},{"op":"replace","path":"/RetentionInDays","value":3}]') → must be ValidationException "'Key' in tag must be a non-null string."; observed the patch-library noSuchPath message.
Stack items: cc.update_resource(TypeName="AWS::CloudFormation::Stack", Identifier=<stack id>, PatchDocument='[{"op":"replace","path":"/TemplateBody","value":"<new template>"}]') → must be accepted and drive the stack update; observed ValidationException about writeOnlyProperties. Then cc.cancel_resource_request(RequestToken=<that request>) and poll get_resource_request_status → must reach CANCEL_COMPLETE while the downstream stack create keeps running; observed no terminal status within 60 s.
