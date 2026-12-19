// SPDX-License-Identifier: CC0-1.0

//! `AWS::EC2::KeyPair`, as it lives in the Amazon EC2 service's own store.
//!
//! A key pair is a resource of Amazon EC2: `ec2:CreateKeyPair` creates one and hands the
//! caller the private half, `ec2:DescribeKeyPairs` reports the public half it kept, and
//! `ec2:DeleteKeyPair` removes it "by removing the public key from Amazon EC2". The record of
//! it lives in that service's state in the same shared engine, so this provider holds a handle
//! to THAT store and nothing of its own: a key pair this emulator holds is one Cloud Control
//! API resolves whichever API created it, a key pair created through this API is one
//! `ec2:DescribeKeyPairs` then reports and `ec2:RunInstances` accepts, and one Amazon EC2 no
//! longer holds is one Cloud Control API reports as not found.
//!
//! The resource model is the type's registry schema. Catalog source: the `AWS::EC2::KeyPair`
//! resource provider schema's `properties` — `KeyName`, `KeyType`, `KeyFormat`,
//! `PublicKeyMaterial`, `Tags` and the read-only `KeyPairId` and `KeyFingerprint`.
//! `primaryIdentifier` is `/properties/KeyName`, the name the REQUEST supplies, which is why
//! this type's identifier is read off the model rather than minted
//! (`crate::state::primary_identifiers`).
//!
//! `KeyFormat` is a property of the CALL rather than of the key pair: it chooses the encoding
//! of the private half `ec2:CreateKeyPair` returns to its caller, and nothing about the stored
//! record. Amazon EC2 keeps no private key at all — "the private key is returned ... and is
//! not stored" — so this path never reports one either: a key pair provisioned here is usable
//! as a launch key, and the private half of a generated one is answered by nobody, which is
//! the honest answer for a key the create did not hand back.

use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_ec2_amazonec2::ops::types::Tag;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use super::{text, Ec2State, NativeRefusal, NativeResourceProvider};

/// The `TypeName` this provider stands behind.
pub const TYPE_NAME: &str = "AWS::EC2::KeyPair";

/// The property that carries the type's primary identifier, which the schema's
/// `primaryIdentifier` points at (`/properties/KeyName`).
const IDENTIFIER_PROPERTY: &str = "KeyName";

/// The type of key the pair is of (`KeyType`), out of the owning service's own catalogue.
const KEY_TYPE: &str = "KeyType";

/// The encoding the private half is handed back in (`KeyFormat`) — a property of the call,
/// applied by nothing in the store; see this module's header.
const KEY_FORMAT: &str = "KeyFormat";

/// The public key an IMPORTED key pair is created from (`PublicKeyMaterial`), which the
/// schema declares write-only.
const PUBLIC_KEY_MATERIAL: &str = "PublicKeyMaterial";

/// The id Amazon EC2 assigned the key pair (`KeyPairId`), which the schema declares read-only.
const KEY_PAIR_ID: &str = "KeyPairId";

/// The fingerprint of the key material (`KeyFingerprint`), which the schema declares
/// read-only.
const KEY_FINGERPRINT: &str = "KeyFingerprint";

/// The key pair's tag set (`Tags`), a list of `{ Key, Value }` pairs.
const TAGS: &str = "Tags";

/// EVERY property this type's registry schema declares, which is the set a resource model of
/// it may carry and no more.
pub const DECLARED_PROPERTIES: &[&str] = &[
    KEY_FINGERPRINT,
    KEY_FORMAT,
    IDENTIFIER_PROPERTY,
    KEY_PAIR_ID,
    KEY_TYPE,
    PUBLIC_KEY_MATERIAL,
    TAGS,
];

/// The Amazon EC2 key pairs of one engine, as Cloud Control API resources.
pub struct KeyPairProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<Ec2State>,
}

impl KeyPairProvider {
    /// The provider for the Amazon EC2 store THIS engine carries, or `None` when it carries
    /// none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        ec2::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for KeyPairProvider {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The owning service's calls this provider's handler makes: `ec2:CreateKeyPair`, which
    /// generates a key pair, `ec2:ImportKeyPair`, which stores one the caller already holds,
    /// and `ec2:DeleteKeyPair`, which removes one.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["ec2:CreateKeyPair", "ec2:ImportKeyPair"];
        const REMOVE: &[&str] = &["ec2:DeleteKeyPair"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let store = self.state.lock();
        // A key pair is a resource of ONE Amazon EC2 Region, so the name is resolved in the
        // Region this request was made in and a key pair of another Region is not found here.
        let key_pair_id = store.key_pair_id_for_name(region, identifier)?;
        store.key_pairs.get(&key_pair_id).map(model)
    }

