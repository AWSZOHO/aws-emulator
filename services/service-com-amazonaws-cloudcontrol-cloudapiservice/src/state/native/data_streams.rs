// SPDX-License-Identifier: CC0-1.0

//! `AWS::Kinesis::Stream` and `AWS::Kinesis::StreamConsumer`, as they live in the Amazon
//! Kinesis Data Streams service's own store.
//!
//! A data stream is a resource of that service: `kinesis:CreateStream` makes one,
//! `kinesis:DescribeStreamSummary` reports it, `kinesis:ListStreams` enumerates them and
//! `kinesis:DeleteStream` removes one. A registered CONSUMER lives INSIDE the stream it reads:
//! `kinesis:RegisterStreamConsumer` registers it with the stream its `StreamARN` names,
//! `kinesis:DescribeStreamConsumer` reports it, `kinesis:ListStreamConsumers` enumerates the
//! consumers of one stream and `kinesis:DeregisterStreamConsumer` takes it off. The records of
//! both live in that service's state in the same shared engine, so these providers hold a
//! handle to THAT store and nothing of their own: a stream or a consumer this emulator holds
//! is one Cloud Control API resolves whichever API created it, and one that service no longer
//! holds is one Cloud Control API reports as not found.
//!
//! ## What identifies each of them
//!
//! A stream is addressed by its NAME inside its Region — every Kinesis operation takes a
//! `StreamName` or the ARN built from it — which is what its schema points `primaryIdentifier`
//! at (`/properties/Name`). A consumer is addressed by the `ConsumerARN` that service
//! GENERATED for it: "Kinesis Data Streams generates an ARN for it. You need this ARN to be
//! able to call SubscribeToShard", and "If you delete a consumer and then create a new one with
//! the same name, it won't have the same ARN. That's because consumer ARNs contain the creation
//! timestamp" (`Consumer$ConsumerARN`) — so no desired state can carry it and this provider
//! ASSIGNS it ([`NativeResourceProvider::assigned_identifier`]), exactly as the schema's
//! `readOnly` `/properties/ConsumerARN` says.
//!
//! ## What a resource model of each type carries
//!
//! The resource model is the type's registry schema. Catalog source: the properties the
//! workspace records for each type (the set CloudFormation carries to that service's own calls,
//! `::service_com_amazonaws_cloudformation_cloudformation::state::provisioner`) — for a stream
//! its name, its capacity mode and shard count, its retention window, its server-side
//! encryption and its tags, beside the read-only `Arn`; for a consumer its own name, the stream
//! it is registered with and its tags, beside the read-only ARN, status and registration
//! instant that service fills in.
//!
//! A consumer type declares NO `update` handler at all
//! (`::service_common::cfn_provisioning`), so no patch of one ever reaches this provider: the
//! action is refused before any handler runs ([`crate::state::type_supports_action`]). The
//! implementation below states that too, by applying nothing a model asks to change.

use ::std::collections::{BTreeMap, HashMap};
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_kinesis_kinesis_20131202::state as kinesis;

use super::{require_value, KinesisState, NativeRefusal, NativeResourceProvider};

/// The `TypeName` the stream provider stands behind.
pub const STREAM_TYPE_NAME: &str = "AWS::Kinesis::Stream";

/// The `TypeName` the consumer provider stands behind.
pub const CONSUMER_TYPE_NAME: &str = "AWS::Kinesis::StreamConsumer";

/// The property that carries a stream's primary identifier, which its schema points
/// `primaryIdentifier` at (`/properties/Name`).
const NAME: &str = "Name";

/// The stream's own ARN (`Arn`), which its schema declares read-only.
const ARN: &str = "Arn";

/// How many shards the stream is provisioned with (`ShardCount`) — the member `CreateStream`
/// takes under that same name, reported back as the open shards the stream holds.
const SHARD_COUNT: &str = "ShardCount";

/// The capacity mode the stream is of (`StreamModeDetails`), with the one member its structure
/// carries — as `CreateStreamInput$StreamModeDetails` spells both.
const STREAM_MODE_DETAILS: &str = "StreamModeDetails";
const STREAM_MODE: &str = "StreamMode";

/// How long a record stays in the stream (`RetentionPeriodHours`).
const RETENTION_PERIOD_HOURS: &str = "RetentionPeriodHours";

/// The server-side encryption the stream's records are written under (`StreamEncryption`),
/// with the two members `StartStreamEncryption` takes under those same names.
const STREAM_ENCRYPTION: &str = "StreamEncryption";
const ENCRYPTION_TYPE: &str = "EncryptionType";
const KEY_ID: &str = "KeyId";

