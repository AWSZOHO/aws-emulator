Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted|run#19|AssertionError|assert got == (_GONE, "wireless gateway doesn't exist"), (
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: a22b661cb507cb3f41fad9240b55af2c27e93120

# UpdateWirelessGateway on a deleted gateway returns GetWirelessGateway's not-found message wording

> _Note: this issue was identified against the code base at commit `a22b661cb507cb3f41fad9240b55af2c27e93120`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateWirelessGateway

## Description
Cause 1 of 1: UpdateWirelessGateway refuses an unknown/deleted gateway id with the wrong ResourceNotFoundException message text, because the emulator words every gateway-addressing refusal through one shared helper instead of per-operation wording.

AWS: IoT Wireless words ResourceNotFoundException per operation for the same WirelessGateway resource. GetWirelessGateway(Identifier=<deleted id>, IdentifierType=WirelessGatewayId) is refused with code ResourceNotFoundException and the message "Wireless Gateway doesn't exist"; UpdateWirelessGateway(Id=<deleted id>) is refused with code ResourceNotFoundException and the message "wireless gateway doesn't exist" (all lower case); DeleteWirelessGateway on an already-deleted id is refused with the message of the form "Resource <gateway id> not found". Smithy: UpdateWirelessGateway declares ResourceNotFoundException (httpError 404, doc "Resource does not exist.") with a free-form Message member (length 0..2048) — the model does not fix the text, so the wording is recorded behavior only, as observed by this check, which asserts each of the three wordings separately and accepts the other two as served. All three messages are fixed text: UpdateWirelessGateway's carries no value from the request, while DeleteWirelessGateway's template has one variable part, the addressed gateway id.

Emulator: the HTTP status (404) and the error code (ResourceNotFoundException) are right, but UpdateWirelessGateway answers with the message "Wireless Gateway doesn't exist" — Get's capitalised wording — rather than "wireless gateway doesn't exist". The replay shows the Get and Delete refusals on the same deleted id matching AWS and only the Update refusal diverging, which is consistent with services/service-com-amazonaws-iotwireless-iotwireless/src/ops/update_wireless_gateway.rs constructing its 404 from the shared crate::state::wireless_gateway_not_found() helper (see its own comment: "worded by the one helper every gateway-addressing operation refuses through").

Why: a client that branches on, logs, or asserts the refusal text of a gateway update — the common pattern for distinguishing "this gateway is gone" from other 404s, and what AWS's own documented/recorded wording lets a caller match — sees text that never occurs on real AWS. Error-message assertions and log-based alerting written against AWS silently stop matching against the emulator, and the divergence is invisible from the code alone since code and status agree.

Fix: belongs in the UpdateWirelessGateway handler's not-found path (its error construction), which must carry UpdateWirelessGateway's own lower-case wording instead of reusing the single shared gateway-not-found helper; the helper can stay for the readers whose wording it does match, but per-operation wording has to be separable.

Traces: iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted. Handler: services/service-com-amazonaws-iotwireless-iotwireless/src/ops/update_wireless_gateway.rs lines 172-178; shared helper crate::state::wireless_gateway_not_found() in services/service-com-amazonaws-iotwireless-iotwireless/src/state.rs. Related but NOT covering this cause: open issue 20261213T124346Z-iotwireless-resourcenotfoundexception-omits-resourceid-and-resourcetype-on-getwirelessdevice.md (missing ResourceId/ResourceType members on a different operation's 404).

## Evidence
Check iotwireless.wireless-gateway-duplicate-eui-rejected-until-holder-deleted, after DeleteWirelessGateway(Id=<holder>) succeeded:

Expected (AWS), UpdateWirelessGateway(Id=<deleted gateway id>, Description="after delete"):
  HTTP 404, Error.Code = "ResourceNotFoundException", Error.Message = "wireless gateway doesn't exist"

Actual (emulator):
  HTTP 404, Error.Code = "ResourceNotFoundException", Error.Message = "Wireless Gateway doesn't exist"

Assertion: AssertionError: updating the deleted gateway gave ('ResourceNotFoundException', "Wireless Gateway doesn't exist")

The neighbouring refusals on the same id matched AWS and passed: GetWirelessGateway gave ("ResourceNotFoundException", "Wireless Gateway doesn't exist") and the second DeleteWirelessGateway gave a message of the form "Resource <gateway id> not found" — so only UpdateWirelessGateway's wording diverges. The fixed text is the whole message; it carries no request or state values.

## Steps to Reproduce
1. iotwireless.create_wireless_gateway(Name=<name>, LoRaWAN={"GatewayEui": <16 hex chars>, "RfRegion": "US915"}, ClientRequestToken=<uuid>) -> note the returned Id.
2. iotwireless.delete_wireless_gateway(Id=<that Id>).
3. Poll iotwireless.get_wireless_gateway(Identifier=<that Id>, IdentifierType="WirelessGatewayId") until it is refused: observe ResourceNotFoundException / "Wireless Gateway doesn't exist" (matches AWS).
4. Call iotwireless.update_wireless_gateway(Id=<that Id>, Description="after delete").
5. Observe Error.Message == "Wireless Gateway doesn't exist"; AWS returns "wireless gateway doesn't exist" for this operation.
