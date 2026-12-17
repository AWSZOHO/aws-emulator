Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-cloudwatch-event-destination-dimension-limit-on-create
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-cloudwatch-event-destination-dimension-limit-on-create sesv2-configuration-set-event-destination-count-limit sesv2-event-destination-cloudwatch-dimension-count-boundary sesv2-event-destination-dimension-name-and-value-bounds
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|CreateConfigurationSetEventDestination|2xx->4xx|$
Issue-Key: sesv2|CreateConfigurationSetEventDestination|2xx->4xx|status
Issue-Related: 20261217T072917Z-sesv2-cloudwatch-event-destination-dimension-validation-is-not.md
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# SESv2 event destination dimension overflow persists and blocks the later legal create

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSetEventDestination

## Description
Three further replay clusters in which an event destination AWS refuses is not only stored but makes a subsequent, legal request fail. This issue bundles 3 causes; all three must be closed before submitting.

Cause 1 of 3 - the re-create under the same name is refused AlreadyExistsException because the refused create was stored.
AWS: Smithy CreateConfigurationSetEventDestination errors AlreadyExistsException(400), BadRequestException(400), LimitExceededException(400), NotFoundException(404). When the first create is refused for an illegal CloudWatchDestination (here 11 dimension configurations), the event-destination NAME is never taken, so creating the same name again with a legal 10-dimension destination succeeds with HTTP 200 and an empty body.
Emulator: the second create is refused HTTP 400 with {'__type': 'AlreadyExistsException', 'message': 'An event destination with name <NAME> already exists for configuration set <SET>.'} - the fixed text is 'An event destination with name <' ... '> already exists for configuration set <' ... '>.' with the event-destination name and configuration-set name taken from the request - because the illegal first create persisted the name.
Why: the client-visible failure is the opposite of AWS's: the create that AWS accepts is refused, and the create AWS refuses succeeded. A create/retry flow after a validation error can never recover.
Fix: the CreateConfigurationSetEventDestination handler - reject the illegal EventDestinationDefinition before inserting anything into state, so the name stays free (the same validator Cause 1 of the companion dimension-validation issue calls for).
Traces: sesv2-cloudwatch-event-destination-dimension-limit-on-create#task#4 (2 steps in the cluster, the second being sesv2-configuration-set-event-destination-count-limit#task#15).

Cause 2 of 3 - the 10-vs-11 dimension boundary read returns the 11-dimension destination.
AWS: at the boundary, a destination with exactly 10 dimension configurations (d00..d09) is accepted and is the only one that exists; the 11-dimension sibling is refused and absent.
Emulator: GetConfigurationSetEventDestinations returns the eleven-dimension destination in the first slot, including DimensionConfigurations[10] (d10), so the boundary is not observable at all.
Why: a client probing the documented ceiling cannot distinguish the legal 10 from the illegal 11, and dimension sets AWS caps at 10 are published.
Fix: follows from the dimension-count validation in the create handler; re-replay to confirm the stored state.
Traces: sesv2-event-destination-cloudwatch-dimension-count-boundary#task#5.

Cause 3 of 3 - destinations whose DimensionName/DefaultDimensionValue break the shape rules are read back.
AWS: Smithy's DimensionName doc states the name may contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_) or dashes (-) and no more than 255 characters; DefaultDimensionValue is constrained the same way (alphanumeric ASCII plus '_', '@', '.' and '-'). Only the destination satisfying both rules exists after the probe.
Emulator: the read returns three extra destinations - one whose DimensionName is over the length ceiling, one whose DimensionName contains a period ('team.id'), and one whose DefaultDimensionValue is over its length ceiling.
Why: a client validating its dimension naming through the API is told names AWS rejects are fine.
Fix: follows from the per-member DimensionName/DefaultDimensionValue validation in the create handler; re-replay to confirm the stored state.
Traces: sesv2-event-destination-dimension-name-and-value-bounds#task#6.

Related but not covering: open issue 20261217T070027Z-cloudwatch-sesv2-the-account-wide-aws-ses-send.md covers only the DefaultDimensionValue charset on the UPDATE path and carries none of these replay keys.

## Evidence
Replay of simparity-wire-aws-v1 (418/495 steps passed).

Cause 1 (sesv2-cloudwatch-event-destination-dimension-limit-on-create#task#4, CreateConfigurationSetEventDestination; cluster also holds sesv2-configuration-set-event-destination-count-limit#task#15): status expected 200, got 400; body expected {} (empty), got {'__type': 'AlreadyExistsException', 'message': 'An event destination with name <metrics-wide> already exists for configuration set <sim2real-probe-sesv2-d8c8d5a4>.'} - the name and set here are this run's generated values filling the message template.

Cause 2 (sesv2-event-destination-cloudwatch-dimension-count-boundary#task#5, GetConfigurationSetEventDestinations): $.EventDestinations[0] expected the 10-dimension destination (d00..d09, Enabled false, MatchingEventTypes [SEND]); got the eleven-dimension destination, and DimensionConfigurations[10] expected None, got {'DimensionName': 'd10', 'DimensionValueSource': 'MESSAGE_TAG', 'DefaultDimensionValue': 'none'}.

Cause 3 (sesv2-event-destination-dimension-name-and-value-bounds#task#6, GetConfigurationSetEventDestinations): $.EventDestinations[1] expected None, got a destination whose DimensionName is 256 'N' characters; $.EventDestinations[2] expected None, got DimensionName 'team.id'; $.EventDestinations[3] expected None, got DefaultDimensionValue of 256 'v' characters.

Smithy reference (services/service-com-amazonaws-sesv2-simpleemailservice-v2): CreateConfigurationSetEventDestination errors AlreadyExistsException/BadRequestException/LimitExceededException(400), NotFoundException(404); DimensionName doc: ASCII letters, numbers, '_' or '-' only, no more than 255 characters.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus; re-replay the fixture/steps named in Issue-Trace/Issue-Step and trace_ids.
2. Cause 1: CreateConfigurationSet, CreateConfigurationSetEventDestination with 11 dimension configurations under name N (must be refused 400 and store nothing), then CreateConfigurationSetEventDestination with 10 dimension configurations under the SAME name N - expect HTTP 200 and an empty body, not AlreadyExistsException.
3. Cause 2: create the 10-dimension destination and then the 11-dimension one, and GetConfigurationSetEventDestinations - only the 10-dimension destination may be present.
4. Cause 3: attempt creates with a DimensionName past the 255-character ceiling, a DimensionName containing a period, and a DefaultDimensionValue past its ceiling, then GetConfigurationSetEventDestinations - none of the three may be present.
