Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-session-resume-then-terminate-on-own-node
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-session-resume-then-terminate-on-own-node
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|StartSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|ResumeSession|2xx->2xx|$.StreamUrl
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d0db5af99de2d11fba2310abe28cfc001ee0ed7b

# Session Manager StreamUrl is not AWS's data-channel URL and names a port the emulator does not serve

> _Note: this issue was identified against the code base at commit `d0db5af99de2d11fba2310abe28cfc001ee0ed7b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
StartSession and ResumeSession both return a StreamUrl that does not have the form AWS documents for the Session Manager data channel, and the authority it carries is not the authority the emulator actually serves the data channel on. TWO causes are bundled here (the two operations that mint the URL); both are status 200 -> 200 shape divergences on $.StreamUrl.

Related open issue that does NOT cover these steps (the replay reports owned_by empty for both): 20261117T140330Z-ec2-ssm-the-session-manager-data-channel-is.md, which records that a WebSocket handshake to the returned StreamUrl is answered 404 UnknownService. That issue is about what happens at the far end of the URL; these two causes are about the URL the API hands out in the first place.

--- Cause 1 of 2: StartSession's StreamUrl ---
AWS: StartSessionResponse.StreamUrl is documented in the model as 'A URL back to SSM Agent on the managed node that the Session Manager client uses to send commands and receive output from the node. Format: wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)', where <session-id> 'represents the ID of a Session Manager session'. Smithy: com.amazonaws.ssm#StartSessionResponse members SessionId (length 1..96), TokenValue (length 0..300), StreamUrl. So the requirement is the URL's form: the wss scheme, an authority that actually serves the data channel, the fixed path prefix /v1/data-channel/, the path segment equal to the SessionId this same response returns, and the stream query parameter.
Emulator: returns a StreamUrl whose authority is a bare loopback host and a port that is not the port the emulator serves on (the replay reached the emulator's data listener on a different port than the one this URL names), and whose data-channel path segment is an 'emulator-<uuid>' token rather than the response's own SessionId. The replay reports $.StreamUrl as a value_mismatch against the shaped assertion, i.e. the URL does not match the expected form at all.
Why: a Session Manager client takes StreamUrl verbatim and opens a WebSocket to it; because the authority names a port nothing is listening on, the handshake cannot reach the emulator it just called, and because the path segment is not the SessionId, a client that correlates the data channel back to the session it started (or that re-derives the URL from SessionId) matches nothing. The session API answers 200 while the session is unusable.
Fix: the StartSession handler's StreamUrl construction in the ssm service crate - the authority must be the endpoint the request arrived on (the one the data channel is actually served from) and the data-channel path segment must be the SessionId returned alongside it. The concrete host, port and uuid in the recording are per-environment values and must not be asserted literally.
Traces: ssm-session-resume-then-terminate-on-own-node#task#15.

--- Cause 2 of 2: ResumeSession's StreamUrl ---
AWS: ResumeSessionResponse.StreamUrl has the same documented form and names the resumed session's SessionId.
Emulator: returns exactly the same malformed URL as StartSession did - same loopback authority on the unserved port and the same 'emulator-<uuid>' path segment rather than the resumed SessionId. The replay reports $.StreamUrl as a value_mismatch against the shaped assertion.
Why: resuming a session is the path a client takes after a dropped connection; it gets back a URL it cannot connect to, so a disconnected session can never be re-attached.
Fix: the ResumeSession handler's StreamUrl construction - same rule as cause 1, and both handlers should share one URL builder so they cannot drift.
Traces: ssm-session-resume-then-terminate-on-own-node#task#16.

## Evidence
Both causes are status 200 -> 200 body mismatches from the wire replay of trace set simparity-wire-aws-v1. The replay's emulator_detail records that the accepting data listener was on port 45879, while the StreamUrl handed out names port 39121.

Cause 1 - ssm-session-resume-then-terminate-on-own-node#task#15, StartSession: $.StreamUrl value_mismatch - expected '<shaped-not-asserted>' (the documented wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output) form), got 'wss://127.0.0.1:39121/v1/data-channel/emulator-a8dc86da-a19d-4ee5-ab66-000d24ae2f6d?stream=input'.

Cause 2 - ssm-session-resume-then-terminate-on-own-node#task#16, ResumeSession: $.StreamUrl value_mismatch - expected '<shaped-not-asserted>', got the identical 'wss://127.0.0.1:39121/v1/data-channel/emulator-a8dc86da-a19d-4ee5-ab66-000d24ae2f6d?stream=input'.

The host, port and uuid quoted above are this run's values; the divergence is that the authority is not the one the emulator serves the data channel on and the path segment is not the response's SessionId.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture ssm-session-resume-then-terminate-on-own-node.
3. Cause 1, step task#15: call StartSession on the managed node and compare the returned $.StreamUrl against the documented form - its authority is a loopback host:port that is not the endpoint the call was made to, and its /v1/data-channel/ segment is an 'emulator-<uuid>' token rather than the SessionId returned in the same response.
4. Cause 2, step task#16: call ResumeSession for that session and compare $.StreamUrl the same way - it is the same malformed URL and does not name the resumed SessionId.
