// SPDX-License-Identifier: CC0-1.0

//! `AWS::ElasticLoadBalancingV2::TrustStoreRevocation`: the revocation file a stack adds to the
//! trust store it names, added in Elastic Load Balancing itself.
//!
//! The type is no resource of that service's own. It is ONE revocation file in force in the
//! trust store it names — the certificate revocation list a mutual-TLS listener checks a client
//! certificate against — which `AddTrustStoreRevocations` adds ("Adds the specified revocation
//! file to the specified trust store") and `RemoveTrustStoreRevocations` takes away again. Its
//! two properties are that add's own members under the same names.
//!
//! ## The identity of one
//!
//! Elastic Load Balancing MINTS a `RevocationId` for the file it accepted, and every call that
//! addresses one revocation file — the removal, the read of its entries, the read of its bytes —
//! takes that id beside the trust store's ARN. So the resource's identity is that PAIR, joined
//! the way CloudFormation joins the parts of a composite primary identifier
//! ([`revocation_identity`]) and in the order that identifier states them — the id first, then the
//! trust store — and the id half of it is the one that service answered rather than anything a
//! naming rule could compute
//! ([`crate::state::template::identity_is_service_assigned`] names this type for that reason).
//!
//! ## Why it is really added
//!
//! The whole point of declaring one is that the trust store really stops trusting the
//! certificates the list revokes: `DescribeTrustStoreRevocations` answers for the file the stack
//! added, under the id the stack published, with the entries Elastic Load Balancing counted in
//! the object — a property of the OBJECT's bytes, which only a read of it can establish. So a
//! declaration naming an Amazon S3 object that service cannot read fails the RESOURCE, carrying
//! that service's own refusal, rather than being reported as deployed; and the stack's own
//! deletion takes the file off the trust store again.
//!
//! It lives beside [`super::elastic_load_balancing`], whose five types ARE resources of that
//! service, and reaches Elastic Load Balancing through that module's own call seam
//! ([`super::elastic_load_balancing::call_elb`]), so one place addresses that service.

use std::collections::BTreeMap;

use serde_json::Value;

use super::elastic_load_balancing::{call_elb, TRUST_STORE_NOT_FOUND};
use super::{xml_member_structures, Created, Refusal};
use crate::state::provisioner::{push_structure_list, QueryMember};
use crate::state::StoredResource;

/// The resource type this module provisions.
pub(in crate::state) const ELB_TRUST_STORE_REVOCATION: &str =
    "AWS::ElasticLoadBalancingV2::TrustStoreRevocation";

/// The property naming the trust store the file is added to, which is the member every call
/// about a revocation file addresses its trust store by (`AddTrustStoreRevocations$TrustStoreArn`).
const TRUST_STORE_ARN_PROPERTY: &str = "TrustStoreArn";

/// The property carrying the revocation files themselves, which is the member the add takes them
/// under (`AddTrustStoreRevocations$RevocationContents`).
const REVOCATION_CONTENTS_PROPERTY: &str = "RevocationContents";

/// Every property `AWS::ElasticLoadBalancingV2::TrustStoreRevocation` publishes: the trust store
/// and the revocation files. A declared property this list does not carry is REFUSED rather than
/// dropped, so a revocation is never reported as added with less than its declaration asked for.
///
/// Source: the type's own property set, which is `AddTrustStoreRevocations`' member list
/// (`smithy_query(query="operation",operation="AddTrustStoreRevocations")`) under the same names.
const TRUST_STORE_REVOCATION_PROPERTIES: &[&str] =
    &[REVOCATION_CONTENTS_PROPERTY, TRUST_STORE_ARN_PROPERTY];

