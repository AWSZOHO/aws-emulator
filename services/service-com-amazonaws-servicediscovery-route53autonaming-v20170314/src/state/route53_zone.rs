// SPDX-License-Identifier: CC0-1.0

//! The Route 53 hosted zone a DNS namespace IS, and the record sets Cloud Map publishes
//! into it.
//!
//! A DNS namespace is not a label on a record: "When you create a private DNS namespace,
//! Cloud Map automatically creates an Amazon Route 53 private hosted zone that has the same
//! name as the namespace" (`CreatePrivateDnsNamespace$Name`), and the records of the
//! services in it are record sets of THAT zone — which is what lets a client resolve
//! `<service>.<namespace>` through DNS instead of calling `DiscoverInstances`. Two things
//! follow, and this module is both of them:
//!
//! * the id a namespace reports as `Properties.DnsProperties.HostedZoneId` is the id of a
//!   hosted zone Route 53 HOLDS — created when the namespace is created, associated with
//!   the VPC a private namespace named, and deleted with the namespace;
//! * the record sets under `<serviceName>.<namespaceName>.` are kept in step with this
//!   service's own state: one record set per registered instance per record the service's
//!   `DnsConfig` declares, carrying that record's TTL and the instance's address, written
//!   when an instance is registered, rewritten when the service's TTLs change and removed
//!   when the instance is deregistered.
//!
//! The zone's LIFECYCLE is asked for the way any emulated service asks another for a
//! resource: the AWS SDK driven over the emulator's OWN in-process transport, through the
//! operation callback ([`smithy_server_runtime::OperationContext::callback`]), so no socket
//! is opened, no name is resolved and nothing outside this process is reachable from it.
//!
//! Its RECORD SETS are not, because the zone is Cloud Map's own: Route 53 refuses a caller's
//! direct `ChangeResourceRecordSets` against a zone another service created and manages, and
//! points that caller at the service that owns it. So the record sets are written where that
//! service's own records live — through Route 53's state door for a managing service
//! (`managed_records`), the way this service records itself on the zone it created
//! (`managed_zone`) — and one copy of each record is what `ListResourceRecordSets` reports
//! and what the zone's name servers answer with.
//!
//! A hop that resolves NOTHING fails open, for the reason the other cross-service
//! pre-flights in this workspace fail open: an emulator that mounts no Route 53 at all must
//! not make a Cloud Map call fail that the real service serves. A hop Route 53 REFUSES is a
//! different answer: the namespace IS the zone, so a creation Route 53 refuses is a
//! namespace that cannot exist, and [`ZoneCreation::Refused`] is what the create reports it
//! with. What is never done is reporting a zone that was not created: a namespace whose
//! zone Route 53 declined holds NO hosted zone id, so every id a read reports resolves in
//! Route 53.

use std::collections::{BTreeMap, BTreeSet};

use smithy_server_runtime::EmbeddedEmulator;

use ::service_com_amazonaws_route53_awsdnsv20130401::state::managed_records::ManagedRecord;

use super::{ComAmazonawsServicediscoveryRoute53autonamingV20170314State, ServiceRecord};

/// Route 53 is a global service: one endpoint, signed in one Region, whatever Region the
/// Cloud Map request that drives this hop was signed for. The Region a VPC lives in is
/// passed separately, where a zone association needs it.
const ROUTE53_SIGNING_REGION: &str = "us-east-1";

/// The instance attributes a record's value is read from, and the record types a service
/// declares: `super::dns_records` is the one home for both, so the keys this module reads an
/// instance's address out of are the keys `RegisterInstance` requires it to carry.
use super::dns_records::{ATTRIBUTE_CNAME, ATTRIBUTE_IPV4, ATTRIBUTE_IPV6, ATTRIBUTE_PORT};

/// The `RoutingPolicy` value under which each instance's record set is one answer among
/// several ("Route 53 returns the applicable value for up to eight instances").
const ROUTING_POLICY_MULTIVALUE: &str = "MULTIVALUE";

/// The `priority` and `weight` fields of an `SRV` record's data, which `DnsRecord$Type`
/// fixes: "The values of `priority` and `weight` are both set to `1` and can't be changed."
const SRV_PRIORITY_AND_WEIGHT: &str = "1 1";

