Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#61
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.REALM_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.REALM_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.REALM_ID.Name
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.REALM_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.REALM_ID.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.api_key.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.api_key.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.api_key.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.Accept
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectorAuthenticationConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.RestConfiguration
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.AcceptVersion
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.access_token.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.access_token.Format
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.access_token.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.access_token.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.anthropicVersion
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.PropertyLocation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.PropertyType
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-3-per-connector.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1f25824a2a7a74f6c6c6a4cfc7efaeedde874497

# Glue DescribeConnectionType set C: QuickBooks, Adyen, Urban Airship, Amplitude and Anthropic connectors answered from one shared template

> _Note: this issue was identified against the code base at commit `1f25824a2a7a74f6c6c6a4cfc7efaeedde874497`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
DescribeConnectionType is a catalog read: for each ConnectionType it returns that connector's OWN property catalogue (ConnectionProperties / ConnectionOptions / AuthenticationConfiguration / Categories / RestConfiguration), with per-connector display names, descriptions, defaults, allowed values, required flags, property locations and validation patterns. The emulator instead answers every connector from one generic template, so the per-connector catalogue is lost. HTTP status is 200 in every case; only the body diverges. Six distinct connector entries diverge here, each a separate cause.

Smithy: DescribeConnectionType input ConnectionType @required NameString (@length 1..255); output members ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements / AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties : PropertiesMap, AuthenticationConfiguration : AuthConfiguration, ComputeEnvironmentConfigurations : ComputeEnvironmentConfigurationMap, RestConfiguration. The model does not fix the per-connector CONTENT of those maps, so the requirement is recorded behavior only: each connector's recorded property catalogue.

Cause 1 of 6: fixture glue-catalog-describe-connection-type-01, step task#61 (QuickBooks-style OAuth2 connector).
  AWS: recorded behavior only — the OAuth2Properties carry connector-specific prose and flags: AuthorizationCodeUrl.Description 'Select an authentication code URL to access QuickBooks instance.', Scope.DisplayName 'Scope', USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description 'Enter the ClientSecret of your QuickBooks connected app.' with Required true, ACCESS_TOKEN carrying ConditionallyRequired bound to OAuth2GrantType AUTHORIZATION_CODE, TokenUrl.Phase 'CONNECTION_CREATION'.
  Emulator: serves the generic template text instead — AuthorizationCodeUrl.Description "The URL of the provider's authorization server the user is sent to, to issue an authorization code for the AUTHORIZATION_CODE grant.", Scope.DisplayName 'OAuth Scopes', the client-secret property Required false, ACCESS_TOKEN.ConditionallyRequired absent (None), TokenUrl.Phase 'AUTHENTICATION'.
  Why: a client that drives a connection-creation UI or validates user input off this catalogue prompts for the wrong fields, treats a required secret as optional and runs the wrong OAuth phase ordering.
  Fix: DescribeConnectionType's handler/state — the per-connector connection-type catalogue it reads from, not the response serializer.
  Traces: glue-catalog-describe-connection-type-01#task#61.

Cause 2 of 6: fixture glue-catalog-describe-connection-type-01, step task#64 (Adyen-style REST connector).
  AWS: recorded behavior only — Categories[0] 'REST'; CustomAuthenticationProperties.api_key carries DisplayName 'api_key', KeyOverride 'X-API-Key' and PropertyLocation 'HEADER'; ConnectionProperties.Accept exists (DefaultValue 'application/json', PropertyLocation 'HEADER', PropertyType 'READ_ONLY', Required true); ConnectionProperties.URL is Required true with AllowedValues enumerating the connector's management endpoints and a url-format Validation; SecretArn.DisplayName 'AWS Secret' with Validations[0].Description 'Entry must be in IAM ARN format' and a secretsmanager ARN pattern whose partition alternation includes aws-iso-e.
  Emulator: Categories[0] 'SAAS'; api_key.DisplayName 'API key' with KeyOverride and PropertyLocation absent; ConnectionProperties.Accept absent; URL Required false, no AllowedValues, Description 'baseUrl to be used for connecting to the REST Connection type.', no Validations; SecretArn.DisplayName 'AWS Secret Manager ARN', Validation description with a trailing period and an ARN pattern missing the aws-iso-e partition.
  Why: a client cannot tell a REST connector from a SaaS one, loses the header key the credential must be sent under, and accepts secret ARNs the real validation pattern set covers differently.
  Fix: DescribeConnectionType's handler/state (per-connector catalogue).
  Traces: glue-catalog-describe-connection-type-01#task#64.