/// The tag set either type carries (`Tags`), a list of `{ Key, Value }` pairs.
const TAGS: &str = "Tags";

/// The fewest and the most characters a stream's and a consumer's name may carry, and the
/// characters either may be made of: the domain the OWNING service's model gives `StreamName`
/// and `ConsumerName` alike (`@length(min: 1, max: 128)`, `@pattern ^[a-zA-Z0-9_.-]+$`), so
/// nothing is created here under a name that service's own API would refuse.
const MAX_NAME_CHARACTERS: usize = 128;

/// Whether `name` is made of the characters that pattern admits: letters, digits and the three
/// punctuation characters, and nothing else.
fn is_named(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARACTERS
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-'))
}

/// The refusal for a name outside that domain, naming the property it arrived under.
fn unnamed(property: &str) -> NativeRefusal {
    NativeRefusal::Invalid(format!(
        "{property} must be 1 to {MAX_NAME_CHARACTERS} characters of letters, digits, '_', '.' \
         and '-'"
    ))
}

/// EVERY property the stream type's registry schema declares, which is the set a resource
/// model of it may carry and no more.
pub const STREAM_DECLARED_PROPERTIES: &[&str] = &[
    ARN,
    NAME,
    RETENTION_PERIOD_HOURS,
    SHARD_COUNT,
    STREAM_ENCRYPTION,
    STREAM_MODE_DETAILS,
    TAGS,
];

/// The consumer's own name inside its stream (`ConsumerName`), which
/// `RegisterStreamConsumerInput$ConsumerName` spells identically.
const CONSUMER_NAME: &str = "ConsumerName";

/// The ARN that service generated for the consumer (`ConsumerARN`), which its schema points
/// `primaryIdentifier` at and declares read-only.
const CONSUMER_ARN: &str = "ConsumerARN";

/// The consumer's status (`ConsumerStatus`), which its schema declares read-only: `CREATING`
/// until the registration settles, `ACTIVE` from then on.
const CONSUMER_STATUS: &str = "ConsumerStatus";

/// When that service registered the consumer (`ConsumerCreationTimestamp`), read-only too.
const CONSUMER_CREATION_TIMESTAMP: &str = "ConsumerCreationTimestamp";

/// The stream the consumer is registered with (`StreamARN`), which its schema declares
/// create-only — a consumer reads ONE stream, and one registered with another is another
/// consumer.
const STREAM_ARN: &str = "StreamARN";

/// EVERY property the consumer type's registry schema declares.
pub const CONSUMER_DECLARED_PROPERTIES: &[&str] = &[
    CONSUMER_ARN,
    CONSUMER_CREATION_TIMESTAMP,
    CONSUMER_NAME,
    CONSUMER_STATUS,
    STREAM_ARN,
    TAGS,
];

/// The Amazon Kinesis Data Streams data streams of one engine, as Cloud Control API resources.
pub struct StreamProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<KinesisState>,
}