/// The weight each record set of a `WEIGHTED` service carries. `DnsConfig$RoutingPolicy`
/// states it: "Currently, all records have the same weight, so you can't route more or less
/// traffic to any instances" — and the API has no per-instance weight to vary it by.
const WEIGHTED_RECORD_WEIGHT: i64 = 1;

/// How many record sets one service publishes at once.
///
/// An EMULATOR ceiling on the WHOLE publication, not a quota AWS documents: the record sets
/// of a service are its instances (bounded by
/// [`super::MAX_INSTANCES_PER_SERVICE`]) times the records its `DnsConfig` declares, and the
/// second factor is a list a caller chose. One record set per instance per modelled
/// `RecordType`, plus the `SRV` service-hostname's own address records, is what a service
/// can legitimately publish, so this cap sits an order of magnitude above that and bounds
/// the collection a reconciliation builds whatever the request asked for. A publication at
/// the cap is TRUNCATED rather than refused: the Cloud Map call that triggered it is served
/// either way, and the cap is never reached by a service the API's own rules admit.
const MAX_PUBLISHED_RECORDS_PER_SERVICE: usize = 8_000;

/// One record set Cloud Map publishes for one instance, as this service decides it: the
/// name it answers for, its type, the TTL the service's `DnsConfig` declares for that type,
/// the identifier that tells it from its siblings and the record data read off the instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedRecord {
    /// The DNS name, canonical (lowercase, trailing dot).
    pub name: String,
    /// An `RRType`: `A`, `AAAA`, `CNAME` or `SRV`.
    pub record_type: String,
    /// The TTL of the service's `DnsRecord` of this type.
    pub ttl: i64,
    /// The `SetIdentifier` that tells one instance's record set from its siblings' —
    /// the instance id — or `None` for a record set that is the only one at its name.
    pub set_identifier: Option<String>,
    /// The record data.
    pub value: String,
    /// `MultiValueAnswer`, for a service whose routing policy is `MULTIVALUE`.
    pub multi_value_answer: bool,
    /// `Weight`, for a service whose routing policy is `WEIGHTED`.
    pub weight: Option<i64>,
    /// The `HealthCheckId` of the Route 53 health check this instance's answer is
    /// conditional on, for an instance of a health-checked service; `None` for an instance
    /// whose service configures no health checking, whose answer nothing withholds.
    pub health_check_id: Option<String>,
}

/// What identifies a record set in a zone: its name, its type and its set identifier —
/// the three members Route 53 itself keys a record set by.
type RecordKey = (String, String, Option<String>);

/// The zone-side state of ONE service: the zone its records live in, the name they answer
/// for, the names a sibling service in the same namespace owns, and the record sets this
/// service's own state says the zone should hold.
///
/// Computed under this service's state lock and published after it is released, because the
/// hop into Route 53 is `await`ed and the state guard is not held across it.
#[derive(Debug, Clone)]
pub struct ZonePublication {
    /// The hosted zone the namespace holds.
    pub zone_id: String,
    /// `<serviceName>.<namespaceName>.`, canonical.
    pub record_name: String,
    /// The same name for every OTHER service of the namespace, so a service whose name
    /// ends in another service's name never reconciles away its sibling's records.
    pub sibling_record_names: BTreeSet<String>,
    /// Every record set this service's state asks the zone to hold.
    pub desired: Vec<PublishedRecord>,
    /// The status this service REPORTS for each health check it created for an instance of
    /// this service, keyed by health check id: `true` while the instance's answer may be
    /// given, `false` once it may not. The whole set is reported with every publication,
    /// because what a health check says is recomputed from this service's own state rather
    /// than from the call that changed it.
    pub health_checks: BTreeMap<String, bool>,
}

/// A DNS name in the one canonical form a zone's record sets are keyed by: lowercase, with
/// the trailing dot of a fully qualified name.
#[must_use]
pub fn canonical_name(name: &str) -> String {
    let trimmed = name.trim_end_matches('.').to_ascii_lowercase();
    format!("{trimmed}.")
}

/// The name the record sets of `service_name` in `namespace_name` answer for:
/// `<serviceName>.<namespaceName>.`, which is the DNS name a client resolves.
#[must_use]
pub fn service_record_name(service_name: &str, namespace_name: &str) -> String {
    canonical_name(&format!("{service_name}.{namespace_name}"))
}