/// The properties of this type that cannot change on the revocation file that EXISTS: both of
/// them. Elastic Load Balancing publishes no call that re-points a revocation file at another
/// object or moves one to another trust store — the add and the removal are all there is — so a
/// declaration stating either differently asks for a DIFFERENT revocation file, which the
/// deployment replaces ([`crate::state::template::replacement_properties`] reads this list rather
/// than carrying a second copy of it).
pub(in crate::state) const TRUST_STORE_REVOCATION_REPLACEMENT_PROPERTIES: &[&str] =
    TRUST_STORE_REVOCATION_PROPERTIES;

/// The properties the type's COMPOSITE primary identifier is made of, in the order that identifier
/// states them: the id that service minted for the file, then the trust store the file is in
/// ([`crate::state::template::composite_identity_properties`] reads this row).
pub(in crate::state) const TRUST_STORE_REVOCATION_IDENTITY: &[&str] =
    &[REVOCATION_ID_MEMBER, TRUST_STORE_ARN_PROPERTY];

/// The members of one declared revocation file, which are the members of the modelled
/// `RevocationContent` under the same names
/// (`smithy_query(query="shape",shape="RevocationContent")`): where the list is in Amazon S3, and
/// what kind of list it is.
const REVOCATION_CONTENT_MEMBERS: &[(&str, QueryMember)] = &[
    ("RevocationType", QueryMember::Scalar),
    ("S3Bucket", QueryMember::Scalar),
    ("S3Key", QueryMember::Scalar),
    ("S3ObjectVersion", QueryMember::Scalar),
];

/// The element an awsQuery list carries each entry under, which is the Smithy default every list
/// of that model uses.
const ENTRY: &str = "member";

/// The call that puts one revocation file in a trust store.
const ADD_TRUST_STORE_REVOCATIONS: &str = "AddTrustStoreRevocations";
/// The call that takes one out again.
const REMOVE_TRUST_STORE_REVOCATIONS: &str = "RemoveTrustStoreRevocations";
/// The read that answers which revocation files a trust store holds.
const DESCRIBE_TRUST_STORE_REVOCATIONS: &str = "DescribeTrustStoreRevocations";

/// The member every one of those calls names ONE revocation file by
/// (`TrustStoreRevocation$RevocationId`), and the list member the removal and the read select by.
const REVOCATION_ID_MEMBER: &str = "RevocationId";
/// The list the removal and the read take those ids under
/// (`RemoveTrustStoreRevocations$RevocationIds`).
const REVOCATION_IDS_MEMBER: &str = "RevocationIds";
/// The list the add reports the files it accepted under
/// (`AddTrustStoreRevocationsOutput$TrustStoreRevocations`).
const REPORTED_REVOCATIONS: &str = "TrustStoreRevocations";

/// The code Elastic Load Balancing refuses a call naming a revocation id a trust store holds no
/// file under with: the `awsQueryError` of `RevocationIdNotFoundException`, which the removal and
/// the read of one both answer.
const REVOCATION_ID_NOT_FOUND: &str = "RevocationIdNotFound";

/// Add the revocation file an `AWS::ElasticLoadBalancingV2::TrustStoreRevocation` declares to the
/// trust store it names — so a client that deployed the stack reads it back with
/// `DescribeTrustStoreRevocations`, and the trust store really stops trusting what the list
/// revokes.
///
/// `Err` is Elastic Load Balancing's own refusal: a trust store it does not hold, an Amazon S3
/// object it cannot fetch, bytes that are no revocation list, a trust store already holding as
/// many files as it may.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let declaration = Declaration::read(&resource.properties)?;
    let answered = declaration.add(ctx, region).await?;
    let revocation_id = accepted_revocation_id(&answered)?;
    Ok(Created {
        physical_resource_id: Some(revocation_identity(&declaration.trust_store, &revocation_id)),
        // The file publishes no `Fn::GetAtt` value of its own: what the type reports about it is
        // read back through that service's own read of the trust store's revocation files.
        attributes: BTreeMap::new(),
    })
}

