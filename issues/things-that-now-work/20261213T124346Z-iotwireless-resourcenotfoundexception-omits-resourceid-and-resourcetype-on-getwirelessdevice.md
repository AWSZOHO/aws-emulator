Issue-Source: trace-sweep-divergence
Issue-Trace: iot-wireless-wireless-device-lifecycle
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-wireless-wireless-device-lifecycle
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|GetWirelessDevice|4xx->4xx|$.ResourceId
Issue-Key: iotwireless|GetWirelessDevice|4xx->4xx|$.ResourceType
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: d72ed8d43241da36dc1bb9b27cb9fd8c723795f1

# iotwireless ResourceNotFoundException omits ResourceId and ResourceType on GetWirelessDevice

> _Note: this issue was identified against the code base at commit `d72ed8d43241da36dc1bb9b27cb9fd8c723795f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWirelessDevice

## Description
The iotwireless emulator serves its 404 ResourceNotFoundException as a Message-only body: the exception's two identifying members are never serialized, so a client cannot tell from the fault WHICH resource was missing or what kind it was.

Cause 1 of 1: GetWirelessDevice on a deleted/absent device returns 404 ResourceNotFoundException without ResourceId or ResourceType.
AWS: Smithy: GetWirelessDevice (GET /wireless-devices/{Identifier}, identifierType query param) models error ResourceNotFoundException @httpError 404; shape com.amazonaws.iotwireless#ResourceNotFoundException has members Message (@length 0..2048), ResourceId (doc "Id of the not found resource.") and ResourceType (doc "Type of the font [sic] found resource."). The recording confirms AWS populates both on this path: ResourceId is the wireless-device id the request addressed (the value taken from the request's {Identifier} label when identifierType=WirelessDeviceId) and ResourceType is the fixed string "WirelessDevice" — the resource class the operation reads, not a per-run value. Message is the only member the emulator already serves and it matches; the fixed text of the recorded message is AWS's wording for this error class, with the resource id as its variable part.
Emulator: status 404 (correct) and error code ResourceNotFoundException (correct), but $.ResourceId is missing (None) and $.ResourceType is missing (None). In the recorded run the expected values were the device id just deleted ('9a3c587f-25b9-4955-9fee-be080fdafbbb', a per-run generated id that fills the template and is NOT itself the requirement) and 'WirelessDevice'.
Why: ResourceId/ResourceType are the machine-readable part of this fault. A client that deletes or polls many wireless resources concurrently, or that retries a batch, uses them to attribute the 404 to a specific device without re-parsing the message, and a client that branches on ResourceType to decide whether a device, gateway or FUOTA task vanished gets null and must fall back to string-matching the message — or treats the fault as malformed, since the modeled members are absent.
Why this is net-new: the open issue 20261209T082312Z-iotwireless-read-responses-omit-modeled-members-and-confuse.md covers omitted members on SUCCESS (2xx) read bodies only, and 20261209T082312Z-iotwireless-validationexception-enum-messages-list-truncated-value-sets.md covers 400 ValidationException message text; neither carries a replay key for this 404 error-shape path, and the replay reports it unowned.
Fix: the error serializer for iotwireless ResourceNotFoundException, plus the GetWirelessDevice handler's not-found path, which must construct the exception with the addressed resource id (from the request's Identifier label) and the resource type it was looking up rather than only a message.
Traces: iot-wireless-wireless-device-lifecycle#task#12.

## Evidence
Cause 1 — GetWirelessDevice, expected 404 / actual 404, divergence key service=iotwireless|GetWirelessDevice|status=404->404|keys=$.ResourceId,$.ResourceType:
  $.ResourceId: missing (expected '9a3c587f-25b9-4955-9fee-be080fdafbbb' — the deleted device's id from the request, a per-run value filling the template, got None)
  $.ResourceType: missing (expected 'WirelessDevice' — fixed text for this resource class, got None)
Status, error code and Message agree with AWS; only the two modeled identifying members are absent.
Model: ResourceNotFoundException { Message, ResourceId, ResourceType } @error client @httpError 404, bound to GetWirelessDevice.
Fixture/step: iot-wireless-wireless-device-lifecycle#task#12 (1 affected step).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture iot-wireless-wireless-device-lifecycle: create a wireless device, delete it, then GET /wireless-devices/{Identifier}?identifierType=WirelessDeviceId for the deleted id (step task#12).
3. Inspect the 404 body: it carries only Message. Compare against the recorded response, which also carries ResourceId (the id passed in the URI label) and ResourceType = "WirelessDevice".