Cause 3 of 6: fixture glue-catalog-describe-connection-type-01, step task#65 (Urban Airship-style REST connector).
  AWS: recorded behavior only — CustomAuthenticationProperties.AcceptVersion exists (KeyOverride 'Accept', PropertyLocation 'HEADER', PropertyType 'READ_ONLY', Required true, a connector-specific DefaultValue); access_token carries DisplayName 'access_token', Format 'Bearer {value}', KeyOverride 'Authorization', PropertyLocation 'HEADER'; Categories[0] 'REST'; URL Required true with AllowedValues and a url Validation.
  Emulator: AcceptVersion absent; access_token.DisplayName 'access token' with Format, KeyOverride and PropertyLocation all absent; Categories[0] 'SAAS'; URL without AllowedValues or Validations and the same generic SecretArn block as Cause 2.
  Why: the credential is described without the header name and 'Bearer {value}' envelope it must be sent in, so a client built off the catalogue constructs an unusable connection.
  Fix: DescribeConnectionType's handler/state (per-connector catalogue).
  Traces: glue-catalog-describe-connection-type-01#task#65.

Cause 4 of 6: fixture glue-catalog-describe-connection-type-01, step task#66 (Amplitude-style basic-auth REST connector).
  AWS: recorded behavior only — BasicAuthenticationProperties.USERNAME.DisplayName 'USERNAME' and PASSWORD.DisplayName 'PASSWORD'; Categories[0] 'REST'; ConnectionProperties.URL DisplayName 'Url', Description 'Url to be used for connecting to the REST Connection type.', Required true, AllowedValues listing the connector's regional endpoints and Validations[0].Description 'Entry must be in valid url format'.
  Emulator: DisplayName 'Username'/'Password'; Categories[0] 'SAAS'; URL DisplayName 'URL', Description 'baseUrl to be used for connecting to the REST Connection type.', Required false, no AllowedValues, no Validations.
  Why: the regional endpoint choices the connector actually supports are not discoverable and a mandatory URL reads as optional.
  Fix: DescribeConnectionType's handler/state (per-connector catalogue).
  Traces: glue-catalog-describe-connection-type-01#task#66.

Cause 5 of 6: fixture glue-catalog-describe-connection-type-01, step task#68 (Anthropic-style REST connector).
  AWS: recorded behavior only — CustomAuthenticationProperties.anthropicVersion exists (KeyOverride 'anthropic-version', PropertyLocation 'HEADER', PropertyType 'READ_ONLY', Required false); apiKey carries DisplayName 'apiKey', KeyOverride 'x-api-key', PropertyLocation 'HEADER'; Categories[0] 'REST'; URL DisplayName 'Url', PropertyType 'READ_ONLY', Required true, with a url Validation.
  Emulator: anthropicVersion absent; apiKey.DisplayName 'API Key' with KeyOverride and PropertyLocation absent; Categories[0] 'SAAS'; URL DisplayName 'URL', PropertyType 'USER_INPUT', Required false, no Validations.
  Why: the version header and api-key header the connector requires are invisible, and a read-only endpoint is advertised as user-editable.
  Fix: DescribeConnectionType's handler/state (per-connector catalogue).
  Traces: glue-catalog-describe-connection-type-01#task#68.

