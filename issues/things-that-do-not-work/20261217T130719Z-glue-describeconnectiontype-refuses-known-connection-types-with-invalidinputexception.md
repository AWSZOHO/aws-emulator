Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04 glue-connection-type-catalog
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.AuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Capabilities
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Categories
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ConnectionOptions
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ConnectionType
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Description
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.LogoUrl
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.PhysicalConnectionRequirements
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.ResourceTypes
Issue-Key: glue|DescribeConnectionType|2xx->4xx|$.Vendor
Issue-Key: glue|DescribeConnectionType|2xx->4xx|status
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.AuthenticationType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportedAuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Vendor
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AccessType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.MUNCHKIN_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.LogoUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.PhysicalConnectionRequirements
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue DescribeConnectionType refuses known connection types with InvalidInputException

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
6 causes, one shared fault: for connection types the emulator's catalogue does not carry, DescribeConnectionType answers HTTP 400 instead of HTTP 200 with the connector's metadata, and where it does answer 200 the whole top-level metadata block is the wrong one.

Cause 1 of 6: a Databricks OAUTH2 connector. AWS (recorded behavior only): HTTP 200 with `ConnectionType`, `DisplayName`, `Vendor`, `Description`, `Categories`, `Capabilities`, `LogoUrl`, `DocumentationUrl`, `ConnectionProperties`, `ConnectionOptions`, `ResourceTypes`, `PhysicalConnectionRequirements` and an `AuthenticationConfiguration` whose OAuth2Properties carry the connector's TokenUrl/Scope/USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET definitions. Emulator: HTTP 400 - every one of those members is absent. Why: a client cannot discover or configure the connector at all, and the failure is a hard error rather than a missing-field it could work around. Fix: the connection-type catalogue backing DescribeConnectionType. Traces: glue-catalog-describe-connection-type-01#task#13.

Cause 2 of 6: a Databricks Iceberg REST Catalog connector (OAUTH2 + CUSTOM bearer token). Same 200 -> 400. Traces: glue-catalog-describe-connection-type-01#task#14 (cluster also covers glue-catalog-describe-connection-type-01#task#36, glue-catalog-describe-connection-type-04#task#34 and #task#45).

Cause 3 of 6: an IAM-authenticated, Athena-capable connector served 200 but with another connector's identity: `Description`, `DisplayName`, `Vendor`, `Categories[0]`, `Capabilities.SupportedAuthenticationTypes`, `Capabilities.SupportedComputeEnvironments[0]` and `AuthenticationConfiguration.AuthenticationType.AllowedValues` all differ from the recording, and `AthenaConnectionProperties` is absent. Traces: glue-catalog-describe-connection-type-01#task#12.

Cause 4 of 6: MARKETO - 200 with the generic template; the connector's TokenUrl DefaultValue/Validations, Prompt, AccessType, MUNCHKIN_ID/INSTANCE_URL connection properties, `Description`, `DisplayName` and `LogoUrl` all diverge. Traces: glue-catalog-describe-connection-type-01#task#43.

Cause 5 of 6: ZOOM - same, with the connector's AuthorizationCodeUrl DefaultValue and Validations and its `Description` absent or generic. Traces: glue-catalog-describe-connection-type-04#task#49.

Cause 6 of 6: the catalogue cross-check - DescribeConnectionType for the first catalogue entry returns an `AuthenticationConfiguration`, `ConnectionOptions`, `ConnectionProperties` and `PhysicalConnectionRequirements` that do not match the recorded connector definition. Traces: glue-connection-type-catalog#task#2.

The open issue 20261216T225108Z-glue-secretsmanager-glue-connection-type-catalog-is-missing-the-saas.md is adjacent but does not carry these replay keys.

## Evidence
Expected: HTTP 200 with the connector's full metadata block (AuthenticationConfiguration, Capabilities, Categories, ConnectionOptions, ConnectionProperties, ConnectionType, Description, DisplayName, DocumentationUrl, LogoUrl, PhysicalConnectionRequirements, ResourceTypes, Vendor).
Actual: HTTP 400 with all of those absent (causes 1-2), or HTTP 200 whose identity and property members belong to a different/generic connector (causes 3-6).

## Steps to Reproduce
Replay glue-catalog-describe-connection-type-01 step task#13 and the listed steps: call DescribeConnectionType for each of these ConnectionTypes and compare the status and the top-level members against the recording.
