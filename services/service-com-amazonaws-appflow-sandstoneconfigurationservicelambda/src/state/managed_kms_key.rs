// SPDX-License-Identifier: CC0-1.0

//! The KMS key a flow — or a connector profile — created with no `kmsArn` of its own is
//! encrypted under.
//!
//! # The rule this module implements
//!
//! `kmsArn` "is required if you do not want to use the Amazon AppFlow-managed KMS key. If
//! you don't provide anything here, Amazon AppFlow uses the Amazon AppFlow-managed KMS key"
//! (`smithy_query(query="doc", shape="CreateFlowRequest", member="kmsArn")`), and that
//! managed key is the Amazon Web Services managed key of this service for the account and
//! Region — the key behind the predefined [`AWS_MANAGED_KEY_ALIAS`]. `DescribeFlow` and
//! `DescribeConnectorProfiles` then report THAT key's ARN, so the identifier either read
//! publishes is one KMS itself resolves: a client that takes the reported `kmsArn` to
//! `kms:DescribeKey`, or that resolves the alias to find which key protects the resources
//! it named no key for, gets the same key either way rather than two ARNs that cannot be
//! joined.
//!
//! So the key is RESOLVED against the KMS store on the same shared engine
//! ([`managed_kms_key_arn`]) rather than minted inside this service's own state. The alias
//! is a PREDEFINED Amazon Web Services one: it exists in every account and Region carrying
//! no target key until something asks for it, when KMS associates it with an Amazon Web
//! Services managed key — so asking for it is what gives it a key, and every resource of
//! that account and Region created without a key of its own resolves the alias to the SAME
//! key, whose `KeyManager` is `AWS`.
//!
//! Only a CREATE resolves, so no read materialises a key or changes what a later caller
//! sees.

use super::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState;

/// The alias KMS holds the Amazon Web Services managed key of this service under, in the
/// `alias/aws/<service-name>` form such a key is named by; the service name is this
/// service's own endpoint prefix (`smithy_query(query="service_info")`: `appflow`).
pub const AWS_MANAGED_KEY_ALIAS: &str = "alias/aws/appflow";

/// The ARN of the key a resource created in `region` with no `kmsArn` is encrypted under:
/// the Amazon Web Services managed key of this service, as KMS resolves
/// [`AWS_MANAGED_KEY_ALIAS`] — and that resolution is what creates the key the first time a
/// resource of that Region needs it.
///
/// The ONE place this service's default key is decided, shared by `CreateFlow`,
/// `CreateConnectorProfile` and the flow another service has AppFlow create
/// ([`ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::put_managed_flow`]), so
/// two resources of one Region cannot report two different managed keys and the key every
/// one of them names is a key KMS holds.
///
/// `store` is this service's own state, used only when the KMS store cannot be reached — an
/// engine that is not the shared in-memory one, or a KMS already at its own key ceiling:
/// nothing can then resolve the alias, so the resource records the key this service keeps
/// for the account
/// ([`ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::minted_kms_key_arn`])
/// rather than being refused a create AWS serves.
///
/// LOCKING: this takes the KMS store's lock and no other, and no KMS operation reaches into
/// this service's store, so the two can never be taken in opposite orders.
pub fn managed_kms_key_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &mut ComAmazonawsAppflowSandstoneconfigurationservicelambdaState,
    region: &str,
) -> String {
    match aws_managed_key_arn(engine, region) {
        Some(arn) => arn,
        None => store.minted_kms_key_arn(region),
    }
}

/// The ARN KMS reports for the Amazon Web Services managed key of this service at `region`'s
/// endpoint, or `None` when no KMS store on this engine can answer.
fn aws_managed_key_arn<Eng: Send + Sync + 'static>(engine: &Eng, region: &str) -> Option<String> {
    use ::service_com_amazonaws_kms_trentservice::state as kms_store;

    let keys = kms_store::service_state(engine)?;
    let alias = kms_store::alias_named_by(region, AWS_MANAGED_KEY_ALIAS)?;
    let mut keys = keys.lock();
    keys.associate_predefined_aws_alias(region, &alias)
        .map(|key| key.arn.clone())
}
