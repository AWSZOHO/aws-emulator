Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline__events.no-scaling-fleet-sends-no-size-recommendation-until-switched-to-event-based
Issue-Key: deadline__events.no-scaling-fleet-sends-no-size-recommendation-until-switched-to-event-based|_until#17|AssertionError|raise AssertionError(f"{label}: never reached; last read {value!r}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.deadline#Deadline com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# deadline__events: an event-based auto-scaling fleet publishes no fleet-size recommendation event

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFleet

## Description
Cause 1 of 1: a Deadline Cloud fleet switched to event-based auto scaling never publishes a fleet size recommendation.

AWS: recorded behavior only. A fleet whose autoScalingMode is NO_SCALING sends no recommendation; once the same fleet (or its twin) is switched to EVENT_BASED_AUTO_SCALING and work is queued, Deadline publishes a fleet-size recommendation event to EventBridge whose detail carries the recommended worker count for that fleet, so a rule on it receives a growth recommendation.

Emulator: the event-based fleet's recommendation never appears — "the event-based twin's recommendation: never reached; last read []" — so only the negative half (NO_SCALING sends nothing) is vacuously true.

Why: a customer-managed fleet that scales on Deadline's recommendation events never scales up; the consumer that provisions workers receives nothing.

Fix: the Deadline fleet auto-scaling evaluator and its EventBridge publisher (the UpdateFleet path that sets autoScalingMode and the recommendation emission).

Traces: the failing check below.

## Evidence
Expected: after switching the fleet to EVENT_BASED_AUTO_SCALING with queued work, a fleet-size recommendation event carrying a positive recommended count.
Actual: AssertionError: the event-based twin's recommendation: never reached; last read [].

## Steps to Reproduce
1. Create a Deadline farm, queue and two fleets, one NO_SCALING and one switched with UpdateFleet to EVENT_BASED_AUTO_SCALING.
2. Subscribe a queue to the Deadline fleet-size recommendation rule.
3. Submit a job so work is pending, and read the queue — no recommendation event arrives for the event-based fleet.