impl StreamProvider {
    /// The provider for the Amazon Kinesis Data Streams store THIS engine carries, or `None`
    /// when it carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        kinesis::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for StreamProvider {
    fn type_name(&self) -> &'static str {
        STREAM_TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        NAME
    }

    /// The owning service's calls this provider's handler makes: the create that opens the
    /// stream and the calls that configure the stream it opened, the tagging an update
    /// applies, and the delete that removes one.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &[
            "kinesis:CreateStream",
            "kinesis:IncreaseStreamRetentionPeriod",
            "kinesis:StartStreamEncryption",
            "kinesis:AddTagsToStream",
        ];
        const CHANGE: &[&str] = &[
            "kinesis:AddTagsToStream",
            "kinesis:RemoveTagsFromStream",
            "kinesis:IncreaseStreamRetentionPeriod",
            "kinesis:DecreaseStreamRetentionPeriod",
        ];
        const REMOVE: &[&str] = &["kinesis:DeleteStream"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_UPDATE => CHANGE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The stream's own ARN, as the OWNING service builds it from the Region and the name.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        Some(kinesis::stream_arn(region, identifier))
    }

    /// The name the stream a create describes will answer to, for a model that names NONE: the
    /// property that carries this type's primary identifier is optional in its schema, exactly
    /// as it is in a template — where "if you don't specify a name, CloudFormation generates a
    /// unique physical ID" — so a model without it is a stream whose name is picked here.
    ///
    /// `None` for a model that DOES name the stream, which is then identified by the name it
    /// carries like every other type's resource ([`crate::state::derive_identifier`]).
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = region;
        if properties.get(NAME).and_then(Value::as_str).is_some() {
            return None;
        }
        // A data stream is no FIFO resource, so the generated name carries no suffix.
        Some(super::generated_name(false, ""))
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let now = SystemTime::now();
        self.state
            .lock()
            .stream_in(now, region, identifier)
            .map(stream_model)
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let now = SystemTime::now();
        // The owning store's own total order over the streams of a Region is by name, which
        // IS the order a Cloud Control listing of this type pages over — so the window below
        // is the page it reports.
        self.state
            .lock()
            .streams_ordered_in(now, region)
            .into_iter()
            .filter(|stream| after.is_none_or(|after| stream.name.as_str() > after))
            .take(limit)
            .map(|stream| (stream.name.clone(), stream_model(stream)))
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let arn = kinesis::stream_arn(region, identifier);
        let desired = DesiredStream::read(identifier, &arn, properties, None)?;
        // The name the stream will answer to is held to the domain the owning service publishes
        // for a `StreamName`, before anything is built from it.
        if !is_named(identifier) {
            return Err(unnamed(NAME));
        }
        let mut store = self.state.lock();
        // What the clock already owes that store, so a create never collides with a stream
        // whose removal has already fallen due.
        store.drop_removed_streams(at);
        if store.stream_in(at, region, identifier).is_some() {
            return Err(NativeRefusal::AlreadyExists);
        }
        let on_demand = desired.stream_mode == kinesis::STREAM_MODE_ON_DEMAND;
        // "For the data streams with a provisioned mode, you must specify the number of shards
        // for the data stream", while an on-demand stream's shard count is that service's own
        // to manage — the two pairings its create refuses, in its own words.
        let shard_count = match (on_demand, desired.shard_count) {
            (true, Some(_)) => {
                return Err(NativeRefusal::Rejected(
                    kinesis::ON_DEMAND_SHARD_COUNT_MESSAGE.to_string(),
                ));
            }
            (true, None) => kinesis::ON_DEMAND_INITIAL_SHARDS,
            (false, None) => {
                return Err(NativeRefusal::Rejected(
                    kinesis::PROVISIONED_SHARD_COUNT_MESSAGE.to_string(),
                ));
            }
            (false, Some(requested)) if requested < 1 => {
                return Err(NativeRefusal::Invalid(format!(
                    "{SHARD_COUNT} must be a positive whole number"
                )));
            }
            (false, Some(requested)) => u32::try_from(requested).unwrap_or(u32::MAX),
        };
        // The quotas that service states for the shards and the on-demand streams one account
        // and Region may hold, counted BEFORE any shard map is allocated, in its own words.
        let (shard_limit, open_shard_count) = store.shard_quota_in(at, region);
        let requested = i32::try_from(shard_count).unwrap_or(i32::MAX);
        if open_shard_count.saturating_add(requested) > shard_limit {
            return Err(NativeRefusal::AtCapacity(
                kinesis::shard_limit_exceeded_message(
                    region,
                    open_shard_count,
                    shard_limit,
                    requested,
                ),
            ));
        }
        if on_demand {
            let held = store.on_demand_streams_held_in(at, region);
            if held >= kinesis::MAX_ON_DEMAND_STREAMS_PER_REGION {
                return Err(NativeRefusal::AtCapacity(
                    kinesis::on_demand_stream_ceiling_exceeded_message(held),
                ));
            }
        }
        // The shard map: one shard per unit of capacity, covering the hash key space in
        // contiguous equal slices, as that service's own create tiles it.
        let shards = kinesis::hash_key_ranges(shard_count)
            .into_iter()
            .enumerate()
            .map(|(index, (starting_hash_key, ending_hash_key))| {
                let index = u32::try_from(index).unwrap_or(u32::MAX);
                kinesis::ShardRecord::open_at(index, at, starting_hash_key, ending_hash_key)
            })
            .collect();
        let mut stream = kinesis::Stream {
            name: identifier.to_string(),
            region: region.to_string(),
            arn,
            stream_mode: desired.stream_mode.clone(),
            shards,
            retention_period_hours: desired
                .retention_period_hours
                .unwrap_or(kinesis::DEFAULT_RETENTION_PERIOD_HOURS),
            created_at: at,
            // CREATING is not terminal: the stream is owed ACTIVE, and the instant that is due
            // is stored rather than slept on, exactly as that service's own create arms it.
            active_at: at + kinesis::ACTIVATION_DELAY,
            encryption_type: kinesis::ENCRYPTION_TYPE_NONE.to_string(),
            key_id: None,
            // Shard-level metrics are `EnableEnhancedMonitoring`'s to turn on.
            shard_level_metrics: Vec::new(),
            warm_throughput_mi_bps: None,
            max_record_size_in_ki_b: kinesis::DEFAULT_MAX_RECORD_SIZE_KI_B,
            record_distribution_strategy: None,
            deleted_at: None,
            updating_until: None,
            reshards: Vec::new(),
            mode_switches: Vec::new(),
            encryption_starts: Vec::new(),
            encryption_stops: Vec::new(),
            tags: desired.tags.clone().into_iter().collect(),
            // No consumer is registered with the stream until a registration registers one,
            // and a resource-based policy is `PutResourcePolicy`'s to attach.
            consumers: Vec::new(),
            policy: None,
        };
        // Server-side encryption is `StartStreamEncryption`'s to turn on, which is the second
        // call this handler makes on the stream its create opened.
        if let Some((_, key_id)) = desired.encryption.as_ref() {
            stream.start_encryption(key_id, at);
        }
        let model = stream_model(&stream);
        store
            .streams
            .insert(kinesis::RegionalName::new(region, identifier), stream);
        Ok(model)
    }

    /// A stream's `Name` is its identity; what this path APPLIES to a stream that exists is
    /// its retention window and its tag set, which are the calls that service publishes for a
    /// live stream. Every other property is held to the value a read of the stream reports.
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let arn = kinesis::stream_arn(region, identifier);
        let mut store = self.state.lock();
        store.drop_removed_streams(at);
        let held = store
            .stream_in(at, region, identifier)
            .ok_or(NativeRefusal::NotFound)?;
        let reported = stream_model(held);
        // "For successful operation, the resource must be in the ACTIVE state": the tagging and
        // retention calls this path makes are refused by the owning service on a stream whose
        // create, whose removal or whose re-tiling is still due, so a patch landing then is
        // refused in that service's own words rather than applied.
        let status = held.status(at);
        if status != kinesis::STREAM_ACTIVE {
            return Err(NativeRefusal::Rejected(
                kinesis::stream_not_active_message(identifier, status),
            ));
        }
        let desired = DesiredStream::read(identifier, &arn, properties, Some(&reported))?;
        let stream = store
            .resolve_stream_mut(at, region, Some(identifier), None)
            .map_err(|_| NativeRefusal::NotFound)?;
        if let Some(hours) = desired.retention_period_hours {
            stream.retention_period_hours = hours;
        }
        stream.tags = desired.tags.into_iter().collect();
        Ok(stream_model(stream))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let mut store = self.state.lock();
        store.drop_removed_streams(at);
        let Some(stream) = store.stream_in(at, region, identifier) else {
            return Err(NativeRefusal::NotFound);
        };
        let stream_arn = stream.arn.clone();
        let registered = stream.consumers.len();
        // "If you don't specify a value for this parameter, or if you set it to false, and the
        // stream has registered consumers, the call to DeleteStream fails with a
        // ResourceInUseException" (`DeleteStreamInput$EnforceConsumerDeletion`): the consumers
        // registered with the stream stand in the way of removing it, and the delete this
        // handler makes names no such enforcement.
        if registered > 0 {
            return Err(NativeRefusal::Rejected(
                kinesis::stream_has_consumers_message(identifier),
            ));
        }
        // ...and so do the delivery channels sourcing from it, which that service's own delete
        // refuses for in the same way.
        if !store.channels_sourcing(&stream_arn).is_empty() {
            return Err(NativeRefusal::Rejected(
                kinesis::stream_has_channels_message(identifier),
            ));
        }
        let stream = store
            .resolve_stream_mut(at, region, Some(identifier), None)
            .map_err(|_| NativeRefusal::NotFound)?;
        // DELETING is not terminal either: the removal is owed, and the instant it falls due
        // at is stored rather than slept on.
        stream.deleted_at = Some(at + kinesis::DELETION_DELAY);
        Ok(())
    }
}