/// The record sets one instance of `service` contributes, one per record its `DnsConfig`
/// declares.
///
/// The rule is `DnsRecord$Type`'s own: an `A` answers with `AWS_INSTANCE_IPV4`, an `AAAA`
/// with `AWS_INSTANCE_IPV6`, a `CNAME` with `AWS_INSTANCE_CNAME`, and an `SRV` with
/// `priority weight port service-hostname` — priority and weight both `1`, the port from
/// `AWS_INSTANCE_PORT` and the service-hostname the concatenation of the instance id, the
/// service name and the namespace name. An `SRV` service that was given an address also
/// gets the `A`/`AAAA` record at that service-hostname the same documentation describes.
/// A record whose attribute the registration did not carry contributes nothing: there is no
/// address to answer with, and nothing is invented for it.
///
/// Every record set of the instance names the health check this service created for it, when
/// it created one: "the health check, if any, is associated with each of the new or updated
/// records" (`RegisterInstance`).
#[must_use]
pub fn instance_records(
    service: &ServiceRecord,
    namespace_name: &str,
    instance: &super::InstanceRecord,
) -> Vec<PublishedRecord> {
    let Some(dns_config) = service.dns_config.as_ref() else {
        return Vec::new();
    };
    let instance_id = instance.instance_id.as_str();
    let attributes = &instance.attributes;
    let health_check_id = instance.health_check_id.clone();
    let multi_value_answer = dns_config
        .routing_policy
        .as_deref()
        .unwrap_or(super::DEFAULT_ROUTING_POLICY)
        == ROUTING_POLICY_MULTIVALUE;
    let weight = (!multi_value_answer).then_some(WEIGHTED_RECORD_WEIGHT);
    let record_name = service_record_name(&service.name, namespace_name);
    // The `service-hostname` of an `SRV` record's data: "a concatenation of … the value
    // that you specify for `InstanceId` …, the name of the service [and] the name of the
    // namespace", as that documentation spells it — in the one canonical form every name of
    // a record set is spelled in, since that is the name the `SRV` target has to resolve.
    let instance_record_name = canonical_name(&format!(
        "{instance_id}.{}.{namespace_name}",
        service.name
    ));
    let attribute = |key: &str| attributes.get(key).filter(|value| !value.is_empty());

    let mut records = Vec::new();
    for declared in &dns_config.dns_records {
        let ttl = declared.ttl;
        match declared.r#type.as_str() {
            "A" => {
                if let Some(address) = attribute(ATTRIBUTE_IPV4) {
                    records.push(PublishedRecord {
                        name: record_name.clone(),
                        record_type: "A".to_string(),
                        ttl,
                        set_identifier: Some(instance_id.to_string()),
                        value: address.clone(),
                        multi_value_answer,
                        weight,
                        health_check_id: health_check_id.clone(),
                    });
                }
            }
            "AAAA" => {
                if let Some(address) = attribute(ATTRIBUTE_IPV6) {
                    records.push(PublishedRecord {
                        name: record_name.clone(),
                        record_type: "AAAA".to_string(),
                        ttl,
                        set_identifier: Some(instance_id.to_string()),
                        value: address.clone(),
                        multi_value_answer,
                        weight,
                        health_check_id: health_check_id.clone(),
                    });
                }
            }
            "CNAME" => {
                if let Some(target) = attribute(ATTRIBUTE_CNAME) {
                    records.push(PublishedRecord {
                        name: record_name.clone(),
                        record_type: "CNAME".to_string(),
                        ttl,
                        set_identifier: Some(instance_id.to_string()),
                        // "the domain name that you want Route 53 to return in response
                        // to DNS queries" — the instance's own value, answered as it was
                        // registered.
                        value: target.clone(),
                        multi_value_answer,
                        weight,
                        health_check_id: health_check_id.clone(),
                    });
                }
            }
            "SRV" => {
                if let Some(port) = attribute(ATTRIBUTE_PORT) {
                    records.push(PublishedRecord {
                        name: record_name.clone(),
                        record_type: "SRV".to_string(),
                        ttl,
                        set_identifier: Some(instance_id.to_string()),
                        // The target is the FULLY QUALIFIED service-hostname — the name of
                        // the record set below that resolves it, which is a name inside the
                        // zone rather than one relative to whatever a resolver appends.
                        value: format!(
                            "{SRV_PRIORITY_AND_WEIGHT} {port} {instance_record_name}"
                        ),
                        multi_value_answer,
                        weight,
                        health_check_id: health_check_id.clone(),
                    });
                }
                // "If you specify values for AWS_INSTANCE_IPV4, AWS_INSTANCE_IPV6, or
                // both in the RegisterInstance request, Cloud Map automatically creates
                // A and/or AAAA records that have the same name as the value of
                // service-hostname in the SRV record." They are record sets of the same
                // instance as the `SRV` record whose target they resolve, so each carries
                // that instance's identifier, the service's routing policy and the
                // instance's health check, exactly as the record sets at the service's own
                // name do.
                for (key, record_type) in [(ATTRIBUTE_IPV4, "A"), (ATTRIBUTE_IPV6, "AAAA")] {
                    if let Some(address) = attribute(key) {
                        records.push(PublishedRecord {
                            name: instance_record_name.clone(),
                            record_type: record_type.to_string(),
                            ttl,
                            set_identifier: Some(instance_id.to_string()),
                            value: address.clone(),
                            multi_value_answer,
                            weight,
                            health_check_id: health_check_id.clone(),
                        });
                    }
                }
            }
            // `DnsRecord$Type` targets the model's `RecordType` enum, whose value set is
            // exactly the four types above, so nothing else reaches this.
            _ => {}
        }
    }
    records
}

