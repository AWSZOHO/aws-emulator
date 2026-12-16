Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__pipes.pipes-api-destination-target-receives-the-input-template-output-not-the-record
Issue-Key: events__pipes.pipes-api-destination-target-receives-the-input-template-output-not-the-record|_inbox_bodies#34|AssertionError|assert set(found) == markers, f"the API received bodies for {sorted(found)!r}, expected {sorted(markers)!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.pipes#Pipes
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# events__pipes: a pipe whose target is an API destination delivers nothing to the endpoint

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Cause 1 of 1: an EventBridge Pipes pipe with an API destination target never calls the endpoint, so neither the input-template-shaped body nor the raw record ever arrives.

AWS: recorded behavior only. A pipe whose target is an API destination invokes the destination's endpoint once per batch, sending the InputTemplate's rendered output as the request body when a target input template is configured, and the raw record when it is not — so the receiving API observes both marked bodies.

Emulator: the receiving API observes no bodies at all ('the API received bodies for [], expected [<shaped marker>, <raw marker>]'), so the pipe performs no delivery to the API destination.

Why: a pipe fanning records out to an HTTP endpoint silently drops every record, and the input-template contract (template output, not the record) cannot be relied on.

Fix: the Pipes target dispatcher's API-destination target type (invocation of the destination endpoint and the input-template rendering applied to the request body).

Traces: the failing check below.

## Evidence
Expected: the API destination endpoint receives the input-template output for the templated pipe and the raw record for the untemplated one.
Actual: AssertionError: the API received bodies for [], expected ['ca2982d52bbb4fedbeaa6cfba6a0b7bf', 'ec076bc213284013925df05066620477'].

## Steps to Reproduce
1. Create a connection and an API destination pointing at a reachable endpoint that records request bodies.
2. CreatePipe with a source (e.g. an SQS queue) and that API destination as the target, with a TargetParameters InputTemplate, plus a second pipe without one.
3. Send records to the source and inspect the endpoint's received bodies — none arrive.
