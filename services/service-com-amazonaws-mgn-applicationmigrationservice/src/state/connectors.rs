// SPDX-License-Identifier: CC0-1.0

//! The CONNECTOR concern of this service's state: the connectors `CreateConnector`
//! mints and `ListConnectors` reports, and the refusals those operations word.
//!
//! A connector is the service's handle on one SSM-managed instance that runs migration
//! commands. The record holds exactly what the caller supplied plus the minted id and
//! ARN, so a listing reports what the create stored and nothing it computes per read.

use super::*;

/// The most connectors this store holds at a time — per account AND in total.
///
/// The emulator's own bound on a caller-driven growth site, not a claim about any AWS
/// quota: the same reasoning as [`APPLICATION_QUOTA`]. `CreateConnector` checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::connector_store_is_full`] before
/// it mints anything and refuses past it with the modelled `ValidationException` — the
/// only client refusal the operation models besides the account gate.
pub const CONNECTOR_QUOTA: usize = 1_000;

/// The `connectorID` prefix the model's `^connector-[0-9a-zA-Z]{17}$` pattern requires.
const CONNECTOR_ID_PREFIX: &str = "connector-";

/// How many `[0-9a-zA-Z]` characters follow the prefix of a `ConnectorID`
/// (model pattern `^connector-[0-9a-zA-Z]{17}$`, length 27..27).
const CONNECTOR_ID_BODY_LEN: usize = 17;

/// The `resourceType` a connector refusal names: the modelled shape
/// `com.amazonaws.mgn#Connector`, as the API spells the kind. The ONE spelling every
/// refusal about a connector carries, whichever operation words it.
pub const CONNECTOR_RESOURCE_TYPE: &str = "Connector";

/// One stored connector: everything `CreateConnector` and `ListConnectors` report.
#[derive(Debug, Clone, Default)]
pub struct Connector {
    pub connector_id: String,
    pub arn: String,
    pub name: String,
    /// The SSM instance the connector runs commands on, in the model's `SsmInstanceID`
    /// form (`i-` or `mi-` followed by 17 `[0-9a-zA-Z]` characters).
    pub ssm_instance_id: String,
    /// The connector's EFFECTIVE SSM output configuration: what the request named, and
    /// [`default_ssm_command_config`] when it named none.
    ///
    /// A value and never an absence: the structure's `s3OutputEnabled` and
    /// `cloudWatchOutputEnabled` are both `@required`, so a connector always HAS an
    /// output configuration — a create that named none left it with both outputs off,
    /// which is a configuration rather than the absence of one. Storing the effective
    /// one keeps every read of the connector reporting it.
    pub ssm_command_config: ConnectorSsmCommandConfig,
    pub tags: BTreeMap<String, String>,
    /// The account the connector lives in, so one account's connectors are never
    /// another's to read.
    pub account_id: String,
}

impl Connector {
    /// The `tags` member: the connector's tag container — see [`tags_map_shape`].
    pub fn tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        tags_map_shape(&self.tags)
    }

    /// The `ssmCommandConfig` member, always present: the connector's effective SSM
    /// output configuration — see [`Connector::ssm_command_config`].
    pub fn ssm_command_config_shape(&self) -> Option<ConnectorSsmCommandConfig> {
        Some(self.ssm_command_config.clone())
    }

    /// This connector as the model's `Connector` structure — the output shape
    /// `CreateConnector` returns and `ListConnectors` lists.
    pub fn to_shape(&self) -> CreateConnectorOutput {
        CreateConnectorOutput {
            connector_id: Some(self.connector_id.clone()),
            name: Some(self.name.clone()),
            ssm_instance_id: Some(self.ssm_instance_id.clone()),
            arn: Some(self.arn.clone()),
            tags: self.tags_shape(),
            ssm_command_config: self.ssm_command_config_shape(),
        }
    }
}