/// What a resource model asks a data stream to be: the properties this path APPLIES.
struct DesiredStream {
    /// The capacity mode it is of.
    stream_mode: String,
    /// How many shards a provisioned stream is opened with.
    shard_count: Option<i32>,
    /// The retention window it keeps records for.
    retention_period_hours: Option<i32>,
    /// The server-side encryption to turn on, as `(EncryptionType, KeyId)`.
    encryption: Option<(String, String)>,
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredStream {
    /// Read `properties` as the model of the stream `identifier`, or state why the owning
    /// service would not take it.
    ///
    /// `reported` is what a read of the stream reports, where one exists: a property this path
    /// does not apply may be CARRIED — every read reports it, so a model a client round-trips
    /// carries it — but only with the value the stream already answers to.
    fn read(
        identifier: &str,
        arn: &str,
        properties: &Value,
        reported: Option<&Value>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{STREAM_TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self {
            stream_mode: String::new(),
            shard_count: None,
            retention_period_hours: None,
            encryption: None,
            tags: BTreeMap::new(),
        };
        let mut declared_mode: Option<String> = None;
        for (property, value) in model {
            match property.as_str() {
                NAME => require_value(property, value, identifier)?,
                ARN => require_value(property, value, arn)?,
                SHARD_COUNT => desired.shard_count = Some(whole_number(property, value)?),
                STREAM_MODE_DETAILS => declared_mode = Some(stream_mode(value)?),
                RETENTION_PERIOD_HOURS => {
                    desired.retention_period_hours = Some(retention_hours(property, value)?);
                }
                STREAM_ENCRYPTION => desired.encryption = Some(encryption(value)?),
                TAGS => desired.tags = super::tag_set(value)?,
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {STREAM_TYPE_NAME}"
                    )));
                }
            }
        }
        if desired.tags.len() > kinesis::MAX_STREAM_TAGS {
            return Err(NativeRefusal::Rejected(kinesis::tag_ceiling_message(
                arn,
                kinesis::MAX_STREAM_TAGS,
            )));
        }
        if kinesis::names_reserved_tag_key(desired.tags.keys().map(String::as_str)) {
            return Err(NativeRefusal::Rejected(
                kinesis::RESERVED_TAG_KEYS_MESSAGE.to_string(),
            ));
        }
        // A model that names no capacity mode is of the mode its own shard count implies: a
        // model that sizes its shard map has named the provisioned mode by naming a count, and
        // one that names none has left the shards to that service, which is the on-demand mode.
        desired.stream_mode = declared_mode.unwrap_or_else(|| {
            kinesis::implied_stream_mode(desired.shard_count).to_string()
        });
        // On a stream that EXISTS, every property beside the retention window and the tag set
        // is one this handler does not apply: a model may carry it with the value the stream
        // already answers to and nothing else.
        if let Some(reported) = reported {
            for (property, carried) in [
                (SHARD_COUNT, model.get(SHARD_COUNT)),
                (STREAM_MODE_DETAILS, model.get(STREAM_MODE_DETAILS)),
                (STREAM_ENCRYPTION, model.get(STREAM_ENCRYPTION)),
            ] {
                if let Some(carried) = carried {
                    super::require_reported(
                        STREAM_TYPE_NAME,
                        property,
                        carried,
                        reported.get(property),
                    )?;
                }
            }
        }
        Ok(desired)
    }
}

