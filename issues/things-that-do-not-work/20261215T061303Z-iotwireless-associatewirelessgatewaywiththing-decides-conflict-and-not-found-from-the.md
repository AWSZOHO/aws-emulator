Issue-Source: trace-sweep-divergence
Issue-Trace: iotwireless-gateway-certificate-and-thing-held-by-one-gateway
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotwireless-gateway-certificate-and-thing-held-by-one-gateway iotwireless-wireless-gateway-thing-binding wireless-gateway-thing-association-round-trip
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|4xx->2xx|$
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|4xx->2xx|status
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|2xx->4xx|$
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|2xx->4xx|status
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|4xx->4xx|$.Message
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iotwireless|AssociateWirelessGatewayWithThing|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 840b634d7366b9ea6ae45d5236793fbd2a6e017e

# AssociateWirelessGatewayWithThing decides conflict and not-found from the wrong binding state

> _Note: this issue was identified against the code base at commit `840b634d7366b9ea6ae45d5236793fbd2a6e017e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWirelessGatewayWithThing

## Description
PUT /wireless-gateways/{Id}/thing (AssociateWirelessGatewayWithThing) decides its outcome from the wrong side of the gateway/thing binding. The emulator tracks only "this gateway already has some thing" and never tracks "this thing is already held by another gateway", and it never validates that the requested thing exists. The result is that all three modeled outcomes of this operation — 204 success, 409 ConflictException, 404 ResourceNotFoundException — are produced for the wrong inputs: the one case AWS rejects is accepted, and cases AWS accepts or reports as not-found are rejected with a stale conflict. All three causes live in the same AssociateWirelessGatewayWithThing handler and the gateway/thing binding it keeps in state.

Cause 1 of 3: a thing already held by another wireless gateway is accepted instead of refused with 409 ConflictException.
AWS: Smithy: AssociateWirelessGatewayWithThing (PUT /wireless-gateways/{Id}/thing, success code 204) models ConflictException (httpError 409) with members Message (@length 0..2048), ResourceId and ResourceType ("Id/Type of the resource in the conflicting operation"). An IoT thing may be held by at most one wireless gateway: when the ThingArn in the request names a thing that is already associated with a DIFFERENT gateway, the recorded response is 409 ConflictException with the header x-amzn-errortype set and the body Message fixed text "ThingName was attached to other WirelessGateway" (ResourceId and ResourceType both null for this error). That message is entirely fixed text — it carries no value from the request or state.
Emulator: returns 204 with an empty body, i.e. it performs the association, because it only checks whether the TARGET GATEWAY already holds a thing and never checks whether the REQUESTED THING is already held.
Why: the API's core invariant (one thing, one gateway) is not enforced, so a client can silently steal a thing from another gateway; code that relies on the 409 to detect contention never sees it and the emulator's own binding state ends up with two gateways claiming one thing.
Fix: the AssociateWirelessGatewayWithThing handler's validation plus the thing-to-gateway index in state (a reverse lookup from ThingArn/ThingName to the holding gateway must exist and must be consulted before binding).
Traces: iotwireless-gateway-certificate-and-thing-held-by-one-gateway#task#9.

Cause 2 of 3: an association AWS accepts with 204 is refused with 409 ConflictException because the gateway's previous binding is never cleared.
AWS: Smithy: the operation's success code is 204 with an empty response body. AWS accepts the association whenever the target gateway holds no thing — including re-binding a gateway whose earlier thing was released with DisassociateWirelessGatewayFromThing (DELETE /wireless-gateways/{Id}/thing, also 204), and including re-asserting the binding the gateway already has.
Emulator: returns 409 with body {"__type": "ConflictException", "Message": "Wireless gateway already associated with another IoT thing, please call disassociate before retrying"}, so a legitimate association fails. The gateway's recorded binding survives the state change that should have cleared it.
Why: a client cannot re-point a gateway at a new thing after disassociating the old one; the gateway is permanently stuck on its first binding and every subsequent associate call fails with a conflict that does not exist.
Fix: the AssociateWirelessGatewayWithThing handler's conflict check and the wireless-gateway state record — DisassociateWirelessGatewayFromThing must clear the stored thing binding, and the conflict check must fire only when a DIFFERENT thing is currently bound.
Traces: iotwireless-wireless-gateway-thing-binding#task#6 (also wireless-gateway-thing-association-round-trip#task#8).

Cause 3 of 3: associating a gateway with a non-existent IoT thing returns 409 ConflictException instead of 404 ResourceNotFoundException.
AWS: Smithy: the operation models ResourceNotFoundException (httpError 404) with Message, ResourceId and ResourceType. When the ThingArn names an IoT thing that does not exist, the recorded response is 404 ResourceNotFoundException whose Message is the fixed text "ThingName doesn't exist" (no request or state values interpolated), with the x-amzn-errortype header naming that error shape. Existence of the referenced thing is checked before any binding conflict is considered.
Emulator: returns 409 with x-amzn-errortype "ConflictException" and Message "Wireless gateway already associated with another IoT thing, please call disassociate before retrying" — both the status and the error code/message are wrong, and the stale binding of Cause 2 is what it reports instead of validating the thing.
Why: a client that distinguishes "the thing I named does not exist" (fix the request) from "this gateway is already bound" (disassociate first) takes the wrong recovery path, and a retry loop keyed on 409 retries forever against a thing that will never exist.
Fix: the AssociateWirelessGatewayWithThing handler's validation — resolve the ThingArn against IoT thing state and raise ResourceNotFoundException with the "ThingName doesn't exist" message before evaluating any conflict.
Traces: iotwireless-wireless-gateway-thing-binding#task#8.

Related but distinct: the open issue 20261209T082312Z-iotwireless-read-responses-omit-modeled-members-and-confuse.md covers how GetWirelessGateway PROJECTS ThingName/ThingArn on read; it does not cover which outcome AssociateWirelessGatewayWithThing returns, which is what this issue is about.

## Evidence
Cause 1 — AssociateWirelessGatewayWithThing, expected 409, actual 204: status expected 409, got 204; body empty_body (expected {'Message': 'ThingName was attached to other WirelessGateway', 'ResourceId': None, 'ResourceType': None}, got {}); $headers.x-amzn-errortype missing (expected an error-type header, got None). [iotwireless-gateway-certificate-and-thing-held-by-one-gateway#task#9]
Cause 2 — AssociateWirelessGatewayWithThing, expected 204, actual 409: body value_mismatch (expected {}, got {'__type': 'ConflictException', 'Message': 'Wireless gateway already associated with another IoT thing, please call disassociate before retrying'}). 2 affected steps. [iotwireless-wireless-gateway-thing-binding#task#6, wireless-gateway-thing-association-round-trip#task#8]
Cause 3 — AssociateWirelessGatewayWithThing, expected 404, actual 409: $.Message value_mismatch (expected "ThingName doesn't exist", got 'Wireless gateway already associated with another IoT thing, please call disassociate before retrying'); $headers.x-amzn-errortype shape_mismatch (expected the ResourceNotFoundException error type, got 'ConflictException'). [iotwireless-wireless-gateway-thing-binding#task#8]

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay iotwireless-gateway-certificate-and-thing-held-by-one-gateway — create two wireless gateways and one IoT thing, PUT /wireless-gateways/{GatewayA}/thing with that thing's ARN, then PUT /wireless-gateways/{GatewayB}/thing with the SAME ThingArn (step task#9); expect 409 ConflictException with Message "ThingName was attached to other WirelessGateway", observe 204 and an empty body.
3. Cause 2: replay iotwireless-wireless-gateway-thing-binding — associate a gateway with a thing, DELETE /wireless-gateways/{Id}/thing to disassociate, then PUT /wireless-gateways/{Id}/thing again (step task#6); expect 204 with an empty body, observe 409 ConflictException "Wireless gateway already associated with another IoT thing, please call disassociate before retrying". Same at wireless-gateway-thing-association-round-trip#task#8.
4. Cause 3: replay iotwireless-wireless-gateway-thing-binding — PUT /wireless-gateways/{Id}/thing naming a ThingArn for an IoT thing that was never created (step task#8); expect 404 ResourceNotFoundException with Message "ThingName doesn't exist" and that error type in x-amzn-errortype, observe 409 ConflictException with the already-associated message.
