Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-configuration-template-lifecycle-and-validation
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-configuration-template-lifecycle-and-validation elasticbeanstalk-create-configuration-template-option-resource-name-length-limit elasticbeanstalk-update-configuration-template-options-to-remove-resource-name-length-limit elasticbeanstalk-environment-create-option-setting-reflected
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*]
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*]
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].Value
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].Namespace
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource.Identifier
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource.Origin
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].ResourceName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].Namespace
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].OptionName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].ResourceName
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# DescribeConfigurationSettings returns a generic option set that omits the platform and request derived settings

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationSettings

## Description
4 causes sharing one fault: DescribeConfigurationSettings serves a fixed, platform-independent option-setting list instead of the settings actually resolved for the named template/environment. Whole namespaces AWS returns are absent, caller-supplied OptionSettings are not reflected, and ResourceName-scoped options are dropped, so both ConfigurationSettings.member.OptionSettings and .OptionSettingDetails diverge wholesale.

AWS (all four causes): Smithy: DescribeConfigurationSettings takes ApplicationName (@required), TemplateName and EnvironmentName and returns ConfigurationSettingsDescriptionList; each ConfigurationOptionSetting carries Namespace, OptionName, Value and an optional ResourceName (@length 1..256), and the response's OptionSettingDetails additionally carries OptionSource {Origin, Identifier}. Recorded behavior shows the returned set is derived from the environment's/template's solution stack plus the options supplied on Create/Update, with OptionSource.Origin='API' for options the caller supplied and 'Service' for platform defaults, and the same ResourceName the caller specified carried through on resource-scoped options.
Emulator (all four causes): a single canned list rooted in aws:cloudformation:template:parameter / aws:ec2:instances / aws:ec2:vpc, with no aws:elb:listener:80, no aws:elb:policies and no aws:autoscaling:scheduledaction entries, every ResourceName absent, and OptionSource left as the empty string where AWS reports {Origin:'API', Identifier:'API'}.
Why (all four causes): a client reading back configuration to verify a deploy — the standard confirm-after-write pattern, and what the CLI's `eb config` does — never sees the options it just set, cannot discover the listener/SSL namespace it must write to, and cannot tell a service default from an explicit override because OptionSource is blank. Any drift detection or idempotent-apply loop built on this read loops forever or reports spurious drift.
Fix (all four causes): the DescribeConfigurationSettings handler plus the configuration state it reads — the option set must be materialised per application/template/environment from the solution stack's option catalog merged with the recorded OptionSettings, rather than returned from a static table.

Cause 1 of 4: a template created against a web-server solution stack omits the load-balancer namespaces. Expected OptionSettingDetails entries in aws:elb:listener:80 (SSLCertificateId, ListenerProtocol, InstanceProtocol, InstancePort with ResourceName 'AWSEBLoadBalancer') and aws:elb:policies; the emulator returns aws:ec2:instances / aws:ec2:vpc entries at those positions. Traces: elasticbeanstalk-configuration-template-lifecycle-and-validation#task#6 (cluster also covers task#9).

Cause 2 of 4: ResourceName-scoped aws:autoscaling:scheduledaction options supplied to CreateConfigurationTemplate are not returned. Expected OptionSettingDetails[0..6] in namespace aws:autoscaling:scheduledaction with the caller's ResourceName and OptionNames MinSize/MaxSize/DesiredCapacity/Recurrence; the emulator returns aws:cloudformation:template:parameter entries and no ResourceName at all. Traces: elasticbeanstalk-create-configuration-template-option-resource-name-length-limit#task#7 (cluster also covers elasticbeanstalk-update-configuration-template-options-to-remove-resource-name-length-limit#task#6).

Cause 3 of 4: options supplied to CreateEnvironment are not reflected in the environment's settings. Expected OptionSettingDetails entries aws:elasticbeanstalk:application:environment/SPRING_PROFILES_ACTIVE with OptionSource {Origin:'API', Identifier:'API'} and aws:elasticbeanstalk:container:python/NumThreads; the emulator returns aws:cloudformation:template:parameter/StaticFiles with OptionSource ''. Traces: elasticbeanstalk-environment-create-option-setting-reflected#task#5.