/// What the zone should hold for `service`, and what tells those record sets from a
/// sibling's — or `None` when the service registers no DNS records at all (its namespace
/// holds no hosted zone, or it has no `DnsConfig`).
#[must_use]
pub fn publication(
    state: &ComAmazonawsServicediscoveryRoute53autonamingV20170314State,
    service: &ServiceRecord,
) -> Option<ZonePublication> {
    let namespace = state.namespaces.get(&service.namespace_id)?;
    let zone_id = namespace.hosted_zone_id.clone()?;
    let record_name = service_record_name(&service.name, &namespace.name);
    let sibling_record_names = state
        .services
        .values()
        .filter(|sibling| {
            sibling.namespace_id == service.namespace_id && sibling.id != service.id
        })
        .map(|sibling| service_record_name(&sibling.name, &namespace.name))
        .collect();
    // The record sets this service's state asks for, keyed as Route 53 keys a record set so
    // that two declarations of one record type — which the API's own rule forbids and
    // `CreateService`/`UpdateService` refuse — collapse onto the one record set they name
    // rather than multiplying the collection, and BOUNDED by
    // [`MAX_PUBLISHED_RECORDS_PER_SERVICE`], so the product of the instances stored and the
    // records a request declared cannot size this allocation.
    let mut desired: BTreeMap<RecordKey, PublishedRecord> = BTreeMap::new();
    for instance in service.instances.values() {
        for record in instance_records(service, &namespace.name, instance) {
            if desired.len() >= MAX_PUBLISHED_RECORDS_PER_SERVICE
                && !desired.contains_key(&desired_key(&record))
            {
                break;
            }
            desired.insert(desired_key(&record), record);
        }
    }
    let desired = desired.into_values().collect();
    // What this service reports about each instance it created a health check for: the
    // status it is HEADING FOR, which is the one the most recent relay asked for — Cloud
    // Map "just keeps a record of the status specified in the most recent
    // UpdateInstanceCustomHealthStatus request", and that record is what it reports to the
    // health check, whatever its own `HealthStatus` still reads while the span runs.
    let health_checks = service
        .instances
        .values()
        .filter_map(|instance| {
            let id = instance.health_check_id.clone()?;
            Some((id, instance_answers(instance)))
        })
        .collect();
    Some(ZonePublication {
        zone_id,
        record_name,
        sibling_record_names,
        desired,
        health_checks,
    })
}

