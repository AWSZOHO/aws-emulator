Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-link-device-claim-and-rename-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-link-device-claim-and-rename-refusals
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|ClaimDevice|4xx->2xx|$
Issue-Key: medialive|ClaimDevice|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: medialive|ClaimDevice|4xx->2xx|status
Issue-Key: medialive|UpdateInputDevice|4xx->2xx|$.message
Issue-Key: medialive|UpdateInputDevice|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: medialive|UpdateInputDevice|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 7a00c922e84daa8c1488fc4d4ad88df042b6bcf6

# MediaLive input-device operations accept an unknown device id with 200 instead of NotFoundException 404

> _Note: this issue was identified against the code base at commit `7a00c922e84daa8c1488fc4d4ad88df042b6bcf6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ClaimDevice

## Description
Two net-new causes sharing one fault: the MediaLive Link input-device handlers never look the requested device id up before acting, so an operation naming a device that does not exist returns a success response instead of the modeled NotFoundException. Both causes are a missing existence check on the same device registry.

Cause 1 of 2: ClaimDevice succeeds for a device id that was never registered.
AWS: Smithy: ClaimDevice -> POST /prod/claimDevice, success code 200 with an EMPTY output shape (ClaimDeviceResponse has no members); modeled errors include NotFoundException (errorKind client, httpError 404), whose only member is Message (jsonName "message"). AWS resolves the submitted id against the devices visible to the caller and, when there is none, answers 404 NotFoundException. Recorded response: status 404, body {"message": "device not found"}, with the x-amzn-errortype header present naming the error shape. The message is entirely fixed text - "device not found" - with no part interpolated from the request; the claimed id is NOT echoed into it.
Emulator: answers 200 with an empty JSON body {} and no x-amzn-errortype header, i.e. the same shape it would use for a successful claim. The replay reports `status: expected 404, got 200`, `$: empty_body (expected {'message': 'device not found'}, got {})` and `$headers.x-amzn-errortype: missing`.
Why: because ClaimDeviceResponse is empty on success, a 200 with an empty body is indistinguishable from a real claim. An SDK client gets no exception, concludes the device is now in its account, and proceeds to DescribeInputDevice / CreateInput against a device that does not exist - the failure surfaces far from its cause, and error-path code (retry, "ask the user to recheck the id") is never exercised.
Fix: the ClaimDevice handler's validation - resolve Id against the input-device state before claiming, and when it does not resolve serialize NotFoundException as HTTP 404 with body {"message": "device not found"} and the x-amzn-errortype header naming NotFoundException.
Traces: medialive-link-device-claim-and-rename-refusals#task#1.

Cause 2 of 2: UpdateInputDevice renames a device id that does not exist.
AWS: Smithy: UpdateInputDevice -> PUT /prod/inputDevices/{InputDeviceId}, success 200; InputDeviceId is a required httpLabel, and the modeled errors include NotFoundException (client, httpError 404) with member Message (jsonName "message"). AWS resolves the {InputDeviceId} path label first and answers 404 NotFoundException when no such device exists, so none of Name/HdDeviceSettings/UhdDeviceSettings/AvailabilityZone is applied. Recorded response: status 404 with body member message = "InputDevice not found" and the x-amzn-errortype header present. That message is fixed text for this error class - "InputDevice not found" - with no request-derived part; note it differs from ClaimDevice's wording, so each operation's text must be reproduced as AWS words it rather than unified.
Emulator: answers 200 with an UpdateInputDeviceResponse body and no message/x-amzn-errortype, i.e. it reports the rename of a device it has never seen. The replay reports `status: expected 404, got 200`, `$.message: missing (expected 'InputDevice not found', got None)` and `$headers.x-amzn-errortype: missing`.
Why: a client renaming or reconfiguring devices treats 200 as proof the change landed. Against the emulator a typo'd or stale InputDeviceId is silently accepted, so reconciliation loops never detect the drift, and - worse than Cause 1 - the emulator may materialize a phantom device from the update, diverging its state from AWS for every later List/DescribeInputDevice call.
Fix: the UpdateInputDevice handler's validation - resolve the {InputDeviceId} path label against input-device state before applying any mutation, and on miss serialize NotFoundException as HTTP 404 with body {"message": "InputDevice not found"} plus the x-amzn-errortype header, applying no state change.
Traces: medialive-link-device-claim-and-rename-refusals#task#2.

No open medialive issue covers the input-device surface: the existing open issues are about DescribeThumbnails, multiplex tag writes on a deleted multiplex, ListVersions region seeding, channel tombstones and security groups, CloudFormation AWS::MediaLive::* types, the multiplex destinations/alerts surface and UpdateCluster interface network mappings.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, 396 steps, 17 mismatched). Both causes come from fixture medialive-link-device-claim-and-rename-refusals, stub_path empty and owned_by empty for both clusters.

Cause 1 - medialive-link-device-claim-and-rename-refusals#task#1, ClaimDevice, expected 404 / actual 200:
  status: expected 404, got 200
  $: empty_body (expected {'message': 'device not found'}, got {})
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  divergence_key: service=medialive|ClaimDevice|status=404->200|keys=$,$headers.x-amzn-errortype,status

Cause 2 - medialive-link-device-claim-and-rename-refusals#task#2, UpdateInputDevice, expected 404 / actual 200:
  status: expected 404, got 200
  $.message: missing (expected 'InputDevice not found', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  divergence_key: service=medialive|UpdateInputDevice|status=404->200|keys=$.message,$headers.x-amzn-errortype,status

Model evidence (services/service-com-amazonaws-medialive-medialive/smithy-model/com-amazonaws-medialive-medialive.json): ClaimDevice and UpdateInputDevice both list NotFoundException among their errors; NotFoundException is errorKind=client, httpError=404, members {Message -> jsonName "message"}. ClaimDeviceResponse has no members, so an empty 200 body is exactly the success representation - which is why the 200 is silent.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a MediaLive client at its data listener.
2. Cause 1: POST /prod/claimDevice with a body naming an input-device id that has never been created in the emulator (aws medialive claim-device --id <unknown-id>). Observed: HTTP 200 with body {} and no x-amzn-errortype header. Expected: HTTP 404, body {"message": "device not found"}, x-amzn-errortype naming NotFoundException. Fixture medialive-link-device-claim-and-rename-refusals, step task#1.
3. Cause 2: PUT /prod/inputDevices/<unknown-id> with a new name (aws medialive update-input-device --input-device-id <unknown-id> --name whatever). Observed: HTTP 200 with an UpdateInputDeviceResponse body. Expected: HTTP 404, body member message = "InputDevice not found", x-amzn-errortype naming NotFoundException, and no device created or mutated. Fixture medialive-link-device-claim-and-rename-refusals, step task#2.
4. Follow step 3 with ListInputDevices / DescribeInputDevice on that id to confirm no phantom device was materialized.
5. Re-replay both fixture steps after the fix to confirm both causes are closed.
