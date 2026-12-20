// SPDX-License-Identifier: CC0-1.0

//! What ONE CONNECTOR publishes about itself, beside what every connector reached the same
//! way publishes.
//!
//! A catalog row states how a connection of its type REACHES its source
//! ([`ConnectionFamily`]), and that decides the keys every connector reached that way is
//! configured with. What it does NOT decide is the connector's own configuration: the
//! provider's authorization and token endpoints, the keys the provider's credential map is
//! keyed by, the tenant a request addresses, the versions of the provider's API a job may
//! read through and what each of those is. Those are published PER CONNECTOR, so a read of
//! one connection type answers that connector's own catalog and two connectors reached the
//! same way answer differently wherever their own catalogs differ.
//!
//! A connector's profile is recorded here as the DIFFERENCE from what its family publishes:
//! each descriptor either adds a key no connector of that family carries (the tenant keys of
//! a multi-tenant SaaS product, the options its own API takes) or states that connector's own
//! descriptor for a key the family publishes a shared one for (the prose, the values and the
//! default of its API version). A connection type no profile is recorded for publishes its
//! family's shared descriptors alone, because the catalog holds nothing else about it.

use super::*;

/// Who supplies a property's value, which is what the property's own type says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppliedBy {
    /// The caller, as a plain value ([`PROPERTY_TYPE_USER_INPUT`]).
    Caller,
    /// The caller, as a credential — held on the connection or in the secret it names
    /// ([`PROPERTY_TYPE_SECRET`]).
    Credential,
    /// The service itself, which the caller reads rather than sets
    /// ([`PROPERTY_TYPE_READ_ONLY`]).
    Service,
}

/// One value a published property admits: the value as a request writes it, and what that
/// value IS where the catalog publishes an account of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedValue {
    /// The value itself.
    pub value: &'static str,
    /// What the value is, or `None` where the catalog publishes nothing but the value.
    pub description: Option<&'static str>,
}

/// One value the catalog publishes no account of beyond the value itself.
pub const fn value(value: &'static str) -> PublishedValue {
    PublishedValue {
        value,
        description: None,
    }
}

/// One value the catalog publishes an account of beside the value.
pub const fn described_value(value: &'static str, description: &'static str) -> PublishedValue {
    PublishedValue {
        value,
        description: Some(description),
    }
}

/// One descriptor a connector publishes: the key a request addresses the value by, what the
/// value is, whether it has to be supplied, who supplies it, the values it admits, the value
/// it takes when none is supplied, and the data operations it applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropertySpec {
    /// The key the value is addressed by, which is the descriptor's own name.
    pub name: &'static str,
    /// What the value is, as this connector's catalog publishes it.
    pub description: &'static str,
    /// Whether a create or a job has to supply the value.
    pub required: bool,
    /// Who supplies the value.
    pub supplied_by: SuppliedBy,
    /// The values the property admits, or the empty list for one admitting any value.
    pub allowed_values: &'static [PublishedValue],
    /// The value the property takes when none is supplied.
    pub default_value: Option<&'static str>,
    /// The data operations the property applies to, or the empty list for one that applies to
    /// every operation of the type.
    pub data_operation_scopes: &'static [&'static str],
}