    /// The key pair's NAME, for a reference given as the id Amazon EC2 assigned it — the one
    /// secondary identifier this type's schema declares.
    fn identifier_of_secondary(&self, property: &str, value: &str) -> Option<String> {
        (property == KEY_PAIR_ID)
            .then(|| self.state.lock().key_pairs.get(value)?.info.key_name.clone())
            .flatten()
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let store = self.state.lock();
        // The owning store holds key pairs by id, and a Cloud Control listing pages over the
        // type's primary identifier — the NAME — so the window it is about to report is taken
        // in name order. Only the key pairs of THIS Region are listed, those being the
        // resources this Region holds.
        let mut held: Vec<(String, Value)> = store
            .key_pairs_in_region(region)
            .filter_map(|(_, record)| {
                let name = record.info.key_name.clone()?;
                after
                    .is_none_or(|after| name.as_str() > after)
                    .then(|| (name, model(record)))
            })
            .collect();
        held.sort_by(|(left, _), (right, _)| left.cmp(right));
        held.truncate(limit);
        held
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let desired = DesiredModel::read(identifier, properties, None)?;
        // The name is held to the owning service's own rule: "a unique name for the key pair.
        // Constraints: up to 255 ASCII characters" (`CreateKeyPairRequest$KeyName`), whose
        // bound is read from that service's own constant.
        if let Some(refused) = refused_key_pair_name(identifier) {
            return Err(NativeRefusal::Rejected(refused));
        }
        // The key material, OUTSIDE the store's guard: generating a key pair is work, and the
        // owning store is not held across it. A model that carries the PUBLIC key imports
        // that key instead, which is what `ec2:ImportKeyPair` does with one — read by the
        // owning service's own reader, so a key pair imported here is the key that service's
        // own import would have stored.
        let material = match &desired.public_key_material {
            Some(material) => {
                let imported = ec2::read_public_key_material(material.as_bytes(), identifier)
                    .ok_or_else(|| {
                        NativeRefusal::Invalid(format!(
                            "{PUBLIC_KEY_MATERIAL} must be the public key of an RSA or ED25519 \
                             key pair"
                        ))
                    })?;
                Material {
                    key_type: imported.key_type,
                    key_fingerprint: imported.key_fingerprint,
                    public_key: imported.public_key,
                }
            }
            None => {
                let generated = ec2::generate_key_pair(
                    desired.key_type,
                    ec2::KEY_FORMAT_PEM,
                    identifier,
                )
                .ok_or_else(|| {
                    NativeRefusal::Rejected(format!(
                        "a {} key pair could not be generated",
                        desired.key_type
                    ))
                })?;
                Material {
                    key_type: desired.key_type,
                    key_fingerprint: generated.key_fingerprint,
                    public_key: generated.public_key,
                }
            }
        };
        let mut store = self.state.lock();
        // "If a key with the specified name already exists, Amazon EC2 returns an error"
        // (`CreateKeyPair`), which is the verdict the handler reports as an existing resource.
        // Asked of THIS Region's key pairs: a name is unique within a Region, that service's
        // quota being stated per Region.
        if store.key_pair_id_for_name(region, identifier).is_some() {
            return Err(NativeRefusal::AlreadyExists);
        }
        // "You can have up to 5,000 key pairs per Amazon Web Services Region"
        // (`CreateKeyPair`) — the owning service's own quota, asked of its own store ceiling.
        if !store.has_key_pair_capacity() {
            return Err(NativeRefusal::AtCapacity(key_pair_limit_message()));
        }
        let stored = store
            .insert_key_pair(ec2::KeyPairSpec {
                key_name: identifier.to_string(),
                region: region.to_string(),
                key_type: material.key_type,
                key_fingerprint: material.key_fingerprint,
                public_key: material.public_key,
                tags: tag_list_of(&desired.tags),
                created_at: at,
            })
            .ok_or_else(|| NativeRefusal::AtCapacity(key_pair_limit_message()))?;
        Ok(model(&stored))
    }