/// The in-process Route 53 client this service drives.
///
/// The transport is the emulator's own, so there is nothing to retry, time out or watch for
/// a stalled stream — each of those would need a sleep implementation this client is not
/// given — and the credentials the callback hands over are the emulator's own, used
/// directly: the caller's `Authorization` header is never forwarded.
fn route53_client(callback: &EmbeddedEmulator) -> ::aws_sdk_route53::Client {
    let config = ::aws_sdk_route53::Config::builder()
        .behavior_version(::aws_sdk_route53::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_route53::config::Region::new(
            ROUTE53_SIGNING_REGION.to_string(),
        ))
        .endpoint_url("https://route53.amazonaws.com")
        .retry_config(::aws_sdk_route53::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_route53::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_route53::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_route53::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_route53::Client::from_conf(config)
}

/// A hosted zone id as Cloud Map reports it: Route 53 answers a zone's `Id` in its
/// `/hostedzone/<id>` resource form, while `DnsProperties.HostedZoneId` is the bare id —
/// the form every Route 53 call also accepts back.
fn bare_zone_id(id: &str) -> String {
    id.rsplit('/').next().unwrap_or(id).to_string()
}

/// What came of the hosted zone a DNS namespace IS.
///
/// The three answers a creation can get are kept apart because a create does something
/// different with each: a zone Route 53 holds is the namespace's `HostedZoneId`, a creation
/// Route 53 REFUSED is a namespace that cannot exist, and an unanswered one leaves the
/// create to go on with no zone id (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoneCreation {
    /// Route 53 holds the zone, under this id.
    Created(String),
    /// Route 53 refused to create it, and this is the reason it answered with.
    Refused(String),
    /// Nothing resolved it either way: there is no Route 53 in this process to ask, or what
    /// it answered is not one of the refusals it models for this creation.
    Unanswered,
}

/// The error codes `CreateHostedZone` models — the answers that resolve a zone as one
/// Route 53 will not create. Taken from that operation's own modelled error list
/// (`service-com-amazonaws-route53-awsdnsv20130401`'s `OPERATIONS.md`, `CreateHostedZone`).
/// Any OTHER answer — no Route 53 to ask, a transport that carried nothing, an error class
/// this operation does not model — resolves nothing, so the create goes on.
const ZONE_REFUSAL_CODES: [&str; 9] = [
    "ConflictingDomainExists",
    "DelegationSetNotAvailable",
    "DelegationSetNotReusable",
    "HostedZoneAlreadyExists",
    "InvalidDomainName",
    "InvalidInput",
    "InvalidVPCId",
    "NoSuchDelegationSet",
    "TooManyHostedZones",
];

/// Create the hosted zone a DNS namespace is backed by, and answer what came of it.
///
/// `vpc` is the VPC a PRIVATE namespace is created with — naming one is what makes the
/// zone private and associates it, which is the whole of a private namespace's visibility
/// ("visible only inside a specified Amazon VPC") — and `vpc_region` the Region that VPC was
/// created in. A public namespace names none and gets a public zone.
pub async fn create_namespace_zone<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    zone: NamespaceZone<'_>,
) -> ZoneCreation {
    let client = route53_client(ctx.callback());
    let mut request = client
        .create_hosted_zone()
        .name(zone.namespace_name)
        // The zone belongs to this namespace and to no other call, so the namespace's own
        // id is what identifies the request that created it.
        .caller_reference(format!("servicediscovery-{}", zone.namespace_id))
        .hosted_zone_config(
            ::aws_sdk_route53::types::HostedZoneConfig::builder()
                .private_zone(zone.vpc.is_some())
                .build(),
        );
    if let Some(vpc_id) = zone.vpc {
        request = request.vpc(
            ::aws_sdk_route53::types::Vpc::builder()
                .vpc_id(vpc_id)
                .vpc_region(::aws_sdk_route53::types::VpcRegion::from(zone.vpc_region))
                .build(),
        );
    }
    let created = match request.send().await {
        Ok(created) => created.hosted_zone().map(|zone| bare_zone_id(zone.id())),
        Err(error) => {
            use ::aws_sdk_route53::error::ProvideErrorMetadata;
            tracing::debug!(
                namespace = zone.namespace_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "Route 53 created no hosted zone for this namespace"
            );
            // The reason is Route 53's own: the refusal it answered with, which is what a
            // caller is told the zone could not be created for.
            let refused = error
                .code()
                .filter(|code| ZONE_REFUSAL_CODES.contains(code))
                .map(|code| error.message().unwrap_or(code).to_string());
            return match refused {
                Some(reason) => ZoneCreation::Refused(reason),
                None => ZoneCreation::Unanswered,
            };
        }
    };
    let Some(created) = created else {
        return ZoneCreation::Unanswered;
    };
    // The zone was created BY this service, for the namespace it belongs to, and this
    // service manages it from here on — which is what Route 53 reports as the zone's
    // `LinkedService`. Recorded on the zone whose id Route 53 just minted, so nothing a
    // request carries decides it.
    ::service_com_amazonaws_route53_awsdnsv20130401::state::managed_zone::link_zone_to_service(
        engine,
        &created,
        SERVICE_PRINCIPAL,
        zone.namespace_arn,
    );
    ZoneCreation::Created(created)
}