impl PropertySpec {
    /// A descriptor of a value the caller supplies and may leave unset.
    pub const fn new(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            description,
            required: false,
            supplied_by: SuppliedBy::Caller,
            allowed_values: &[],
            default_value: None,
            data_operation_scopes: &[],
        }
    }

    /// The same descriptor, of a value that has to be supplied.
    pub const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// The same descriptor, of a CREDENTIAL — a value held on the connection or in the secret
    /// it names.
    pub const fn credential(mut self) -> Self {
        self.supplied_by = SuppliedBy::Credential;
        self
    }

    /// The same descriptor, of a value the SERVICE supplies and the caller reads.
    pub const fn published(mut self) -> Self {
        self.supplied_by = SuppliedBy::Service;
        self
    }

    /// The same descriptor, admitting these values and no other.
    pub const fn admitting(mut self, values: &'static [PublishedValue]) -> Self {
        self.allowed_values = values;
        self
    }

    /// The same descriptor, taking this value when none is supplied.
    pub const fn defaulting_to(mut self, default_value: &'static str) -> Self {
        self.default_value = Some(default_value);
        self
    }

    /// The same descriptor, narrowed to the data operations it applies to.
    pub const fn scoped_to(mut self, operations: &'static [&'static str]) -> Self {
        self.data_operation_scopes = operations;
        self
    }

    /// This descriptor as the document reports it: the property every catalog descriptor is
    /// built by ([`property`]), carrying the values, default and scopes recorded for it.
    #[must_use]
    pub fn property(&self) -> Property {
        let mut reported = match self.supplied_by {
            SuppliedBy::Caller => property(
                self.name,
                self.description,
                self.required,
                PROPERTY_TYPE_USER_INPUT,
            ),
            SuppliedBy::Credential => {
                let mut credential = secret_property(self.name, self.description);
                credential.required = self.required;
                credential
            }
            SuppliedBy::Service => {
                let mut published = read_only_property(self.name, self.description);
                published.required = self.required;
                published
            }
        };
        if !self.allowed_values.is_empty() {
            let admitted: Vec<&str> = self
                .allowed_values
                .iter()
                .map(|admitted| admitted.value)
                .collect();
            reported = allowing(reported, &admitted);
            reported.allowed_values = Some(
                self.allowed_values
                    .iter()
                    .map(|admitted| {
                        allowed_value(
                            admitted.value,
                            admitted.description.map(ToString::to_string),
                        )
                    })
                    .collect(),
            );
        }
        if let Some(default_value) = self.default_value {
            reported = defaulting(reported, default_value);
        }
        if !self.data_operation_scopes.is_empty() {
            reported = scoped(reported, self.data_operation_scopes);
        }
        reported
    }
}

/// Everything ONE connector publishes about itself beyond its family's shared descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectorProfile {
    /// The connection type this profile is the connector's own catalog of.
    pub connection_type: &'static str,
    /// The create properties this connector publishes: the tenant its requests address, the
    /// environment of the product they are sent to, and its own descriptor for any key its
    /// family publishes a shared one for.
    pub connection_properties: &'static [PropertySpec],
    /// The script options this connector publishes, under the same rule.
    pub connection_options: &'static [PropertySpec],
    /// The keys the connector's own credential map is keyed by
    /// (`AuthenticationConfigurationInput$CustomAuthenticationCredentials`, whose keys "the
    /// connector itself defines"), each with what that credential is.
    pub credentials: &'static [PropertySpec],
    /// The addresses of the provider's token endpoints, as the connector publishes them —
    /// one per environment of the product a connection may be created against.
    pub token_urls: &'static [PublishedValue],
    /// The addresses of the provider's authorization endpoints, under the same rule.
    pub authorization_code_urls: &'static [PublishedValue],
    /// The scopes this connector asks its access token for, as the provider names them.
    pub scope: Option<&'static str>,
}

/// A profile recording nothing yet, which every row below states its own data over.
const fn profile(connection_type: &'static str) -> ConnectorProfile {
    ConnectorProfile {
        connection_type,
        connection_properties: &[],
        connection_options: &[],
        credentials: &[],
        token_urls: &[],
        authorization_code_urls: &[],
        scope: None,
    }
}

impl ConnectorProfile {
    /// The same profile, publishing these create properties.
    const fn properties(mut self, properties: &'static [PropertySpec]) -> Self {
        self.connection_properties = properties;
        self
    }

    /// The same profile, publishing these script options.
    const fn options(mut self, options: &'static [PropertySpec]) -> Self {
        self.connection_options = options;
        self
    }

    /// The same profile, whose connector defines these credential keys.
    const fn credentials(mut self, credentials: &'static [PropertySpec]) -> Self {
        self.credentials = credentials;
        self
    }

    /// The same profile, publishing these token endpoints.
    const fn token_urls(mut self, urls: &'static [PublishedValue]) -> Self {
        self.token_urls = urls;
        self
    }

