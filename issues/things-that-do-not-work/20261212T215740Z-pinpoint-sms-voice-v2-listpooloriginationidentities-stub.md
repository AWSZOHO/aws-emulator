Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pinpoint-sms-voice-v2.create-pool-same-client-token-returns-the-first-pool
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2|ListPoolOriginationIdentities|NotImplemented
Issue-Finder-Service: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Trace-Services: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Commit: 6e6f2c0692356e0613bb74ead54f14900d453ac2

# Implement pinpoint-sms-voice-v2 ListPoolOriginationIdentities: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `6e6f2c0692356e0613bb74ead54f14900d453ac2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPoolOriginationIdentities

## Description
`ListPoolOriginationIdentities` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/ops/list_pool_origination_identities.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListPoolOriginationIdentities` call, so each one unblocks only when `ListPoolOriginationIdentities` works: `pinpoint-sms-voice-v2.create-pool-same-client-token-returns-the-first-pool`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/ops/list_pool_origination_identities.rs`. Replaying the corpus, the emulator refused the `ListPoolOriginationIdentities` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListPoolOriginationIdentities operation: operation ListPoolOriginationIdentities is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the pinpoint-sms-voice-v2 emulator
Call ListPoolOriginationIdentities and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