/// The resource model one data stream renders as — the schema's properties the owning record
/// carries, and only those it HAS.
fn stream_model(stream: &kinesis::Stream) -> Value {
    let mut model = Map::new();
    model.insert(NAME.to_string(), Value::from(stream.name.clone()));
    model.insert(ARN.to_string(), Value::from(stream.arn.clone()));
    model.insert(
        RETENTION_PERIOD_HOURS.to_string(),
        Value::from(stream.retention_period_hours),
    );
    model.insert(
        STREAM_MODE_DETAILS.to_string(),
        Value::Object(Map::from_iter([(
            STREAM_MODE.to_string(),
            Value::from(stream.stream_mode.clone()),
        )])),
    );
    // An on-demand stream's shard count is that service's own to manage, so its model carries
    // none: the property states the capacity a PROVISIONED stream was opened with, which is
    // the open shards it holds.
    if stream.stream_mode != kinesis::STREAM_MODE_ON_DEMAND {
        model.insert(
            SHARD_COUNT.to_string(),
            Value::from(stream.open_shard_count()),
        );
    }
    if stream.is_encrypted() {
        let mut encryption = Map::new();
        encryption.insert(
            ENCRYPTION_TYPE.to_string(),
            Value::from(stream.encryption_type.clone()),
        );
        if let Some(key_id) = stream.key_id.clone() {
            encryption.insert(KEY_ID.to_string(), Value::from(key_id));
        }
        model.insert(STREAM_ENCRYPTION.to_string(), Value::Object(encryption));
    }
    if !stream.tags.is_empty() {
        model.insert(TAGS.to_string(), super::tag_list(stream.tags.iter()));
    }
    Value::Object(model)
}

/// The whole number `value` carries, or why it is not the number `property` takes.
fn whole_number(property: &str, value: &Value) -> Result<i32, NativeRefusal> {
    value
        .as_i64()
        .and_then(|number| i32::try_from(number).ok())
        .ok_or_else(|| NativeRefusal::Invalid(format!("{property} must be a whole number")))
}