    /// The same profile, publishing these authorization endpoints.
    const fn authorization_urls(mut self, urls: &'static [PublishedValue]) -> Self {
        self.authorization_code_urls = urls;
        self
    }

    /// The same profile, whose access token is asked for these scopes.
    const fn asking_for(mut self, scope: &'static str) -> Self {
        self.scope = Some(scope);
        self
    }

    /// The create properties of this connector, over the ones its family publishes.
    #[must_use]
    pub fn published_connection_properties(
        &self,
        family_properties: HashMap<String, Property>,
    ) -> HashMap<String, Property> {
        published_over(family_properties, self.connection_properties)
    }

    /// The script options of this connector, over the ones its family publishes.
    #[must_use]
    pub fn published_connection_options(
        &self,
        family_options: HashMap<String, Property>,
    ) -> HashMap<String, Property> {
        published_over(family_options, self.connection_options)
    }
}

/// The descriptors `published` state, over the ones `shared` holds: a key only `published`
/// names is added, and a key both name is the connector's own descriptor, because what the
/// connector publishes about its own key is what a read of that connector answers.
fn published_over(
    mut shared: HashMap<String, Property>,
    published: &[PropertySpec],
) -> HashMap<String, Property> {
    for spec in published {
        shared.insert(spec.name.to_string(), spec.property());
    }
    shared
}

/// The catalog of `connection_type`'s own connector, or `None` where the catalog records
/// nothing about that connector beyond what its family publishes.
#[must_use]
pub fn connector_profile(connection_type: &str) -> Option<&'static ConnectorProfile> {
    CONNECTOR_PROFILES
        .iter()
        .find(|profile| profile.connection_type == connection_type)
}

/// What the API version option of a SaaS connector IS, as that connector's catalog publishes
/// it: the version of THAT product's API, named as the product names it.
const fn api_version(description: &'static str) -> PropertySpec {
    PropertySpec::new("API_VERSION", description)
}

/// The key a multi-tenant SaaS product's own subdomain is addressed by.
const SUBDOMAIN: &str = "SUBDOMAIN";

/// The key the address of a tenant's own instance of a product is addressed by.
const INSTANCE_URL: &str = "INSTANCE_URL";

/// The environments of a product a connection may be created against, where the product runs
/// a separate one for the customer's own trials of it.
const PRODUCT_ENVIRONMENTS: &[PublishedValue] = &[
    described_value("PRODUCTION", "The production environment of the product."),
    described_value("SANDBOX", "The customer's own test environment of the product."),
];