Cause 6 of 6: fixture glue-catalog-describe-connection-type-01, step task#69 (a second api-key REST connector).
  AWS: recorded behavior only — apiKey.DisplayName 'apiKey' with KeyOverride 'x-api-key' and PropertyLocation 'HEADER'; Categories[0] 'REST'; URL DisplayName 'Url', PropertyType 'READ_ONLY', Required true, Validations[0] present; a connector-specific DisplayName, Description, LogoUrl and RestConfiguration.
  Emulator: apiKey.DisplayName 'API Key', no KeyOverride/PropertyLocation; Categories[0] 'SAAS'; URL DisplayName 'URL', PropertyType 'USER_INPUT', Required false, no Validations; DisplayName/Description/LogoUrl/RestConfiguration taken from the shared template.
  Why: as Cause 5 — the connector is indistinguishable from every other connector the template backs.
  Fix: DescribeConnectionType's handler/state (per-connector catalogue).
  Traces: glue-catalog-describe-connection-type-01#task#69.

Related open issues describe the same shape of defect for OTHER connector entries and do not carry these fixture steps' replay keys: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-3-per-connector.md, 20261221T143414Z-glue-describeconnectiontype-set-a-per-connector-oauth2-property.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 (fixture glue-catalog-describe-connection-type-01). All six steps: expected HTTP 200, actual HTTP 200, body mismatch.

task#61 (QuickBooks OAuth2): $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description expected 'Select an authentication code URL to access QuickBooks instance.', got "The URL of the provider's authorization server the user is sent to, to issue an authorization code for the AUTHORIZATION_CODE grant."; $.…OAuth2Properties.Scope.DisplayName expected 'Scope', got 'OAuth Scopes'; $.…USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Required expected True, got False; $.…ACCESS_TOKEN.ConditionallyRequired expected [{'AuthorizationCode': None, 'OAuth2GrantType': 'AUTHORIZATION_CODE'}], got None; $.…TokenUrl.Phase expected 'CONNECTION_CREATION', got 'AUTHENTICATION'.

task#64 (Adyen): $.Categories[0] expected 'REST', got 'SAAS'; $.AuthenticationConfiguration.CustomAuthenticationProperties.api_key.KeyOverride expected 'X-API-Key', got None; …api_key.PropertyLocation expected 'HEADER', got None; $.ConnectionProperties.Accept expected a READ_ONLY header property with DefaultValue 'application/json', got None; $.ConnectionProperties.URL.AllowedValues expected the two management endpoints, got None; $.AuthenticationConfiguration.SecretArn.Validations[0].Patterns[0] expected the pattern including the aws-iso-e partition, got the pattern without it; SecretArn.DisplayName expected 'AWS Secret', got 'AWS Secret Manager ARN'.

task#65 (Urban Airship): $.AuthenticationConfiguration.CustomAuthenticationProperties.AcceptVersion expected a READ_ONLY header property with KeyOverride 'Accept', got None; …access_token.Format expected 'Bearer {value}', got None; …access_token.KeyOverride expected 'Authorization', got None; $.Categories[0] expected 'REST', got 'SAAS'.

task#66 (Amplitude): $.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.DisplayName expected 'USERNAME', got 'Username'; PASSWORD.DisplayName expected 'PASSWORD', got 'Password'; $.ConnectionProperties.URL.Required expected True, got False; $.ConnectionProperties.URL.AllowedValues expected the two regional endpoints, got None.

task#68 (Anthropic): $.AuthenticationConfiguration.CustomAuthenticationProperties.anthropicVersion expected a READ_ONLY header property with KeyOverride 'anthropic-version', got None; …apiKey.KeyOverride expected 'x-api-key', got None; $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'.

task#69: $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.DisplayName expected 'apiKey', got 'API Key'; apiKey.KeyOverride expected 'x-api-key', got None; $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; $.DisplayName, $.Description, $.LogoUrl and $.RestConfiguration all diverge from the recorded connector entry.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture glue-catalog-describe-connection-type-01 from trace set simparity-wire-aws-v1.
3. Steps task#61, task#64, task#65, task#66, task#68 and task#69 each issue a glue DescribeConnectionType for one connector type and compare the response body with the recording.
4. Each returns HTTP 200 but with the shared generic property template in place of that connector's own ConnectionProperties / ConnectionOptions / AuthenticationConfiguration / Categories / RestConfiguration.