/// The hosted zone ONE namespace asks Route 53 for: the namespace it belongs to, and the
/// VPC a private namespace is visible inside.
#[derive(Debug, Clone, Copy)]
pub struct NamespaceZone<'a> {
    /// The namespace's `Name`, which is the zone's name.
    pub namespace_name: &'a str,
    /// The namespace's `Id`.
    pub namespace_id: &'a str,
    /// The namespace's ARN: the resource the create is made on behalf of, which Route 53
    /// reports as the zone's `LinkedService` description.
    pub namespace_arn: &'a str,
    /// The VPC a PRIVATE namespace is created with — naming one is what makes the zone
    /// private and associates it, which is the whole of a private namespace's visibility
    /// ("visible only inside a specified Amazon VPC"). A public namespace names none and
    /// gets a public zone.
    pub vpc: Option<&'a str>,
    /// The Region that VPC was created in.
    pub vpc_region: &'a str,
}

/// This service's own service principal, which is what it creates and manages a DNS
/// namespace's hosted zone as.
const SERVICE_PRINCIPAL: &str = "servicediscovery.amazonaws.com";

/// Delete the hosted zone a namespace held, so the zone goes away with the namespace it
/// belonged to.
///
/// The zone's lifecycle is this service's, which is what its `LinkedService` records — so
/// Route 53 refuses a DIRECT delete of it and points the caller here. This is that lifecycle
/// ENDING: the management marker this service recorded when it created the zone is released
/// first, and the delete then goes through Route 53's own operation like any other, so the
/// zone, its records and its change history are removed by the service that owns them.
pub async fn delete_namespace_zone<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    zone_id: &str,
) {
    ::service_com_amazonaws_route53_awsdnsv20130401::state::managed_zone::release_zone_from_service(
        engine,
        zone_id,
        SERVICE_PRINCIPAL,
    );
    if let Err(error) = route53_client(callback)
        .delete_hosted_zone()
        .id(zone_id)
        .send()
        .await
    {
        tracing::debug!(
            zone = zone_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "Route 53 did not delete the hosted zone of this namespace"
        );
    }
}

/// Make the zone hold exactly the record sets `publication` asks for: write the ones it is
/// missing or holds differently, and remove the ones of this service it should no longer
/// hold — and report to each health check this service created for an instance what this
/// service now says about that instance.
///
/// This ONE reconciliation serves every write path — a registration adds record sets, a
/// deregistration leaves them out, a TTL change rewrites them, a record type the service no
/// longer declares disappears — because what is published is always recomputed from this
/// service's own state rather than from the call that changed it.
///
/// The zone is this service's own (see the module docs), so its records are written through
/// Route 53's state door for the service that MANAGES a zone rather than through the
/// `ChangeResourceRecordSets` Route 53 refuses a caller for such a zone. An emulator that
/// mounts no Route 53, and a namespace whose zone Route 53 no longer holds, write nothing.
pub fn publish<Eng: Send + Sync + 'static>(engine: &Eng, publication: &ZonePublication) {
    let desired: Vec<ManagedRecord> = publication.desired.iter().map(managed_record).collect();
    ::service_com_amazonaws_route53_awsdnsv20130401::state::managed_records::reconcile_managed_records(
        engine,
        &publication.zone_id,
        SERVICE_PRINCIPAL,
        &|name| owns(publication, name),
        &desired,
    );
    for (health_check_id, healthy) in &publication.health_checks {
        report_instance_health(engine, health_check_id, *healthy);
    }
}

/// One record set of this service as Route 53's state door takes it.
fn managed_record(record: &PublishedRecord) -> ManagedRecord {
    ManagedRecord {
        name: record.name.clone(),
        rr_type: record.record_type.clone(),
        ttl: record.ttl,
        set_identifier: record.set_identifier.clone(),
        value: record.value.clone(),
        multi_value_answer: record.multi_value_answer,
        weight: record.weight,
        health_check_id: record.health_check_id.clone(),
    }
}