/// One row per connector whose own catalog this service records, over the shared descriptors
/// of the family the connector's type is reached by.
///
/// RECORDED catalog data. Each row is the connector's own published configuration: the
/// addresses of the provider's own authorization server, the keys the provider's credential
/// map is keyed by, the tenant keys the product addresses an account by, and the versions of
/// the provider's API the connector reads through. None of it follows from the connection
/// type's name or from its family, which is why it is recorded per connector.
pub const CONNECTOR_PROFILES: &[ConnectorProfile] = &[
    profile("SALESFORCE")
        .properties(&[
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the Salesforce instance this connection reads.",
            )
            .required(),
            PropertySpec::new(
                "SALESFORCE_ENVIRONMENT",
                "The Salesforce environment the instance runs in.",
            )
            .admitting(PRODUCT_ENVIRONMENTS)
            .defaulting_to("PRODUCTION"),
        ])
        .options(&[
            api_version("Select the Salesforce API version.").required(),
            PropertySpec::new(
                "TRANSFER_MODE",
                "The Salesforce API the records are transferred through.",
            )
            .admitting(&[
                described_value("BULKV2", "The Salesforce Bulk API."),
                described_value("REST_SYNC", "The Salesforce REST API."),
            ]),
            PropertySpec::new(
                "ALLOW_SKIP_COMPOUND_FIELDS",
                "Whether the compound fields of an entity are skipped rather than read.",
            )
            .admitting(&[value("true"), value("false")])
            .defaulting_to("false"),
            PropertySpec::new(
                "FAIL_ON_FIRST_ERROR",
                "Whether a write stops at the first record Salesforce rejects.",
            )
            .admitting(&[value("true"), value("false")])
            .defaulting_to("false"),
        ])
        .authorization_urls(SALESFORCE_AUTHORIZATION_URLS)
        .token_urls(SALESFORCE_TOKEN_URLS)
        .asking_for("api refresh_token offline_access"),
    profile("SALESFORCEPARDOT")
        .properties(&[
            PropertySpec::new(
                "PARDOT_BUSINESS_UNIT_ID",
                "The id of the Salesforce Pardot business unit this connection reads.",
            )
            .required(),
            PropertySpec::new(
                "SALESFORCE_ENVIRONMENT",
                "The Salesforce environment the business unit runs in.",
            )
            .admitting(PRODUCT_ENVIRONMENTS)
            .defaulting_to("PRODUCTION"),
        ])
        .authorization_urls(SALESFORCE_AUTHORIZATION_URLS)
        .token_urls(SALESFORCE_TOKEN_URLS)
        .asking_for("pardot_api refresh_token offline_access"),
    profile("SALESFORCEMARKETINGCLOUD")
        .properties(&[PropertySpec::new(
            SUBDOMAIN,
            "The subdomain of the Salesforce Marketing Cloud tenant this connection reads.",
        )
        .required()])
        .authorization_urls(&[described_value(
            "https://{SUBDOMAIN}.auth.marketingcloudapis.com/v2/authorize",
            "SalesforceMarketingCloud authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://{SUBDOMAIN}.auth.marketingcloudapis.com/v2/token",
            "SalesforceMarketingCloud token URL.",
        )]),
    profile("SALESFORCECOMMERCECLOUD")
        .properties(&[
            PropertySpec::new(
                "SHORT_CODE",
                "The short code of the Salesforce Commerce Cloud realm this connection reads.",
            )
            .required(),
            PropertySpec::new(
                "ORGANIZATION_ID",
                "The id of the Salesforce Commerce Cloud organization this connection reads.",
            )
            .required(),
            PropertySpec::new(
                "SITE_ID",
                "The id of the Salesforce Commerce Cloud site this connection reads.",
            )
            .required(),
        ])
        .authorization_urls(&[described_value(
            "https://account.demandware.com/dwsso/oauth2/authorize",
            "SalesforceCommerceCloud Production authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://account.demandware.com/dwsso/oauth2/access_token",
            "SalesforceCommerceCloud Production token URL.",
        )]),
    profile("FACEBOOKADS")
        .options(&[api_version("Select the Facebook Ads API version.")
            .required()
            .admitting(&[
                value("v17.0"),
                value("v18.0"),
                value("v19.0"),
                value("v20.0"),
                value("v21.0"),
            ])
            .defaulting_to("v21.0")])
        .authorization_urls(&[
            described_value(
                "https://www.facebook.com/v17.0/dialog/oauth",
                "FacebookAds v17.0 authorization code URL.",
            ),
            described_value(
                "https://www.facebook.com/v18.0/dialog/oauth",
                "FacebookAds v18.0 authorization code URL.",
            ),
            described_value(
                "https://www.facebook.com/v19.0/dialog/oauth",
                "FacebookAds v19.0 authorization code URL.",
            ),
            described_value(
                "https://www.facebook.com/v20.0/dialog/oauth",
                "FacebookAds v20.0 authorization code URL.",
            ),
            described_value(
                "https://www.facebook.com/v21.0/dialog/oauth",
                "FacebookAds v21.0 authorization code URL.",
            ),
        ])
        .token_urls(&[
            described_value(
                "https://graph.facebook.com/v17.0/oauth/access_token",
                "FacebookAds v17.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v18.0/oauth/access_token",
                "FacebookAds v18.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v19.0/oauth/access_token",
                "FacebookAds v19.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v20.0/oauth/access_token",
                "FacebookAds v20.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v21.0/oauth/access_token",
                "FacebookAds v21.0 token URL.",
            ),
        ])
        .asking_for("ads_read"),
    profile("FACEBOOKPAGEINSIGHTS")
        .authorization_urls(&[described_value(
            "https://www.facebook.com/v21.0/dialog/oauth",
            "FacebookPageInsights v21.0 authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://graph.facebook.com/v21.0/oauth/access_token",
            "FacebookPageInsights v21.0 token URL.",
        )])
        .asking_for("pages_read_engagement read_insights"),
    profile("INSTAGRAMADS")
        .authorization_urls(&[described_value(
            "https://api.instagram.com/oauth/authorize",
            "InstagramAds authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.instagram.com/oauth/access_token",
            "InstagramAds token URL.",
        )])
        .asking_for("instagram_basic ads_read"),
    profile("DATADOG")
        .credentials(&[
            PropertySpec::new("API_KEY", "Your Datadog API key.")
                .required()
                .credential(),
            PropertySpec::new("APPLICATION_KEY", "Your Datadog application key.")
                .required()
                .credential(),
        ])
        .options(&[api_version("Select the Datadog API version.")
            .required()
            .admitting(&[value("v1"), value("v2")])
            .defaulting_to("v2")]),
    profile("DYNATRACE").credentials(&[PropertySpec::new(
        "apiToken",
        "Your Dynatrace instance's REST API token.",
    )
    .required()
    .credential()]),
    profile("FRESHSALES").credentials(&[PropertySpec::new(
        "apiKey",
        "Your Freshsales API key.",
    )
    .required()
    .credential()]),
    profile("SENDGRID").credentials(&[PropertySpec::new("apiKey", "Your SendGrid API key.")
        .required()
        .credential()]),
    profile("PENDO").credentials(&[PropertySpec::new(
        "apiKey",
        "Your Pendo integration key.",
    )
    .required()
    .credential()]),
    profile("CIRCLECI").credentials(&[PropertySpec::new(
        "apiToken",
        "Your CircleCI personal API token.",
    )
    .required()
    .credential()]),
    profile("ASANA")
        .credentials(&[PropertySpec::new(
            "apiToken",
            "Your Asana personal access token.",
        )
        .required()
        .credential()])
        .authorization_urls(&[described_value(
            "https://app.asana.com/-/oauth_authorize",
            "Asana authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://app.asana.com/-/oauth_token",
            "Asana token URL.",
        )]),
    profile("BIGQUERY").credentials(&[PropertySpec::new(
        "credentials",
        "Your Google Cloud service account key, base64 encoded.",
    )
    .required()
    .credential()]),
    profile("GOOGLEADS")
        .authorization_urls(GOOGLE_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_TOKEN_URLS)
        .asking_for("https://www.googleapis.com/auth/adwords"),
    profile("GOOGLESHEETS")
        .authorization_urls(GOOGLE_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_TOKEN_URLS)
        .asking_for("https://www.googleapis.com/auth/spreadsheets.readonly"),
    profile("GOOGLEANALYTICS4")
        .authorization_urls(GOOGLE_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_TOKEN_URLS)
        .asking_for("https://www.googleapis.com/auth/analytics.readonly"),
    profile("GOOGLESEARCHCONSOLE")
        .authorization_urls(GOOGLE_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_TOKEN_URLS)
        .asking_for("https://www.googleapis.com/auth/webmasters.readonly"),
    profile("HUBSPOT")
        .authorization_urls(&[described_value(
            "https://app.hubspot.com/oauth/authorize",
            "HubSpot authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.hubapi.com/oauth/v1/token",
            "HubSpot token URL.",
        )])
        .asking_for("crm.objects.contacts.read"),
    profile("SLACK")
        .authorization_urls(&[described_value(
            "https://slack.com/oauth/v2/authorize",
            "Slack authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://slack.com/api/oauth.v2.access",
            "Slack token URL.",
        )])
        .asking_for("channels:read users:read"),
    profile("ZENDESK")
        .properties(&[PropertySpec::new(
            SUBDOMAIN,
            "The subdomain of the Zendesk account this connection reads.",
        )
        .required()])
        .authorization_urls(&[described_value(
            "https://{SUBDOMAIN}.zendesk.com/oauth/authorizations/new",
            "Zendesk authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://{SUBDOMAIN}.zendesk.com/oauth/tokens",
            "Zendesk token URL.",
        )])
        .asking_for("read"),
    profile("JIRACLOUD")
        .authorization_urls(&[described_value(
            "https://auth.atlassian.com/authorize",
            "JiraCloud authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://auth.atlassian.com/oauth/token",
            "JiraCloud token URL.",
        )])
        .asking_for("read:jira-work offline_access"),
    profile("SERVICENOW")
        .properties(&[PropertySpec::new(
            INSTANCE_URL,
            "The URL of the ServiceNow instance this connection reads.",
        )
        .required()])
        .authorization_urls(&[described_value(
            "https://{INSTANCE_URL}/oauth_auth.do",
            "ServiceNow authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://{INSTANCE_URL}/oauth_token.do",
            "ServiceNow token URL.",
        )]),
    profile("ZOOM")
        .authorization_urls(&[described_value(
            "https://zoom.us/oauth/authorize",
            "Zoom authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://zoom.us/oauth/token",
            "Zoom token URL.",
        )]),
    profile("INTERCOM")
        .authorization_urls(&[described_value(
            "https://app.intercom.com/oauth",
            "Intercom authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.intercom.io/auth/eagle/token",
            "Intercom token URL.",
        )]),
    profile("QUICKBOOKS")
        .authorization_urls(&[described_value(
            "https://appcenter.intuit.com/connect/oauth2",
            "QuickBooks authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://oauth.platform.intuit.com/oauth2/v1/tokens/bearer",
            "QuickBooks token URL.",
        )])
        .asking_for("com.intuit.quickbooks.accounting"),
    profile("MAILCHIMP")
        .authorization_urls(&[described_value(
            "https://login.mailchimp.com/oauth2/authorize",
            "Mailchimp authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.mailchimp.com/oauth2/token",
            "Mailchimp token URL.",
        )]),
    profile("GITLAB")
        .authorization_urls(&[described_value(
            "https://gitlab.com/oauth/authorize",
            "GitLab authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://gitlab.com/oauth/token",
            "GitLab token URL.",
        )])
        .asking_for("read_api"),
    profile("LINKEDIN")
        .authorization_urls(&[described_value(
            "https://www.linkedin.com/oauth/v2/authorization",
            "LinkedIn authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://www.linkedin.com/oauth/v2/accessToken",
            "LinkedIn token URL.",
        )])
        .asking_for("r_ads_reporting r_organization_social"),
    profile("SNAPCHATADS")
        .authorization_urls(&[described_value(
            "https://accounts.snapchat.com/accounts/oauth2/auth",
            "SnapchatAds authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://accounts.snapchat.com/login/oauth2/access_token",
            "SnapchatAds token URL.",
        )])
        .asking_for("snapchat-marketing-api"),
    profile("MICROSOFTTEAMS")
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "MicrosoftTeams authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "MicrosoftTeams token URL.",
        )]),
    profile("MICROSOFTDYNAMICS365CRM")
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "MicrosoftDynamics365Crm authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "MicrosoftDynamics365Crm token URL.",
        )]),
    profile("MICROSOFTDYNAMIC365FINANCEANDOPS")
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "MicrosoftDynamic365FinanceAndOps authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "MicrosoftDynamic365FinanceAndOps token URL.",
        )]),
    profile("ZOHOCRM")
        .authorization_urls(&[described_value(
            "https://accounts.zoho.com/oauth/v2/auth",
            "ZohoCrm authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://accounts.zoho.com/oauth/v2/token",
            "ZohoCrm token URL.",
        )])
        .asking_for("ZohoCRM.modules.READ"),
    profile("SMARTSHEET")
        .authorization_urls(&[described_value(
            "https://app.smartsheet.com/b/authorize",
            "Smartsheet authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.smartsheet.com/2.0/token",
            "Smartsheet token URL.",
        )])
        .asking_for("READ_SHEETS"),
    profile("DOCUSIGNMONITOR")
        .authorization_urls(&[described_value(
            "https://account.docusign.com/oauth/auth",
            "DocuSignMonitor authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://account.docusign.com/oauth/token",
            "DocuSignMonitor token URL.",
        )])
        .asking_for("signature impersonation"),
    profile("PAYPAL")
        .authorization_urls(&[described_value(
            "https://www.paypal.com/connect",
            "PayPal authorization code URL.",
        )])
        .token_urls(&[described_value(
            "https://api-m.paypal.com/v1/oauth2/token",
            "PayPal token URL.",
        )]),
    profile("FRESHDESK").properties(&[PropertySpec::new(
        SUBDOMAIN,
        "The subdomain of the Freshdesk account this connection reads.",
    )
    .required()]),
    profile("WOOCOMMERCE").properties(&[PropertySpec::new(
        INSTANCE_URL,
        "The URL of the WooCommerce store this connection reads.",
    )
    .required()]),
    // The Amazon Web Services services whose Spark options are the service client's own.
    profile("DYNAMODB").options(&[
        PropertySpec::new(
            "dynamodb.input.tableName",
            "The DynamoDB table a job reads.",
        )
        .scoped_to(&[DATA_OPERATION_READ]),
        PropertySpec::new(
            "dynamodb.output.tableName",
            "The DynamoDB table a job writes.",
        )
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "dynamodb.splits",
            "The number of splits the table is read in parallel over.",
        )
        .scoped_to(&[DATA_OPERATION_READ]),
        PropertySpec::new(
            "dynamodb.throughput.read.percent",
            "The share of the table's read capacity a read consumes.",
        )
        .defaulting_to("0.5")
        .scoped_to(&[DATA_OPERATION_READ]),
        PropertySpec::new(
            "dynamodb.throughput.write.percent",
            "The share of the table's write capacity a write consumes.",
        )
        .defaulting_to("0.5")
        .scoped_to(&[DATA_OPERATION_WRITE]),
        PropertySpec::new(
            "dynamodb.use.dataframe",
            "Whether the table is read into a DataFrame rather than a DynamicFrame.",
        )
        .admitting(&[value("true"), value("false")])
        .defaulting_to("false")
        .scoped_to(&[DATA_OPERATION_READ]),
        REGION_OPTION,
    ]),
    profile("CLOUDWATCH").options(&[REGION_OPTION]),
    profile("CLOUDWATCHMETRICS").options(&[REGION_OPTION]),
    profile("TIMESTREAM").options(&[REGION_OPTION]),
];

