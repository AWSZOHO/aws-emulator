Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.API_KEY
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.APPLICATION_KEY
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ROLE_ARN.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.BasicAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DATABASE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.collection.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.database.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.database.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.database.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.database.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitioner
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionKey
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.partitionerOptions.partitionSizeMB
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.CONNECTION_URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionPropertyNameOverrides.JDBC_ENFORCE_SSL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.SupportedAuthenticationTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.input.tableName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.splits
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.read.percent
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.write.percent
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.REGION
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.ConditionallyRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.JWT_TOKEN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UseAWSManagedClientApplication
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuthScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SHORT_CODE
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuth2GrantType.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.query.Required
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 37838d1d7c19bfe5900471b47dd8b6091afd3f83

# DescribeConnectionType returns a generic property catalog instead of each connector's metadata

> _Note: this issue was identified against the code base at commit `37838d1d7c19bfe5900471b47dd8b6091afd3f83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Cause 1 of 1 (one root cause, reproduced on 59 net-new clusters across the glue-catalog-describe-connection-type-01..04 fixtures -- one cluster per connector type described).

AWS: Smithy -- DescribeConnectionType takes a @required ConnectionType (NameString, @length 1..255) and returns ConnectionType, Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration, ComputeEnvironmentConfigurations, PhysicalConnectionRequirements, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and RestConfiguration; the property maps target PropertiesMap, so every entry is a full Property (DataType, Description, DisplayName, Name, Order, Phase, PropertyType/PropertyTypes, Required, AllowedValues, DefaultValue, DataOperationScopes, Validations, ...). The recordings show AWS serves a DISTINCT, connector-specific catalog per ConnectionType: per-connector prose ("Select the Datadog API version.", "Your Dynatrace instance's REST API token.", "SalesforceCommerceCloud Production token URL."), per-connector AllowedValues and DefaultValue (API_VERSION v1/v2 with a default, the Salesforce Production/Sandbox authorization-code URLs, the FacebookAds v17.0..v21.0 dialog URLs), connector-specific property names (API_KEY, APPLICATION_KEY, apiToken, apiKey, INSTANCE_URL, SUBDOMAIN, ORGANIZATION_ID, SHORT_CODE, SITE_ID, PARDOT_BUSINESS_UNIT_ID), the AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties maps and the ATHENA/SPARK entries of ComputeEnvironmentConfigurations, plus Capabilities.SupportsResourceRetrieval / SupportsCatalogFederation / SupportedComputeEnvironments and the SecretArn validation pattern ^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):secretsmanager:[\\w\\d-]*:\\d{0,12}:secret:[\\w\\d-]*\\/?[\\w\\d-]*)(\\/.*)?.*$.

Emulator: HTTP 200 (the status is right) but the body is one generic template reused for every ConnectionType. Connector-specific entries are absent (AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties, ComputeEnvironmentConfigurations.ATHENA, CustomAuthenticationProperties.*, the OAuth2 ACCESS_TOKEN / REFRESH_TOKEN / Prompt / USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET / AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID members, AllowedValues, DefaultValue, DataOperationScopes, Validations, Capabilities.SupportsResourceRetrieval are all returned as None/missing); where a value is present it is generic boilerplate rather than the connector's ("The version of the data source's API the entity is read through." for every API_VERSION, "The scopes the access token is requested with, as the provider names them." for every Scope, "Select your datastore entity" for every ENTITY_NAME, 'Authorization Code Url' / 'Token Url' instead of 'Authorization Code URL' / 'Token URL', 'AWS Secret' instead of 'AWS Secret Manager ARN', PropertyType READ_ONLY where AWS says USER_INPUT, Required false where AWS says true, AuthenticationType AllowedValues naming BASIC where the connector is CUSTOM). The SecretArn validation pattern also carries an extra `|aws-iso-e` partition and its Validations[0].Description drops the trailing period.

Why: DescribeConnectionType is the discovery call a console or a connector-configuring client makes to learn which properties to collect, which are secret, which are required, what their allowed values and defaults are, and how to validate them. Against the emulator every connector looks identical and under-specified: required properties are reported optional, secrets are reported READ_ONLY, enumerated options and defaults vanish, and the Athena/Spark/Python compute surfaces disappear. A client built against this cannot construct a valid CreateConnection payload for any SaaS connector, and the mismatched SecretArn regex makes it accept ARNs AWS would reject.

Fix: the DescribeConnectionType handler and the static connection-type catalog it reads in the glue service crate -- the catalog needs a real per-ConnectionType entry (properties, options, auth configuration, capabilities and compute-environment configurations) instead of one shared template, and the shared bits (SecretArn pattern and its Validations description, the 'URL' casing, the 'AWS Secret Manager ARN' display name) need to match AWS.

Traces: representative glue-catalog-describe-connection-type-01#task#15; the same cause reproduces on glue-catalog-describe-connection-type-01#task#16 and #task#19..#task#26 and glue-catalog-describe-connection-type-04#task#22..#task#26 (all listed in trace_ids), and on the remaining DescribeConnectionType steps of glue-catalog-describe-connection-type-01 through -04.

Related open issues, neither of which owns any of these replay keys (every cluster came back with an empty owned_by and stub_path): 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md and 20261216T225108Z-glue-secretsmanager-glue-connection-type-catalog-is-missing-the-saas.md.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 59 net-new DescribeConnectionType clusters, all expected 200 / actual 200 with large body diffs. Examples:

- glue-catalog-describe-connection-type-01#task#15: `$.AuthenticationConfiguration.CustomAuthenticationProperties.API_KEY` missing (expected the full Property for the Datadog API key, got None); `$.ConnectionOptions.API_VERSION.AllowedValues` missing (expected the v1/v2 entries, got None); `$.ConnectionOptions.API_VERSION.DefaultValue` missing (expected 'v2'); `$.ConnectionOptions.API_VERSION.Description` value_mismatch (expected 'Select the Datadog API version.', got "The version of the data source's API the entity is read through."); `$.Capabilities.SupportsResourceRetrieval` missing (expected False); `$.AuthenticationConfiguration.SecretArn.Validations[0].Patterns[0]` value_mismatch (expected the 4-partition pattern, got the same pattern with '|aws-iso-e' added); `$.AuthenticationConfiguration.SecretArn.Validations[0].Description` value_mismatch ('Entry must be in IAM ARN format.' vs 'Entry must be in IAM ARN format').
- glue-catalog-describe-connection-type-01#task#16 / #task#22: `$.AthenaConnectionProperties`, `$.PythonConnectionProperties`, `$.SparkConnectionProperties`, `$.ComputeEnvironmentConfigurations.ATHENA` all missing; `$.Capabilities.SupportedComputeEnvironments[1]` missing (expected 'ATHENA'); `$.Capabilities.SupportsCatalogFederation` missing.
- glue-catalog-describe-connection-type-01#task#20 / #task#24 / #task#25: `$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DisplayName` value_mismatch ('Authorization Code URL' vs 'Authorization Code Url'); `.PropertyType` value_mismatch ('USER_INPUT' vs 'READ_ONLY'); `.AllowedValues` and `.DefaultValue` missing; `$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET`, `.ACCESS_TOKEN`, `.REFRESH_TOKEN`, `.Prompt` missing.
- glue-catalog-describe-connection-type-01#task#23 / #task#26: `$.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value` value_mismatch (expected 'CUSTOM', got 'BASIC'); `$.AuthenticationConfiguration.CustomAuthenticationProperties` missing; `$.ConnectionOptions.API_VERSION.Required` value_mismatch (expected True, got False); `$.AuthenticationConfiguration.SecretArn.DisplayName` value_mismatch ('AWS Secret Manager ARN' vs 'AWS Secret').
- glue-catalog-describe-connection-type-04#task#22..#task#26 (Salesforce, SalesforceCommerceCloud, SalesforceMarketingCloud, Salesforce Pardot and a JDBC-style connector): the same shape -- connector-specific ConnectionProperties (INSTANCE_URL, SUBDOMAIN, ORGANIZATION_ID, SHORT_CODE, SITE_ID, PARDOT_BUSINESS_UNIT_ID), OAuth2 token/authorization URLs with their AllowedValues and Validations, and the ATHENA/SPARK compute-environment configurations are all missing.

The connector names, URLs and property descriptions quoted above are the recorded per-connector catalog; the requirement is that each ConnectionType is answered with its own catalog, not that these exact strings appear for some other connector.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue DescribeConnectionType with ConnectionType 'DATADOG' (then 'DYNATRACE', 'FACEBOOKADS', 'SALESFORCE', 'SALESFORCEMARKETINGCLOUD', 'DYNAMODB', 'ATHENA'-capable JDBC types, ...).
3. Compare the 200 body against the recorded one: for every connector the emulator returns the same generic ConnectionOptions/AuthenticationConfiguration template -- API_VERSION with no AllowedValues/DefaultValue and a boilerplate Description, no CustomAuthenticationProperties, no OAuth2 ACCESS_TOKEN/REFRESH_TOKEN/Prompt/USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET, no AthenaConnectionProperties/PythonConnectionProperties/SparkConnectionProperties, no ComputeEnvironmentConfigurations.ATHENA, Capabilities.SupportsResourceRetrieval absent, 'Authorization Code Url'/'Token Url' casing, 'AWS Secret' display name, and a SecretArn pattern carrying an extra '|aws-iso-e' partition.
4. Equivalent replay: replay_wire_corpus and inspect glue-catalog-describe-connection-type-01#task#15 (representative) plus the other DescribeConnectionType steps of glue-catalog-describe-connection-type-01..04 listed in trace_ids.