/// The retention window `value` asks for, held to the bounds that service publishes for it.
fn retention_hours(property: &str, value: &Value) -> Result<i32, NativeRefusal> {
    let hours = whole_number(property, value)?;
    if hours > kinesis::MAX_RETENTION_PERIOD_HOURS {
        return Err(NativeRefusal::Rejected(
            kinesis::retention_period_too_long_message(hours),
        ));
    }
    if hours < kinesis::MIN_RETENTION_PERIOD_HOURS {
        return Err(NativeRefusal::Rejected(
            kinesis::retention_period_too_short_message(hours),
        ));
    }
    Ok(hours)
}

/// The capacity mode `StreamModeDetails` states, held to the values that service's own
/// `StreamMode` enum declares.
fn stream_mode(value: &Value) -> Result<String, NativeRefusal> {
    let Some(details) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{STREAM_MODE_DETAILS} must carry {STREAM_MODE}"
        )));
    };
    let mode = details
        .get(STREAM_MODE)
        .and_then(Value::as_str)
        .ok_or_else(|| {
            NativeRefusal::Invalid(format!("{STREAM_MODE_DETAILS} must carry {STREAM_MODE}"))
        })?;
    if !STREAM_MODES.contains(&mode) {
        return Err(NativeRefusal::Invalid(format!(
            "{STREAM_MODE_DETAILS}.{STREAM_MODE} {mode} is not supported; the supported values \
             are {}",
            STREAM_MODES.join(" | ")
        )));
    }
    Ok(mode.to_string())
}

/// The capacity modes a stream may be of, as that service's own `StreamMode` enum declares
/// them.
const STREAM_MODES: &[&str] = &[
    kinesis::STREAM_MODE_ON_DEMAND,
    kinesis::STREAM_MODE_PROVISIONED,
];

/// The server-side encryption `StreamEncryption` asks for: the two members
/// `StartStreamEncryption` takes, both of which it declares required.
fn encryption(value: &Value) -> Result<(String, String), NativeRefusal> {
    let Some(stated) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{STREAM_ENCRYPTION} must carry {ENCRYPTION_TYPE} and {KEY_ID}"
        )));
    };
    let encryption_type = stated.get(ENCRYPTION_TYPE).and_then(Value::as_str);
    let key_id = stated.get(KEY_ID).and_then(Value::as_str);
    let (Some(encryption_type), Some(key_id)) = (encryption_type, key_id) else {
        return Err(NativeRefusal::Invalid(format!(
            "{STREAM_ENCRYPTION} must carry {ENCRYPTION_TYPE} and {KEY_ID}"
        )));
    };
    // "The only valid value is KMS" (`StartStreamEncryptionInput$EncryptionType`), which is
    // the one encryption that service applies to a stream.
    if encryption_type != kinesis::ENCRYPTION_TYPE_KMS {
        return Err(NativeRefusal::Rejected(
            kinesis::encryption_type_unsupported_message(encryption_type),
        ));
    }
    if !kinesis::is_kms_key_identifier(key_id) {
        return Err(NativeRefusal::Rejected(kinesis::invalid_kms_key_message(
            key_id,
        )));
    }
    Ok((encryption_type.to_string(), key_id.to_string()))
}

/// The consumers registered with the data streams of one engine, as Cloud Control API
/// resources.
pub struct StreamConsumerProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<KinesisState>,
}