    /// A key pair's every writable property is `createOnly` in its schema apart from its
    /// tags, so an update applies the tag set and nothing else.
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = at;
        let mut store = self.state.lock();
        let key_pair_id = store
            .key_pair_id_for_name(region, identifier)
            .ok_or(NativeRefusal::NotFound)?;
        let held = store
            .key_pairs
            .get(&key_pair_id)
            .ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredModel::read(identifier, properties, Some(&Held::of(held)))?;
        let tags = tag_list_of(&desired.tags);
        let held = store
            .key_pairs
            .get_mut(&key_pair_id)
            .ok_or(NativeRefusal::NotFound)?;
        held.info.tags = Some(tags);
        Ok(model(held))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = at;
        let mut store = self.state.lock();
        let key_pair_id = store
            .key_pair_id_for_name(region, identifier)
            .ok_or(NativeRefusal::NotFound)?;
        store
            .remove_key_pair(&key_pair_id)
            .map(|_| ())
            .ok_or(NativeRefusal::NotFound)
    }
}

/// Why the owning service would refuse `key_name` as the name of a key pair, or `None` for a
/// name it takes: the bound and the character class it publishes for the member
/// (`CreateKeyPairRequest$KeyName`), read from that service's own constants.
fn refused_key_pair_name(key_name: &str) -> Option<String> {
    if key_name.chars().count() > ec2::MAX_KEY_PAIR_NAME_CHARS {
        return Some(format!(
            "Value ({key_name}) for parameter {} is invalid. A key pair name accepts at most \
             {} characters",
            ec2::KEY_PAIR_NAME_PARAMETER,
            ec2::MAX_KEY_PAIR_NAME_CHARS
        ));
    }
    (!key_name.is_ascii()).then(|| {
        format!(
            "Value ({key_name}) for parameter {} is invalid. Character sets above ASCII are \
             not supported",
            ec2::KEY_PAIR_NAME_PARAMETER
        )
    })
}

/// The quota the owning service states for the key pairs one Region may hold, in its own
/// words: "you can have up to 5,000 key pairs per Amazon Web Services Region"
/// (`CreateKeyPair`), with the bound read from that service's own constant.
fn key_pair_limit_message() -> String {
    format!(
        "The maximum number of key pairs has been reached ({})",
        ec2::MAX_KEY_PAIRS
    )
}

/// The resource model one key pair renders as — the schema's properties the owning record
/// carries, and only those it HAS.
///
/// `PublicKeyMaterial` is not among them: the schema declares it write-only, so it is what a
/// caller sets and no read of the resource reports.
fn model(record: &ec2::KeyPairRecord) -> Value {
    let mut model = Map::new();
    if let Some(name) = &record.info.key_name {
        model.insert(IDENTIFIER_PROPERTY.to_string(), Value::from(name.clone()));
    }
    if let Some(key_pair_id) = &record.info.key_pair_id {
        model.insert(KEY_PAIR_ID.to_string(), Value::from(key_pair_id.clone()));
    }
    if let Some(key_type) = &record.info.key_type {
        model.insert(KEY_TYPE.to_string(), Value::from(key_type.clone()));
    }
    if let Some(fingerprint) = &record.info.key_fingerprint {
        model.insert(KEY_FINGERPRINT.to_string(), Value::from(fingerprint.clone()));
    }
    let tags: BTreeMap<String, String> = record
        .info
        .tags
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|tag| Some((tag.key.clone()?, tag.value.clone().unwrap_or_default())))
        .collect();
    if !tags.is_empty() {
        model.insert(TAGS.to_string(), super::tag_list(tags.iter()));
    }
    Value::Object(model)
}

/// The key material one create stores: the key itself, whether Amazon EC2 generated it or
/// read it out of the public key the model carried.
struct Material {
    /// The pair's `KeyType`, a word out of the owning service's own catalogue.
    key_type: &'static str,
    /// The fingerprint that service publishes for a key of this type.
    key_fingerprint: String,
    /// The public half it stores.
    public_key: String,
}

/// What the owning service already HOLDS for a key pair a model is read against: the values
/// the read-only properties may be carried with, and nothing else.
struct Held {
    /// The id Amazon EC2 assigned it.
    key_pair_id: String,
    /// The type of key it is of.
    key_type: String,
    /// The fingerprint of its material.
    key_fingerprint: String,
}