/// The SSM command configuration of a connector whose create named none: both
/// `@required` flags off, and neither optional destination named.
pub fn default_ssm_command_config() -> ConnectorSsmCommandConfig {
    ConnectorSsmCommandConfig {
        s3_output_enabled: false,
        output_s3_bucket_name: None,
        cloud_watch_output_enabled: false,
        cloud_watch_log_group_name: None,
    }
}

/// The configuration a request asks for: the one it named, and
/// [`default_ssm_command_config`] when it named none. The ONE place the default is
/// applied, so a connector is stored with the configuration every read of it reports.
pub fn effective_ssm_command_config(
    requested: Option<&ConnectorSsmCommandConfig>,
) -> ConnectorSsmCommandConfig {
    requested
        .cloned()
        .unwrap_or_else(default_ssm_command_config)
}

/// The member of `ConnectorSsmCommandConfig` that names where SSM command output is
/// delivered in S3, spelled as the model spells it.
const OUTPUT_S3_BUCKET_MEMBER: &str = "outputS3BucketName";

/// Whether a requested SSM command configuration is one the service stores, and the
/// modelled refusal when it is not.
///
/// A connector's command configuration is a destination for the output of the commands
/// it runs, so enabling a destination means naming it: a configuration with
/// `s3OutputEnabled` on and no `outputS3BucketName` names no bucket to deliver to and
/// is refused with the modelled `ValidationException` (400). `None` — nothing to refuse
/// — for a request that carries no configuration at all, and for one whose enabled
/// destinations are all named.
///
/// The ONE definition of the rule for the service, so every operation that STORES a
/// connector's configuration (`CreateConnector` and `UpdateConnector`) holds it to the
/// same check and no refused configuration ever reaches the store. The sentence is the
/// fixed text the service words this refusal with: the only name in it is the model
/// member that is missing, and the `reason` classifies it as a refusal that is not
/// about one submitted value being malformed.
pub fn ssm_command_config_refusal(
    requested: Option<&ConnectorSsmCommandConfig>,
) -> Option<ValidationException> {
    let config = requested?;
    let bucket_missing = config
        .output_s3_bucket_name
        .as_deref()
        .is_none_or(str::is_empty);
    if config.s3_output_enabled && bucket_missing {
        return Some(ValidationException {
            message: Some(format!(
                "Connector SSM command configuration is missing {OUTPUT_S3_BUCKET_MEMBER}"
            )),
            code: None,
            reason: Some(VALIDATION_OTHER.to_string()),
            field_list: None,
        });
    }
    None
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every connector of `account_id`, in creation order.
    pub fn connectors_of(&self, account_id: &str) -> Vec<&Connector> {
        self.connector_order
            .iter()
            .filter_map(|id| self.connectors.get(id))
            .filter(|connector| connector.account_id == account_id)
            .collect()
    }

    /// The connector `connector_id` names within `account_id`, or `None` — a connector
    /// of another account is not visible to this one.
    pub fn connector_of(&self, account_id: &str, connector_id: &str) -> Option<&Connector> {
        self.connectors
            .get(connector_id)
            .filter(|connector| connector.account_id == account_id)
    }

    /// [`Self::connector_of`], for a write: the record of this account, so what a write
    /// stores is what every later reader of the same store reports. A connector of
    /// another account stays invisible here too.
    pub fn connector_of_mut(
        &mut self,
        account_id: &str,
        connector_id: &str,
    ) -> Option<&mut Connector> {
        self.connectors
            .get_mut(connector_id)
            .filter(|connector| connector.account_id == account_id)
    }

    /// The connector of `account_id` carrying `name`, or `None`: within one account a
    /// connector's name identifies the connector a caller asked for, so this is what a
    /// create reads before it mints anything.
    pub fn connector_named(&self, account_id: &str, name: &str) -> Option<&Connector> {
        self.connectors_of(account_id)
            .into_iter()
            .find(|connector| connector.name == name)
    }

    /// The connector of `account_id` holding `name` that is NOT the one `excluding`
    /// names, or `None` — the name conflict a request asking to store `name` runs into.
    ///
    /// The ONE place that conflict is decided, so every operation storing a connector
    /// name holds to one rule: within an account a connector's name identifies the
    /// connector, so a request that would leave two of the account's connectors under one
    /// name conflicts with the connector already holding it. `excluding` is the connector
    /// the request itself writes — a rename to the name it already carries takes the name
    /// from nobody — and `None` for a create, which excludes no record.
    pub fn connector_holding_name(
        &self,
        account_id: &str,
        name: &str,
        excluding: Option<&str>,
    ) -> Option<&Connector> {
        self.connector_named(account_id, name)
            .filter(|connector| excluding.is_none_or(|id| connector.connector_id != id))
    }

    /// The connector of `account_id` whose SSM instance is `ssm_instance_id`, or `None`.
    ///
    /// One SSM-managed instance runs one account's connector: the instance identifies the
    /// connector as much as the name does, so this is the second thing a create reads
    /// before it mints anything.
    pub fn connector_on_ssm_instance(
        &self,
        account_id: &str,
        ssm_instance_id: &str,
    ) -> Option<&Connector> {
        self.connectors_of(account_id)
            .into_iter()
            .find(|connector| connector.ssm_instance_id == ssm_instance_id)
    }

    /// The connector of `account_id` the ARN `arn` addresses, or `None`.
    ///
    /// An operation that names a connector by ARN addresses the resource the ARN's own
    /// resource segment names (`connector/<connectorID>`), read in the account the
    /// request acts on — so an ARN of another account's connector resolves to nothing
    /// here, exactly as its id would.
    pub fn connector_by_arn(&self, account_id: &str, arn: &str) -> Option<&Connector> {
        self.connector_of(account_id, arn_resource_id(arn)?)
    }

    /// A fresh `connectorID` no stored connector holds.
    pub fn mint_connector_id(&self) -> String {
        loop {
            let candidate = mint_id(CONNECTOR_ID_PREFIX, CONNECTOR_ID_BODY_LEN);
            if !self.connectors.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the connector store is full: either the account already holds
    /// [`CONNECTOR_QUOTA`] connectors, or the whole store does.
    pub fn connector_store_is_full(&self, account_id: &str) -> bool {
        self.connectors.len() >= CONNECTOR_QUOTA
            || self.connectors_of(account_id).len() >= CONNECTOR_QUOTA
    }

    /// Store a newly created connector, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_application`] does: a
    /// store already at [`CONNECTOR_QUOTA`] refuses rather than growing past the bound,
    /// and re-storing an id the map already holds keeps its place in the creation order
    /// rather than duplicating it.
    pub fn insert_connector(&mut self, connector: Connector) -> bool {
        let known = self.connectors.contains_key(&connector.connector_id);
        if !known && self.connectors.len() >= CONNECTOR_QUOTA {
            return false;
        }
        if !known {
            self.connector_order.push(connector.connector_id.clone());
        }
        self.connectors
            .insert(connector.connector_id.clone(), connector);
        true
    }

    /// Drop one of `account_id`'s connectors from the store and from the creation order,
    /// answering the removed record.
    ///
    /// The account key is REQUIRED, exactly as it is on every accessor above: the
    /// `connectors` map is keyed by id alone, so a removal that took only the
    /// request-controlled `connectorID` could destroy another account's record. `None`
    /// (nothing removed) when the id names no connector of this account — and once this
    /// has removed a record, no reader of the store, `ListConnectors` included, reports
    /// it again.
    pub fn remove_connector(
        &mut self,
        account_id: &str,
        connector_id: &str,
    ) -> Option<Connector> {
        self.connector_of(account_id, connector_id)?;
        self.connector_order.retain(|id| id != connector_id);
        self.connectors.remove(connector_id)
    }
}

/// The modelled refusal for a `connectorID` the account holds no record of — one never
/// minted, and one a delete already removed.
pub fn connector_not_found(connector_id: &str) -> ResourceNotFoundException {
    resource_not_found(CONNECTOR_RESOURCE_TYPE, connector_id)
}

/// The ARN of a connector: `arn:aws:mgn:<region>:<account>:connector/<connectorID>`.
pub fn connector_arn(region: &str, connector_id: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, region, &format!("connector/{connector_id}"))
}

/// The sentence Application Migration Service words a duplicate connector name with:
/// WHOLLY fixed text, carrying no part of the request — the name a caller sent is not
/// echoed back, so every such refusal reads the same.
const CONNECTOR_NAME_IN_USE_MESSAGE: &str = "Connector with the same name already exists.";

/// The `code` such a refusal carries: the discriminator a client branches on to tell this
/// conflict from the others the service answers 409 for.
const CONNECTOR_NAME_ALREADY_EXISTS: &str = "ConnectorNameAlreadyExists";

/// The modelled refusal for a `name` another of the account's connectors already carries.
///
/// Within one account a connector name identifies the connector a caller asked for, and
/// neither `CreateConnector` nor `UpdateConnector` carries an idempotency token, so a
/// request that would leave two connectors under one name — a create under a taken name,
/// and a rename onto one — conflicts with the connector holding it rather than storing
/// the name twice. The refusal carries the fixed sentence and the code, and nothing else:
/// it names neither the name requested nor the connector already holding it.
pub fn connector_name_in_use() -> ConflictException {
    ConflictException {
        message: Some(CONNECTOR_NAME_IN_USE_MESSAGE.to_string()),
        code: Some(CONNECTOR_NAME_ALREADY_EXISTS.to_string()),
        resource_id: None,
        resource_type: None,
        errors: None,
    }
}

/// The sentence Application Migration Service words a duplicate SSM instance with: the
/// same wholly fixed form as [`CONNECTOR_NAME_IN_USE_MESSAGE`], about the other member
/// that identifies a connector.
const CONNECTOR_SSM_INSTANCE_IN_USE_MESSAGE: &str =
    "Connector with the same SSM instance ID already exists.";

/// The `code` that refusal carries: the condition's own discriminator, named after the
/// member at fault exactly as [`CONNECTOR_NAME_ALREADY_EXISTS`] is.
const CONNECTOR_SSM_INSTANCE_ALREADY_EXISTS: &str = "ConnectorSsmInstanceIdAlreadyExists";

/// The modelled refusal for an `ssmInstanceID` another of the account's connectors already
/// runs on.
///
/// One SSM-managed instance runs one connector of an account — a second connector on the
/// same instance would have two of them issuing commands through it — so a create naming a
/// taken instance conflicts with the connector already on it. Worded like the name
/// refusal: the fixed sentence for the condition and its code, naming nothing the request
/// carried.
pub fn connector_ssm_instance_in_use() -> ConflictException {
    ConflictException {
        message: Some(CONNECTOR_SSM_INSTANCE_IN_USE_MESSAGE.to_string()),
        code: Some(CONNECTOR_SSM_INSTANCE_ALREADY_EXISTS.to_string()),
        resource_id: None,
        resource_type: None,
        errors: None,
    }
}

/// The modelled refusal when the emulator's own [`CONNECTOR_QUOTA`] is reached:
/// `CreateConnector` models no `ServiceQuotaExceededException`, so the request is
/// refused with the one client error it does model.
pub fn connector_quota_exceeded(account_id: &str) -> ValidationException {
    ValidationException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of {CONNECTOR_QUOTA} connectors."
        )),
        code: None,
        // A quota the account reached is not a member of the request being at fault, so
        // the classified reason is `other` rather than a field validation.
        reason: Some(VALIDATION_OTHER.to_string()),
        field_list: None,
    }
}