/// Apply a CHANGED declaration — which no call of Elastic Load Balancing can do.
///
/// Both properties of the type are part of the revocation file's identity or of the object it was
/// read from, and that service publishes no call that re-points an existing file
/// ([`TRUST_STORE_REVOCATION_REPLACEMENT_PROPERTIES`]): the deployment REPLACES such a resource,
/// and `None` is the guard behind that — a change none of its calls can make is reported as NOT
/// applied rather than as a success that dropped the caller's change.
pub(super) fn update() -> Option<Created> {
    None
}

/// Take the revocation file the stack added off the trust store it was added to, so the trust
/// store holds exactly what it did before the resource was created.
///
/// A trust store Elastic Load Balancing no longer holds is already in the state the removal asks
/// for — the revocation files went with the trust store — and so is a revocation id it holds no
/// file under; both are judged on that service's own not-found CODE and never on a message.
/// Elastic Load Balancing takes no snapshot of a revocation file on the way out, there being no
/// such call, so a `Snapshot` deletion policy on one removes it with no snapshot invented for it.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    // Read off the identity the create PUBLISHED rather than re-validated: a declaration this
    // module refused added nothing, so there is nothing of it to take away.
    let Some((trust_store, revocation_id)) = identity_parts(&resource.physical_resource_id) else {
        return Ok(());
    };
    let parameters = vec![
        (TRUST_STORE_ARN_PROPERTY.to_string(), trust_store),
        (
            format!("{REVOCATION_IDS_MEMBER}.{ENTRY}.1"),
            revocation_id,
        ),
    ];
    match call_elb(ctx, region, REMOVE_TRUST_STORE_REVOCATIONS, &parameters).await {
        Ok(_) => Ok(()),
        Err(refusal) if gone(&refusal) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The revocation file's configuration as Elastic Load Balancing reports it, for drift detection.
///
/// `DescribeTrustStoreRevocations` is the read that answers which files a trust store holds, and
/// a trust store — or a revocation id — that service no longer holds is the file being GONE,
/// judged on its own not-found codes.
///
/// Of what the read reports, the one property of the DECLARATION it names is the trust store the
/// file is in: that service reports a file's id, its type and the entries it counted, and the
/// Amazon S3 object the list was read from is a member of no read at all — so the location
/// establishes nothing rather than being guessed at, [`super::super::drift`] comparing only the
/// properties BOTH sides name.
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Some((trust_store, revocation_id)) = identity_parts(&resource.physical_resource_id) else {
        return Ok(None);
    };
    let parameters = vec![
        (TRUST_STORE_ARN_PROPERTY.to_string(), trust_store.clone()),
        (
            format!("{REVOCATION_IDS_MEMBER}.{ENTRY}.1"),
            revocation_id.clone(),
        ),
    ];
    let answered = match call_elb(ctx, region, DESCRIBE_TRUST_STORE_REVOCATIONS, &parameters).await
    {
        Ok(answered) => answered,
        Err(refusal) if gone(&refusal) => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    if !reported_revocation_ids(&answered).contains(&revocation_id) {
        return Ok(None);
    }
    let mut reported = ::serde_json::Map::new();
    reported.insert(
        TRUST_STORE_ARN_PROPERTY.to_string(),
        Value::String(trust_store),
    );
    Ok(Some(Value::Object(reported)))
}

/// Whether a refusal says the revocation file is no longer there at all: either that service
/// holds no trust store under the ARN, or that trust store holds no file under the id.
fn gone(refusal: &Refusal) -> bool {
    refusal.code == TRUST_STORE_NOT_FOUND || refusal.code == REVOCATION_ID_NOT_FOUND
}

/// The physical resource id of one revocation file: the id Elastic Load Balancing minted for it
/// and the trust store it is in, joined the way CloudFormation joins the parts of a composite
/// primary identifier and in the order that identifier states them
/// ([`TRUST_STORE_REVOCATION_IDENTITY`]).
pub(in crate::state) fn revocation_identity(trust_store_arn: &str, revocation_id: &str) -> String {
    format!(
        "{revocation_id}{}{trust_store_arn}",
        crate::state::template::COMPOSITE_IDENTITY_SEPARATOR
    )
}

/// The trust store and the revocation id one such identity names, or `None` for a value that
/// names no pair — which is what a resource whose create never answered carries, so nothing is
/// asked of Elastic Load Balancing about it.
///
/// Split at the FIRST separator: the id is one token and the trust store's ARN is the rest, so an
/// ARN carrying a separator of its own cannot move the split.
fn identity_parts(physical_resource_id: &str) -> Option<(String, String)> {
    let (revocation_id, trust_store) =
        physical_resource_id.split_once(crate::state::template::COMPOSITE_IDENTITY_SEPARATOR)?;
    (!trust_store.is_empty() && !revocation_id.is_empty())
        .then(|| (trust_store.to_string(), revocation_id.to_string()))
}

/// The id Elastic Load Balancing minted for the file the add accepted, which is this resource's
/// identity.
///
/// An answer reporting none is a refusal rather than a file with no handle: nothing a client could
/// address would have been added, and the stack would publish an identifier no call of that
/// service takes.
fn accepted_revocation_id(answered: &str) -> Result<String, Refusal> {
    reported_revocation_ids(answered)
        .into_iter()
        .next()
        .ok_or_else(|| Refusal {
            code: "InvalidRequest".to_string(),
            message: format!(
                "Elastic Load Balancing reported no {REVOCATION_ID_MEMBER} for the \
                 {ELB_TRUST_STORE_REVOCATION} it added, which is what a reference to this \
                 resource resolves to"
            ),
        })
}

/// The revocation ids one of that service's answers reports, in the order it reported them.
fn reported_revocation_ids(answered: &str) -> Vec<String> {
    xml_member_structures(answered, REPORTED_REVOCATIONS)
        .into_iter()
        .filter_map(|entry| {
            let reported = entry.get(REVOCATION_ID_MEMBER)?;
            let text = match reported {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                _ => return None,
            };
            (!text.is_empty()).then_some(text)
        })
        .collect()
}

/// One declaration of this type, read into the two things the add takes: the trust store the file
/// goes in, and the revocation files to put there.
struct Declaration {
    /// The trust store the declaration names.
    trust_store: String,
    /// The revocation files it names, in the declared order.
    contents: Vec<Value>,
}

impl Declaration {
    /// The declaration as the add takes it, or the refusal a declaration that names no trust store
    /// or no revocation file earns — which is the model validation a provider runs before it calls
    /// anybody, so nothing is asked of Elastic Load Balancing for one.
    fn read(properties: &Value) -> Result<Self, Refusal> {
        if let Value::Object(declared) = properties {
            if let Some(property) = declared
                .keys()
                .find(|property| !TRUST_STORE_REVOCATION_PROPERTIES.contains(&property.as_str()))
            {
                return Err(Refusal {
                    code: "NotImplemented".to_string(),
                    message: format!(
                        "this emulator does not apply the {property} property of \
                         {ELB_TRUST_STORE_REVOCATION}"
                    ),
                });
            }
        }
        let trust_store =
            trust_store_of(properties).ok_or_else(|| required(TRUST_STORE_ARN_PROPERTY))?;
        let contents = declared_contents(properties);
        if contents.is_empty() {
            return Err(required(REVOCATION_CONTENTS_PROPERTY));
        }
        Ok(Self {
            trust_store,
            contents,
        })
    }

    /// Put the declared revocation files in the trust store, which is ONE call: the add takes the
    /// whole `RevocationContents` list as its own member, so a declaration naming more files than
    /// that call accepts earns that service's own refusal of the request rather than being split
    /// into calls it never made.
    async fn add(
        &self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
    ) -> Result<String, Refusal> {
        let mut parameters = vec![(
            TRUST_STORE_ARN_PROPERTY.to_string(),
            self.trust_store.clone(),
        )];
        push_structure_list(
            &mut parameters,
            REVOCATION_CONTENTS_PROPERTY,
            ENTRY,
            REVOCATION_CONTENT_MEMBERS,
            &Value::Array(self.contents.clone()),
            ELB_TRUST_STORE_REVOCATION,
        )?;
        call_elb(ctx, region, ADD_TRUST_STORE_REVOCATIONS, &parameters).await
    }
}

/// The trust store a declaration names, or `None` for one that names none.
fn trust_store_of(properties: &Value) -> Option<String> {
    properties
        .get(TRUST_STORE_ARN_PROPERTY)
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
        .map(ToString::to_string)
}

/// The revocation files a declaration names, in the declared order.
///
/// A declaration that states ONE file without the sequence syntax names that one file, which is
/// the reading every list of a template takes ([`crate::state::provisioner::push_list`]); an entry
/// that is no structure at all, and a declaration whose property is absent or null, name none.
fn declared_contents(properties: &Value) -> Vec<Value> {
    let Some(declared) = properties
        .get(REVOCATION_CONTENTS_PROPERTY)
        .filter(|value| !value.is_null())
    else {
        return Vec::new();
    };
    let entries: Vec<&Value> = match declared {
        Value::Array(values) => values.iter().collect(),
        single => vec![single],
    };
    entries
        .into_iter()
        .filter(|entry| entry.is_object())
        .cloned()
        .collect()
}

/// The refusal a declaration missing a property its type requires earns, naming the property.
fn required(property: &str) -> Refusal {
    Refusal {
        code: "InvalidRequest".to_string(),
        message: format!("{ELB_TRUST_STORE_REVOCATION} requires the {property} property"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a declaration that names no trust store or no revocation file, or a property this
    /// module does not apply, is refused before anything is asked of the owning service.
    #[test]
    fn an_incomplete_declaration_is_refused() {
        let trust_store = "arn:aws:elasticloadbalancing:us-west-2:000000000000:truststore/mtls/0123456789abcdef";
        let content = serde_json::json!({"S3Bucket": "crls", "S3Key": "revoked.pem"});
        let cases: &[(&str, Value)] = &[
            ("no properties at all", Value::Null),
            (
                "no trust store",
                serde_json::json!({ "RevocationContents": [content.clone()] }),
            ),
            (
                "an empty trust store",
                serde_json::json!({
                    "TrustStoreArn": "",
                    "RevocationContents": [content.clone()],
                }),
            ),
            (
                "no revocation contents",
                serde_json::json!({ "TrustStoreArn": trust_store }),
            ),
            (
                "an empty revocation content list",
                serde_json::json!({ "TrustStoreArn": trust_store, "RevocationContents": [] }),
            ),
            (
                "a revocation content that is no structure",
                serde_json::json!({
                    "TrustStoreArn": trust_store,
                    "RevocationContents": ["s3://crls/revoked.pem"],
                }),
            ),
            (
                "a property this module does not apply",
                serde_json::json!({
                    "TrustStoreArn": trust_store,
                    "RevocationContents": [content.clone()],
                    "Tags": [],
                }),
            ),
        ];
        for (case, properties) in cases {
            let read = Declaration::read(properties);
            let reported = read
                .as_ref()
                .err()
                .map(|refusal| refusal.message.clone())
                .unwrap_or_default();
            assert!(
                read.is_err(),
                "case {case:?}: expected a refusal naming what is missing, got a declaration \
                 ({reported:?})"
            );
        }
        // A declaration stating ONE file without the sequence syntax names that one file.
        for (case, declared) in [
            ("a list of one file", serde_json::json!([content.clone()])),
            ("one file stated alone", content.clone()),
        ] {
            let read = Declaration::read(&serde_json::json!({
                "TrustStoreArn": trust_store,
                "RevocationContents": declared,
            }));
            let parts = read
                .as_ref()
                .ok()
                .map(|declaration| (declaration.trust_store.clone(), declaration.contents.clone()));
            assert_eq!(
                parts,
                Some((trust_store.to_string(), vec![content.clone()])),
                "case {case:?}: expected the trust store and its one revocation file, got \
                 {parts:?}"
            );
        }
    }

    /// RULE: the resource's identity is the trust store and the id Elastic Load Balancing minted,
    /// and the pair reads back out of it unchanged however many separators the ARN half carries.
    #[test]
    fn the_identity_is_the_trust_store_and_the_minted_id() {
        // (case, the trust store, the minted id)
        let cases: &[(&str, &str, &str)] = &[
            (
                "a trust store ARN and a one-digit id",
                "arn:aws:elasticloadbalancing:us-west-2:000000000000:truststore/mtls/0123456789abcdef",
                "1",
            ),
            (
                "a longer minted id",
                "arn:aws:elasticloadbalancing:eu-west-1:000000000000:truststore/other/fedcba9876543210",
                "4815162342",
            ),
        ];
        for (case, trust_store, revocation_id) in cases {
            let identity = revocation_identity(trust_store, revocation_id);
            let read = identity_parts(&identity);
            assert_eq!(
                read,
                Some((trust_store.to_string(), revocation_id.to_string())),
                "case {case:?}: expected {revocation_id}|{trust_store} to read back as its pair, \
                 got {read:?} from {identity:?}"
            );
        }
        for (case, identity) in [
            ("a value carrying no separator", "arn:aws:elasticloadbalancing:us-west-2:000000000000:truststore/mtls/0123456789abcdef"),
            ("a value with no trust store half", "7|"),
            ("a value with no id half", "|arn:aws:elasticloadbalancing:us-west-2:000000000000:truststore/mtls/0123456789abcdef"),
            ("an empty value", ""),
        ] {
            let read = identity_parts(identity);
            assert!(
                read.is_none(),
                "case {case:?}: expected {identity:?} to name no pair, got {read:?}"
            );
        }
    }

    /// RULE: the revocation id a create publishes is the one the owning service reported for the
    /// file it accepted, whatever shape its answer carries the value in; an answer reporting none
    /// is a refusal rather than a file with no handle.
    #[test]
    fn the_published_id_is_the_one_the_service_reported() {
        let answered = "<AddTrustStoreRevocationsResponse><AddTrustStoreRevocationsResult>\
             <TrustStoreRevocations><member>\
             <TrustStoreArn>arn:aws:elasticloadbalancing:us-west-2:000000000000:truststore/mtls/0123456789abcdef</TrustStoreArn>\
             <RevocationId>3</RevocationId><RevocationType>CRL</RevocationType>\
             <NumberOfRevokedEntries>2</NumberOfRevokedEntries>\
             </member></TrustStoreRevocations>\
             </AddTrustStoreRevocationsResult></AddTrustStoreRevocationsResponse>";
        let read = accepted_revocation_id(answered).ok();
        assert_eq!(
            read,
            Some("3".to_string()),
            "case \"one accepted file\": expected the reported RevocationId, got {read:?}"
        );
        for (case, document) in [
            (
                "an answer carrying no revocations",
                "<AddTrustStoreRevocationsResponse/>",
            ),
            (
                "an answer carrying an empty list",
                "<AddTrustStoreRevocationsResponse><TrustStoreRevocations/>\
                 </AddTrustStoreRevocationsResponse>",
            ),
            (
                "an entry carrying no id",
                "<AddTrustStoreRevocationsResponse><TrustStoreRevocations><member>\
                 <RevocationType>CRL</RevocationType></member></TrustStoreRevocations>\
                 </AddTrustStoreRevocationsResponse>",
            ),
        ] {
            let read = accepted_revocation_id(document);
            assert!(
                read.is_err(),
                "case {case:?}: expected a refusal rather than an identity, got {read:?}"
            );
        }
    }
}
