Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ses.event-destination-on-missing-configuration-set-rejected
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses|CreateConfigurationSetEventDestination|InvalidParameterValue
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: 6840d8c0ff2b6a3b739bdd0db0d74ee6bff1666a

# ses: CreateConfigurationSetEventDestination refuses the reserved CloudWatch auto-tag dimension name 'ses:configuration-set' — the colon-bearing grammar its own model documents is rejected with InvalidParameterValue

> _Note: this issue was identified against the code base at commit `6840d8c0ff2b6a3b739bdd0db0d74ee6bff1666a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSetEventDestination

## Description
REOPENS 20261217T090824Z-ses-9-net-new-causes-in-templates-cloudwatch.md: its fix left the call refused.

Cause 1 of 1: the CloudWatch DimensionName grammar on CreateConfigurationSetEventDestination refuses a colon, so a dimension name AWS accepts cannot be created against the emulator at all.

AWS: Smithy (com.amazonaws.ses#CloudWatchDimensionConfiguration.DimensionName, required) documents the name rule verbatim as "Contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), dashes (-), or colons (:)." and "Contain 256 characters or fewer." — the colon is an allowed character in the modelled grammar. The operation's modelled refusals are ConfigurationSetDoesNotExistException (awsQueryError ConfigurationSetDoesNotExist, HTTP 400), EventDestinationAlreadyExistsException, InvalidCloudWatchDestinationException (awsQueryError InvalidCloudWatchDestination, HTTP 400), InvalidFirehoseDestinationException, InvalidSNSDestinationException and LimitExceededException; there is no modelled refusal class for a well-formed dimension name. Recorded behavior: creating an event destination on an existing configuration set whose CloudWatchDestination declares DimensionName 'ses:configuration-set' with DimensionValueSource 'messageTag' and a DefaultDimensionValue succeeds with HTTP 200 and an empty body, and the matching DeleteConfigurationSetEventDestination then succeeds too — 'ses:configuration-set' is one of the reserved SES auto-tag dimension names and is accepted as sent.

Emulator: the same create is refused with HTTP 400, Code 'InvalidParameterValue' and the message 'Invalid dimension name <ses:configuration-set>: only alphanumeric ASCII characters, "_", and "-" are allowed.' In that message the fixed text is 'Invalid dimension name <' and '>: only alphanumeric ASCII characters, "_", and "-" are allowed.', and the only variable part is the DimensionName copied from the request; the emulator fills it with whatever colon-bearing name the caller sent. The refusal fires on the check's POSITIVE control — a create against a configuration set that exists and was created one call earlier — so it is not a configuration-set lookup failure but the dimension-name grammar itself. The grammar the previous fix installed (alphanumeric, '_' and '-' only) is strictly narrower than the one the model documents, which also admits ':'.

Why: a client cannot create any event destination that dimensions AWS/SES metrics by the reserved auto-tags ('ses:configuration-set', and the same family of colon-prefixed SES tag names), which is the standard way SES sending metrics are broken out per configuration set. A legal request is refused outright, so no amount of client retry or input fixing gets the destination created; the caller also sees 'InvalidParameterValue' for a request AWS answers 200. Because the create is refused, every downstream behavior of this surface is unreachable too: the check never gets to exercise the ConfigurationSetDoesNotExist refusal that create and delete must both give for an absent configuration set, nor that a refused call does not conjure the set back into existence.

Fix: the CreateConfigurationSetEventDestination handler's CloudWatch-destination dimension-name validation — widen the accepted character set to the one the member documents (ASCII letters, digits, '_', '-' and ':'), so reserved colon-bearing auto-tag names are accepted, and keep the refusal only for characters outside that set. Apply the same grammar on the delete path's lookup so a destination created with such a name can be removed.

Traces: ses.event-destination-on-missing-configuration-set-rejected.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1, service heading `### ses`).

Check ses.event-destination-on-missing-configuration-set-rejected, step 'positive control':
  ses.create_configuration_set(ConfigurationSet={'Name': <cfg>})            -> 200 OK
  ses.create_configuration_set_event_destination(
        ConfigurationSetName=<cfg>,
        EventDestination={'Name': 'dest', 'Enabled': True,
                          'MatchingEventTypes': ['send'],
                          'CloudWatchDestination': {'DimensionConfigurations': [
                              {'DimensionName': 'ses:configuration-set',
                               'DimensionValueSource': 'messageTag',
                               'DefaultDimensionValue': 'none'}]}})

Expected (recorded AWS): HTTP 200, empty CreateConfigurationSetEventDestinationResponse; the subsequent DeleteConfigurationSetEventDestination also answers 200.

Actual (emulator): botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the CreateConfigurationSetEventDestination operation: Invalid dimension name <ses:configuration-set>: only alphanumeric ASCII characters, "_", and "-" are allowed.

Model citation: com.amazonaws.ses#CloudWatchDimensionConfiguration.DimensionName documentation — "Contain only ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), dashes (-), or colons (:)." / "Contain 256 characters or fewer." The emulator's grammar omits the colon.

Relation to the prior fix: 20261217T090824Z-ses-9-net-new-causes-in-templates-cloudwatch.md Cause 6 replaced an InvalidCloudWatchDestination refusal with the InvalidParameterValue sentence now observed and narrowed the grammar to alphanumeric/_/-. That narrowing is what refuses 'ses:configuration-set'; the check above, which AWS answers 200 for, now fails on the refusal.

Blocked downstream (not separately filed, unreachable while the create is refused): the check's assertions that CreateConfigurationSetEventDestination and DeleteConfigurationSetEventDestination against a deleted configuration set both answer Code 'ConfigurationSetDoesNotExist' with message 'Configuration set <name> does not exist.' (fixed text 'Configuration set <' and '> does not exist.', variable part the ConfigurationSetName from the request), and that neither refused call recreates the set.

## Steps to Reproduce
1. Build and boot the emulator, point a botocore `ses` client at it.
2. ses.create_configuration_set(ConfigurationSet={'Name': 'cfgset-1'})  -> 200.
3. ses.create_configuration_set_event_destination(ConfigurationSetName='cfgset-1', EventDestination={'Name': 'dest', 'Enabled': True, 'MatchingEventTypes': ['send'], 'CloudWatchDestination': {'DimensionConfigurations': [{'DimensionName': 'ses:configuration-set', 'DimensionValueSource': 'messageTag', 'DefaultDimensionValue': 'none'}]}}).
   Observe HTTP 400 InvalidParameterValue 'Invalid dimension name <ses:configuration-set>: only alphanumeric ASCII characters, "_", and "-" are allowed.'; AWS answers HTTP 200 with an empty response.
4. Repeat step 3 with DimensionName 'order-campaign' (no colon) and observe it is accepted — isolating the colon as the rejected character.
5. After the fix, also delete the destination created in step 3 via ses.delete_configuration_set_event_destination(ConfigurationSetName='cfgset-1', EventDestinationName='dest') and confirm it answers 200.
6. Re-replay ses.event-destination-on-missing-configuration-set-rejected end to end; it also asserts that create and delete against a deleted configuration set answer ConfigurationSetDoesNotExist / 'Configuration set <name> does not exist.' and leave the set absent.
