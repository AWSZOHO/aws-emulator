Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-create-configuration-template-option-resource-name-length-limit
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-create-configuration-template-option-resource-name-length-limit
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|CreateConfigurationTemplate|4xx->2xx|$.ErrorResponse
Issue-Key: elasticbeanstalk|CreateConfigurationTemplate|4xx->2xx|status
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|4xx->2xx|$.ErrorResponse
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# Configuration-template operations answer 200 where AWS rejects with InvalidParameterValue

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationTemplate

## Description
2 causes sharing one fault: two configuration-template paths that AWS rejects with HTTP 400 / InvalidParameterValue are accepted by the emulator with HTTP 200 and no ErrorResponse at all, so a failing call silently looks like a success.

Cause 1 of 2 — CreateConfigurationTemplate accepts an over-long scheduled-action ResourceName.
AWS: Smithy: CreateConfigurationTemplate.OptionSettings targets ConfigurationOptionSettingsList, whose ConfigurationOptionSetting.ResourceName carries @length min 1 max 256; the operation's modelled errors are InsufficientPrivilegesException, TooManyBucketsException and TooManyConfigurationTemplatesException, so this rejection is the service-common InvalidParameterValue. Recorded behavior: HTTP 400 with Error.Type='Sender', Error.Code='InvalidParameterValue' and Error.Message "The scheduled action name <resourceName> exceeds maximum allowed length of 255." — fixed text "The scheduled action name " and " exceeds maximum allowed length of 255.", with <resourceName> taken verbatim from the offending OptionSettings member's ResourceName. Note the service limit in the message is 255, one below the shape's modelled 256.
Emulator: HTTP 200 with the ConfigurationSettingsDescription body and no ErrorResponse member; the template is created with the over-long ResourceName.
Why: a client that supplies an over-long time-based-scaling resource name believes the template was created and proceeds to deploy from it; the error surfaces nowhere, and the state now holds a template AWS would never have accepted, so every later read of it diverges too.
Fix: the CreateConfigurationTemplate handler's validation of OptionSettings[].ResourceName (255-character service limit) before the template is written to state.
Traces: elasticbeanstalk-create-configuration-template-option-resource-name-length-limit#task#5.

Cause 2 of 2 — DescribeConfigurationSettings does not report a missing configuration template.
AWS: Smithy: DescribeConfigurationSettings takes ApplicationName (@required) and TemplateName and declares only TooManyBucketsException, so an unknown template is the service-common InvalidParameterValue. Recorded behavior: HTTP 400 with Error.Type='Sender', Error.Code='InvalidParameterValue' and Error.Message "No Configuration Template named '<applicationName>/<templateName>' found." — fixed text "No Configuration Template named '" and "' found.", with the application name and template name from the request joined by '/'.
Emulator: HTTP 200 with a ConfigurationSettings body and no ErrorResponse — a template that does not exist reads back as if it did.
Why: a caller cannot distinguish "template absent" from "template present", so existence checks and the create-if-missing pattern both break; worse, the 200 carries a settings list that was never configured, so a caller may deploy from a non-existent template.
Fix: the DescribeConfigurationSettings handler's template lookup — resolve ApplicationName/TemplateName against configuration state and raise InvalidParameterValue when absent.
Traces: elasticbeanstalk-create-configuration-template-option-resource-name-length-limit#task#8.

## Evidence
Cause 1 — expected HTTP 400 with $.ErrorResponse {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': 'The scheduled action name <256+ char name> exceeds maximum allowed length of 255.'}, 'RequestId': <not asserted>}; actual HTTP 200 and $.ErrorResponse missing (got None).
Cause 2 — expected HTTP 400 with $.ErrorResponse {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': "No Configuration Template named '<app>/<template>' found."}}; actual HTTP 200 and $.ErrorResponse missing (got None).
Smithy: ConfigurationOptionSetting.ResourceName @length min 1 max 256; CreateConfigurationTemplate errors = [InsufficientPrivilegesException(403), TooManyBucketsException(400), TooManyConfigurationTemplatesException(400)]; DescribeConfigurationSettings errors = [TooManyBucketsException(400)] with ApplicationName @required.

## Steps to Reproduce
1. Replay elasticbeanstalk-create-configuration-template-option-resource-name-length-limit step task#5 — CreateConfigurationTemplate with an OptionSettings entry whose ResourceName exceeds 255 characters; the emulator returns 200 instead of 400 InvalidParameterValue "The scheduled action name <name> exceeds maximum allowed length of 255.".
2. Replay the same fixture's step task#8 — DescribeConfigurationSettings for an ApplicationName/TemplateName pair that was never created; the emulator returns 200 instead of 400 InvalidParameterValue "No Configuration Template named '<app>/<template>' found.".