Cause 4 of 4: after UpdateConfigurationTemplate with OptionsToRemove, the surviving aws:autoscaling:scheduledaction options are still absent from the read-back. Expected OptionSettingDetails[0..6] in aws:autoscaling:scheduledaction with the caller's ResourceName; the emulator returns the same canned aws:cloudformation:template:parameter list. Traces: elasticbeanstalk-update-configuration-template-options-to-remove-resource-name-length-limit#task#9.

## Evidence
All four clusters are HTTP 200 vs 200 with body divergences only.
Cause 1 — $.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[45]: expected {'Namespace':'aws:elb:listener:80','ResourceName':'AWSEBLoadBalancer','OptionName':'SSLCertificateId','OptionSource':''}, got {'Namespace':'aws:ec2:instances','OptionName':'SpotFleetOnDemandAboveBasePercentage','OptionSource':''}; member[48] expected aws:elb:listener:80/ListenerProtocol, got aws:ec2:instances/SupportedArchitectures; member[51]/[52] expected aws:elb:listener:80 InstanceProtocol/InstancePort, got aws:ec2:vpc ELBScheme/ELBSubnets; member[55] expected aws:elb:policies. Divergence spans ~70 OptionSettings/OptionSettingDetails paths.
Cause 2 — OptionSettingDetails.member[0] expected {'Namespace':'aws:autoscaling:scheduledaction','ResourceName':'<caller resource name>','OptionName':'MinSize','OptionSource':{'Identifier':'Service','Origin':'Service'}}, got {'Namespace':'aws:cloudformation:template:parameter','OptionName':'InstanceTypeFamily',...}; member[1] expected Recurrence, got StaticFiles; member[2] expected DesiredCapacity.
Cause 3 — OptionSettingDetails.member[1].Namespace expected 'aws:elasticbeanstalk:application:environment', got 'aws:cloudformation:template:parameter'; member[1].OptionName expected 'SPRING_PROFILES_ACTIVE', got 'StaticFiles'; member[1].OptionSource expected {'Identifier':'API','Origin':'API'}, got ''; member[2] expected aws:elasticbeanstalk:container:python/NumThreads, got aws:cloudformation:template:parameter/EnvironmentVariables.
Cause 4 — OptionSettingDetails.member[0..2] expected aws:autoscaling:scheduledaction MinSize/Recurrence/MaxSize with the caller's ResourceName, got aws:cloudformation:template:parameter InstanceTypeFamily/StaticFiles/....
Smithy: ConfigurationOptionSetting{ResourceName @length 1..256, Namespace, OptionName, Value}; DescribeConfigurationSettings input {ApplicationName @required, TemplateName, EnvironmentName}.
Related open issue (does not cover these steps): 20261124T160907Z-cloudformation-elasticbeanstalk-elastic-beanstalk-option-catalog-omits-aws-autoscaling-launchconfiguration.md covers one missing launchconfiguration option only.

## Steps to Reproduce
1. Replay elasticbeanstalk-configuration-template-lifecycle-and-validation step task#6 — create a configuration template on a web-server solution stack, then DescribeConfigurationSettings; look for any aws:elb:listener:80 / aws:elb:policies entry.
2. Replay elasticbeanstalk-create-configuration-template-option-resource-name-length-limit step task#7 — CreateConfigurationTemplate with aws:autoscaling:scheduledaction OptionSettings carrying a ResourceName, then DescribeConfigurationSettings; the scheduled-action options and their ResourceName are absent.
3. Replay elasticbeanstalk-environment-create-option-setting-reflected step task#5 — CreateEnvironment with OptionSettings aws:elasticbeanstalk:application:environment/SPRING_PROFILES_ACTIVE, then DescribeConfigurationSettings for that environment; the option is absent and OptionSource is '' rather than {Origin:'API',Identifier:'API'}.
4. Replay elasticbeanstalk-update-configuration-template-options-to-remove-resource-name-length-limit step task#9 — same read-back after UpdateConfigurationTemplate with OptionsToRemove.