impl Held {
    /// What `record` holds, read off the stored record.
    fn of(record: &ec2::KeyPairRecord) -> Self {
        Self {
            key_pair_id: record.info.key_pair_id.clone().unwrap_or_default(),
            key_type: record.info.key_type.clone().unwrap_or_default(),
            key_fingerprint: record.info.key_fingerprint.clone().unwrap_or_default(),
        }
    }
}

/// What a resource model asks a key pair to be: the properties this path APPLIES.
struct DesiredModel {
    /// The type of key the pair is to be of, as a member of the owning service's own
    /// catalogue, so no request text reaches the store.
    key_type: &'static str,
    /// The public key the pair is IMPORTED from, or `None` for a pair Amazon EC2 generates.
    public_key_material: Option<String>,
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredModel {
    /// Read `properties` as the model of the key pair `identifier`, or state why the owning
    /// service would not take it.
    ///
    /// `held` is what the owning service already holds for the key pair, where one is there:
    /// the read-only properties may be CARRIED — every read reports them, so a model a client
    /// round-trips carries them — but only with the value the key pair already answers to. A
    /// CREATE has none to compare against, so a model that names one at all asks for a value
    /// nothing could have assigned yet.
    fn read(
        identifier: &str,
        properties: &Value,
        held: Option<&Held>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self {
            // "Default: rsa" (`CreateKeyPairRequest$KeyType`).
            key_type: ec2::KEY_TYPE_RSA,
            public_key_material: None,
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                IDENTIFIER_PROPERTY => super::require_value(property, value, identifier)?,
                KEY_PAIR_ID => {
                    super::require_held(TYPE_NAME, property, value, held.map(|held| held.key_pair_id.as_str()))?;
                }
                KEY_FINGERPRINT => {
                    super::require_held(
                        TYPE_NAME,
                        property,
                        value,
                        held.map(|held| held.key_fingerprint.as_str()),
                    )?;
                }
                KEY_TYPE => {
                    let requested = text(property, value)?;
                    match held {
                        // The type is settled when the pair is made: Amazon EC2 publishes no
                        // call that changes it.
                        Some(held) => super::require_value(property, value, &held.key_type)?,
                        None => {
                            desired.key_type =
                                ec2::key_pair_type(&requested).ok_or_else(|| {
                                    NativeRefusal::Invalid(invalid_key_type(&requested))
                                })?;
                        }
                    }
                }
                // The encoding of the private half `ec2:CreateKeyPair` hands its caller. It
                // is a property of that ANSWER rather than of the stored record — Amazon EC2
                // keeps no private key — so the value is read and held to that service's own
                // catalogue, and the pair it names is stored exactly as any other.
                KEY_FORMAT => {
                    let requested = text(property, value)?;
                    ec2::key_pair_format(&requested).ok_or_else(|| {
                        NativeRefusal::Invalid(invalid_key_format(&requested))
                    })?;
                }
                // The public key an IMPORT is made from: a pair created from one is the key
                // the caller already holds, which Amazon EC2 stores rather than generates.
                PUBLIC_KEY_MATERIAL => match held {
                    // The material is settled when the pair is made.
                    Some(_) => return Err(super::unsupported(TYPE_NAME, property)),
                    None => desired.public_key_material = Some(text(property, value)?),
                },
                TAGS => desired.tags = super::tag_set(value)?,
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(desired)
    }
}

/// How a model naming a key type outside the owning service's catalogue is refused: that
/// service's own published set, read from its model rather than restated here.
fn invalid_key_type(requested: &str) -> String {
    format!(
        "{KEY_TYPE} must be one of {}, not {requested}",
        ::service_com_amazonaws_ec2_amazonec2::ops::types::KEY_TYPE_VALUES.join(", ")
    )
}

/// How a model naming a key format outside the owning service's catalogue is refused; see
/// [`invalid_key_type`].
fn invalid_key_format(requested: &str) -> String {
    format!(
        "{KEY_FORMAT} must be one of {}, not {requested}",
        ::service_com_amazonaws_ec2_amazonec2::ops::types::KEY_FORMAT_VALUES.join(", ")
    )
}

/// The owning service's tag list, from the tag set a resource model carries.
fn tag_list_of(tags: &BTreeMap<String, String>) -> Vec<Tag> {
    tags.iter()
        .map(|(key, value)| Tag {
            key: Some(key.clone()),
            value: Some(value.clone()),
        })
        .collect()
}