/// The option a job names the Region of the Amazon Web Services service it reaches under,
/// which is the service client's own setting rather than a property of the connection.
const REGION_OPTION: PropertySpec = PropertySpec::new(
    "REGION",
    "The Region the service is reached in, when it is not the Region the job runs in.",
);

/// The address of the Salesforce authorization server, one per environment of the product.
const SALESFORCE_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://login.salesforce.com/services/oauth2/authorize",
        "Salesforce Production authorization code URL.",
    ),
    described_value(
        "https://test.salesforce.com/services/oauth2/authorize",
        "Salesforce Sandbox authorization code URL.",
    ),
];

/// The address of the Salesforce token endpoint, one per environment of the product.
const SALESFORCE_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://login.salesforce.com/services/oauth2/token",
        "Salesforce Production token URL.",
    ),
    described_value(
        "https://test.salesforce.com/services/oauth2/token",
        "Salesforce Sandbox token URL.",
    ),
];

/// The address of Google's own authorization server, which every connector reading a Google
/// product is authorized through.
const GOOGLE_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    "https://accounts.google.com/o/oauth2/v2/auth",
    "Google authorization code URL.",
)];

/// The address of Google's own token endpoint; see [`GOOGLE_AUTHORIZATION_URLS`].
const GOOGLE_TOKEN_URLS: &[PublishedValue] = &[described_value(
    "https://oauth2.googleapis.com/token",
    "Google token URL.",
)];