impl StreamConsumerProvider {
    /// The provider for the Amazon Kinesis Data Streams store THIS engine carries, or `None`
    /// when it carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        kinesis::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for StreamConsumerProvider {
    fn type_name(&self) -> &'static str {
        CONSUMER_TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        CONSUMER_ARN
    }

    /// The owning service's calls this provider's handler makes. It publishes none for an
    /// update: the type declares no `update` handler, so no patch of one is ever carried out.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["kinesis:RegisterStreamConsumer"];
        const REMOVE: &[&str] = &["kinesis:DeregisterStreamConsumer"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The consumer's primary identifier IS its ARN, so the resource an IAM statement about it
    /// names is that very value.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        let _ = region;
        Some(identifier.to_string())
    }

    /// The ARN the consumer a create describes will answer to: the type's primary identifier is
    /// `readOnly` in its schema — "Kinesis Data Streams generates an ARN for it" — so it is
    /// built here, by that service's own ARN builder, from the stream the model names, the
    /// consumer's own name and the instant of the registration.
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = region;
        let model = properties.as_object()?;
        let stream_arn = model.get(STREAM_ARN).and_then(Value::as_str)?;
        let consumer_name = model.get(CONSUMER_NAME).and_then(Value::as_str)?;
        Some(kinesis::consumer_arn(
            stream_arn,
            consumer_name,
            SystemTime::now(),
        ))
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let now = SystemTime::now();
        let store = self.state.lock();
        store
            .resolve_consumer(now, region, None, None, Some(identifier))
            .ok()
            .map(|(stream, consumer)| consumer_model(consumer, &stream.arn, now))
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let now = SystemTime::now();
        let store = self.state.lock();
        // The consumers of an account are held per stream, and each stream orders its own by
        // name: the window a listing pages over is built across the streams of the Region, in
        // the order of the ARNs this type is identified by, and only the page is kept.
        let mut window: BTreeMap<String, Value> = BTreeMap::new();
        for stream in store.streams_ordered_in(now, region) {
            for consumer in stream.consumers_ordered() {
                if after.is_some_and(|after| consumer.arn.as_str() <= after) {
                    continue;
                }
                if window.len() == limit
                    && window
                        .last_key_value()
                        .is_some_and(|(largest, _)| *largest <= consumer.arn)
                {
                    continue;
                }
                window.insert(
                    consumer.arn.clone(),
                    consumer_model(consumer, &stream.arn, now),
                );
                if window.len() > limit {
                    window.pop_last();
                }
            }
        }
        window.into_iter().collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let desired = DesiredConsumer::read(identifier, properties, None)?;
        let mut store = self.state.lock();
        store.drop_removed_streams(at);
        let stream = store
            .stream_by_arn(at, region, &desired.stream_arn)
            .ok_or(NativeRefusal::NotFound)?;
        let stream_name = stream.name.clone();
        let stream_arn = stream.arn.clone();
        // "The resource is not available for this operation. For successful operation, the
        // resource must be in the ACTIVE state": a stream whose create, whose removal or whose
        // re-tiling is still due is not in that state, so a registration against it is refused
        // rather than stored.
        let status = stream.status(at);
        if status != kinesis::STREAM_ACTIVE {
            return Err(NativeRefusal::Rejected(
                kinesis::stream_not_active_message(&stream_name, status),
            ));
        }
        // "For a given Kinesis data stream, each consumer must have a unique name", so a name
        // this stream already carries a consumer under is a conflict rather than a second
        // record.
        if stream.consumer(&desired.consumer_name).is_some() {
            return Err(NativeRefusal::AlreadyExists);
        }
        // The two ceilings that service documents on registering: how many consumers one
        // stream carries at all, and how many of them may be in `CREATING` at once.
        let registered = stream.consumers.len();
        if registered >= kinesis::MAX_CONSUMERS_PER_STREAM {
            return Err(NativeRefusal::AtCapacity(
                kinesis::consumer_ceiling_exceeded_message(&stream_arn, registered),
            ));
        }
        if stream.consumers_creating(at) >= kinesis::MAX_CONSUMERS_CREATING {
            return Err(NativeRefusal::AtCapacity(
                kinesis::consumers_creating_message(&stream_arn),
            ));
        }
        let tags: HashMap<String, String> = desired.tags.into_iter().collect();
        let stream = store
            .resolve_stream_mut(at, region, None, Some(&stream_arn))
            .map_err(|_| NativeRefusal::NotFound)?;
        // "Tags will take effect from the CREATING status of the consumer", so the tags the
        // model carried are stored with the consumer the registration mints.
        let registered = stream.register_consumer(&desired.consumer_name, at, tags);
        // The ARN the consumer answers to is the one this request was accepted under, so every
        // answer about the resource names the identifier the caller was handed.
        let stored = stream
            .consumer_by_arn_mut(&registered.arn)
            .ok_or(NativeRefusal::NotFound)?;
        stored.arn = identifier.to_string();
        Ok(consumer_model(stored, &stream_arn, at))
    }

    /// A consumer's registration is the whole resource: its name and the stream it reads are
    /// settled by it, and that service publishes nothing that changes one in place — which is
    /// why the type declares no `update` handler at all. No patch of a consumer reaches this
    /// path, because the action is refused before any handler runs
    /// ([`crate::state::type_supports_action`]); a caller that reached it another way is
    /// answered that the type's provider declares nothing an update could call, rather than a
    /// success that applied nothing.
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let store = self.state.lock();
        let model = store
            .resolve_consumer(at, region, None, None, Some(identifier))
            .map(|(stream, consumer)| consumer_model(consumer, &stream.arn, at))
            .map_err(|_| NativeRefusal::NotFound)?;
        // The model is read first, so a model that is no model of this consumer is answered
        // for what it carries, exactly as the create answers one.
        DesiredConsumer::read(identifier, properties, Some(&model))?;
        Err(NativeRefusal::Invalid(format!(
            "{CONSUMER_TYPE_NAME} declares no update handler, so no patch of a registered \
             consumer is applied"
        )))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let mut store = self.state.lock();
        store.drop_removed_streams(at);
        store
            .deregister_consumer(at, region, None, None, Some(identifier))
            .map(|_| ())
            .map_err(|_| NativeRefusal::NotFound)
    }
}