/// Create the Route 53 health check this service holds for ONE instance of `service`, and
/// answer the id Route 53 minted for it.
///
/// `RegisterInstance` is documented to create one: "If the service includes
/// HealthCheckConfig, a health check is created based on the settings in the health check
/// configuration. The health check, if any, is associated with each of the new or updated
/// records." A CUSTOM health check is one nothing of Route 53's probes — "Cloud Map doesn't
/// monitor the status of the resource, it just keeps a record of the status specified in the
/// most recent UpdateInstanceCustomHealthStatus request" — so the check Route 53 holds for
/// it is one this service REPORTS the status of, starting at the status the registration
/// settled on.
///
/// `None` when no health check was created: an emulator that mounts no Route 53, or an
/// account already holding as many health checks as Route 53 lets it. The instance is
/// registered either way; what it does not then have is a check to withhold its answer.
pub fn create_instance_health_check<Eng: Send + Sync + 'static>(
    engine: &Eng,
    service_id: &str,
    service_arn: &str,
    instance_id: &str,
    healthy: bool,
) -> Option<String> {
    ::service_com_amazonaws_route53_awsdnsv20130401::state::managed_health_check::create_managed_health_check(
        engine,
        // What the health check is for: this instance of this service, and no other
        // registration — the pair this service keys an instance by.
        &format!("servicediscovery-{service_id}-{instance_id}"),
        SERVICE_PRINCIPAL,
        service_arn,
        healthy,
    )
}

/// Report `healthy` to the health check `health_check_id` this service holds for an
/// instance, so the answer Route 53 gives for that instance follows what this service says
/// about it.
pub fn report_instance_health<Eng: Send + Sync + 'static>(
    engine: &Eng,
    health_check_id: &str,
    healthy: bool,
) {
    ::service_com_amazonaws_route53_awsdnsv20130401::state::managed_health_check::report_managed_health_check(
        engine,
        health_check_id,
        SERVICE_PRINCIPAL,
        healthy,
    );
}

/// Delete the health check this service held for an instance, so it goes away with the
/// registration it belonged to — a deregistration, and the replacement of an instance that
/// is registered again ("If there's also an existing health check, Cloud Map deletes the old
/// health check and creates a new one", `RegisterInstanceRequest$InstanceId`).
pub fn delete_instance_health_check<Eng: Send + Sync + 'static>(
    engine: &Eng,
    health_check_id: &str,
) {
    ::service_com_amazonaws_route53_awsdnsv20130401::state::managed_health_check::delete_managed_health_check(
        engine,
        health_check_id,
        SERVICE_PRINCIPAL,
    );
}

/// Whether the answer for `instance` may be given as things stand.
///
/// An instance this service reports UNHEALTHY is one it "stops routing traffic to"
/// (`HealthCheckCustomConfig`), so its answer is withheld; every other status — the HEALTHY
/// an instance starts at, and the UNKNOWN of a service whose own checker has not reported
/// yet — leaves the answer in place, which is what `RegisterInstance` documents for a query
/// it has no unhealthy verdict for ("If you didn't specify a health check configuration:
/// returns all the records").
///
/// The status read is the one the instance is HEADING FOR: Cloud Map "just keeps a record of
/// the status specified in the most recent UpdateInstanceCustomHealthStatus request", and
/// that record is what it reports, whatever the instance's own `HealthStatus` still reads
/// while the span before it is applied runs.
#[must_use]
pub fn instance_answers(instance: &super::InstanceRecord) -> bool {
    instance
        .owed_health_status()
        .unwrap_or(instance.health_status.as_str())
        != super::HEALTH_STATUS_UNHEALTHY
}

/// Whether a record set the zone holds answers for a name this service owns.
fn owns(publication: &ZonePublication, name: &str) -> bool {
    let name = canonical_name(name);
    if name == publication.record_name {
        return true;
    }
    let Some(label) = name.strip_suffix(&format!(".{}", publication.record_name)) else {
        return false;
    };
    !label.is_empty() && !label.contains('.') && !publication.sibling_record_names.contains(&name)
}

/// How a record set this service wants published is keyed.
fn desired_key(record: &PublishedRecord) -> RecordKey {
    (
        record.name.clone(),
        record.record_type.clone(),
        record.set_identifier.clone(),
    )
}