/// What a resource model asks a registered consumer to be: the two values its registration is
/// made of, and the tags it carries.
struct DesiredConsumer {
    /// The consumer's own name inside its stream.
    consumer_name: String,
    /// The stream it is registered with.
    stream_arn: String,
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredConsumer {
    /// Read `properties` as the model of the consumer `identifier`, or state why the owning
    /// service would not take it.
    ///
    /// `reported` is what a read of the consumer reports, where one exists: every property of
    /// this type is either its identity or one that service fills in, so a model may carry them
    /// with the values the consumer already answers to and nothing else.
    fn read(
        identifier: &str,
        properties: &Value,
        reported: Option<&Value>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{CONSUMER_TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut consumer_name = None;
        let mut stream_arn = None;
        let mut tags = BTreeMap::new();
        for (property, value) in model {
            match property.as_str() {
                CONSUMER_NAME => consumer_name = Some(super::text(property, value)?),
                STREAM_ARN => stream_arn = Some(super::text(property, value)?),
                CONSUMER_ARN => require_value(property, value, identifier)?,
                CONSUMER_STATUS | CONSUMER_CREATION_TIMESTAMP => {
                    super::require_reported(
                        CONSUMER_TYPE_NAME,
                        property,
                        value,
                        reported.and_then(|reported| reported.get(property)),
                    )?;
                }
                TAGS => tags = super::tag_set(value)?,
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {CONSUMER_TYPE_NAME}"
                    )));
                }
            }
        }
        // Both values the registration is made of are properties the type's schema declares
        // required: a model without them describes no registration at all.
        let (Some(consumer_name), Some(stream_arn)) = (consumer_name, stream_arn) else {
            return Err(NativeRefusal::Invalid(format!(
                "{CONSUMER_TYPE_NAME} requires {CONSUMER_NAME} and {STREAM_ARN}"
            )));
        };
        // ...and the consumer's own name is held to the domain the owning service publishes for
        // a `ConsumerName`, which is the same one a stream's name is held to.
        if !is_named(&consumer_name) {
            return Err(unnamed(CONSUMER_NAME));
        }
        if tags.len() > kinesis::MAX_CONSUMER_TAGS {
            return Err(NativeRefusal::Rejected(kinesis::tag_ceiling_message(
                &stream_arn,
                kinesis::MAX_CONSUMER_TAGS,
            )));
        }
        if kinesis::names_reserved_tag_key(tags.keys().map(String::as_str)) {
            return Err(NativeRefusal::Rejected(
                kinesis::RESERVED_TAG_KEYS_MESSAGE.to_string(),
            ));
        }
        // On a consumer that EXISTS, the two create-only values must be the ones it answers
        // to: a registration naming another name or another stream is another consumer.
        if let Some(reported) = reported {
            for (property, carried) in [
                (CONSUMER_NAME, consumer_name.as_str()),
                (STREAM_ARN, stream_arn.as_str()),
            ] {
                let held = reported.get(property).and_then(Value::as_str);
                if held != Some(carried) {
                    return Err(NativeRefusal::Invalid(format!(
                        "{property} of this resource is {}",
                        held.unwrap_or_default()
                    )));
                }
            }
        }
        Ok(Self {
            consumer_name,
            stream_arn,
            tags,
        })
    }
}

/// The resource model one registered consumer renders as: the two values its registration is
/// made of, the three the OWNING service fills in, and the tags it carries.
fn consumer_model(
    consumer: &kinesis::ConsumerRecord,
    stream_arn: &str,
    now: SystemTime,
) -> Value {
    let mut model = Map::new();
    model.insert(
        CONSUMER_NAME.to_string(),
        Value::from(consumer.name.clone()),
    );
    model.insert(CONSUMER_ARN.to_string(), Value::from(consumer.arn.clone()));
    model.insert(STREAM_ARN.to_string(), Value::from(stream_arn.to_string()));
    model.insert(
        CONSUMER_STATUS.to_string(),
        Value::from(consumer.status(now)),
    );
    model.insert(
        CONSUMER_CREATION_TIMESTAMP.to_string(),
        Value::from(
            crate::state::reported_instant(consumer.created_at)
                .fmt(::aws_smithy_types::date_time::Format::DateTime)
                .unwrap_or_default(),
        ),
    );
    if !consumer.tags.is_empty() {
        model.insert(TAGS.to_string(), super::tag_list(consumer.tags.iter()));
    }
    Value::Object(model)
}
