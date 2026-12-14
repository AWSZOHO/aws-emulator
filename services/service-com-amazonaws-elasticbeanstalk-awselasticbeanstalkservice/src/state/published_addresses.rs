// SPDX-License-Identifier: CC0-1.0

//! The addresses an environment PUBLISHES, and the reading of a host built from
//! one of them.
//!
//! `EnvironmentDescription$CNAME` is "the URL to the CNAME for this environment"
//! and `EndpointURL` is "for load-balanced, autoscaling environments, the URL to
//! the LoadBalancer. For single-instance environments, the IP address of the
//! instance" (`smithy_query(query="operation", operation="DescribeEnvironments")`).
//! Both are values a client READS and then SENDS ITS TRAFFIC TO, so each is
//! published as the address THIS EMULATOR answers that traffic at: the `host:port`
//! the environment plane is served on ([`PublishedAddressing`]), then the plane
//! path naming what the value is about. A client of this emulator resolves no DNS,
//! so a name in Amazon Web Services' own zone is no address to hand it — it
//! resolves nowhere near this process, or to genuine infrastructure.
//!
//! ONE value per thing published, minted in ONE place, because the same value is
//! reported by more than one path: what `CheckDNSAvailability` reports a prefix's
//! CNAME to be, what the environment holding that prefix publishes and what a
//! second launch on it is refused for are three reads of one reservation, and a
//! second composition of any of them would hand one client two strings for one
//! name. The two values are:
//!
//! * the CNAME is the value this service reports for the NAME the environment's
//!   CNAME PREFIX holds ([`fully_qualified_cname`], `<host:port>` then
//!   [`super::environment_plane_path`]), which reads back as that prefix in that
//!   Region — the prefix a client feeds back into `CheckDNSAvailability` (which
//!   reports a free prefix's CNAME off that same mint) or into
//!   `SwapEnvironmentCNAMEs`, where a swap that moves the names makes the
//!   other environment's application answer there, which is what a CNAME
//!   cut-over is;
//! * the `EndpointURL` is the address of what ANSWERS that environment's OWN
//!   traffic ([`published_environment_own_address`], `<host:port>` then
//!   [`super::environment_own_plane_path`]): the load balancer in front of it, or
//!   the instance running its application where it has none — one address either
//!   way here, because both are served by this process. No swap moves it: the
//!   NAMES trade places and what answers behind each stays where it is.
//!
//! A client that DOES resolve names — one pointing the name a prefix forms
//! ([`published_environment_cname`]), a load balancer's host
//! ([`load_balancer_host`]) or an instance's address ([`instance_address`]) at
//! this emulator itself — is served the same environments: the plane reads a
//! request by the leading labels of the host it states ([`published_host`]),
//! whichever socket it arrived on. That is the LISTENER's question, and it is why
//! those forms are built here beside the published ones.

use super::*;

use ::service_common::data_plane_addressing as addressing;

/// The DNS label naming the load-balancing service in the host a load balancer is
/// published under, as Amazon Web Services publishes one
/// (`<load balancer>.<region>.elb.<domain>`).
pub const LOAD_BALANCER_SEGMENT: &str = "elb";

/// WHERE this emulator answers an environment's traffic: the `host:port` the
/// environment plane is served on.
///
/// Resolved once per launching call ([`published_addressing`]), which is what OPENS
/// that socket, so the address an environment publishes is answerable from the
/// moment the launch that took it returns — and it is the leading half of every one
/// of those addresses ([`fully_qualified_cname`]).
#[derive(Debug, Clone)]
pub struct PublishedAddressing {
    /// The `host:port` the environment plane answers at
    /// ([`super::environment_plane_authority`]).
    pub plane_authority: String,
}

/// Open the socket the environment plane is served on, if this is the first call
/// that needed it, and answer where it is served
/// ([`super::environment_plane_authority`]).
pub async fn published_addressing<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> PublishedAddressing {
    PublishedAddressing {
        plane_authority: environment_plane_authority(engine, ctx).await,
    }
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// The `host:port` this emulator answers every environment's published
    /// address at ([`super::environment_plane_authority`]), which is what the
    /// published members are composed over.
    ///
    /// The socket this plane is served on where one is open, and otherwise the
    /// address this emulator's own endpoint is reached at — the plane path is the
    /// same addressing on the front door, so a client handed that reaches the
    /// environment there too ([`Self::served_plane_authority`], recorded by the
    /// launch that needed an address).
    ///
    /// EMPTY only where this emulator answers at no address of its own at all: an
    /// engine that vends no listener, driven in process by a host that serves it on
    /// no endpoint. An environment then publishes the NAME it holds, since there is
    /// no address to hand a client.
    pub fn plane_authority(&self) -> &str {
        match &self.environment_plane {
            Some(endpoint) => endpoint.authority(),
            None => &self.served_plane_authority,
        }
    }
}

/// The ONE fully qualified CNAME the prefix `cname_prefix` names in `region`: the
/// ADDRESS this emulator answers that name's traffic at — the `host:port` the
/// environment plane is served on, then the plane path that names the Region and
/// that prefix ([`super::environment_plane_path`]).
///
/// THE SINGLE MINT of that value. One prefix in one Region names one CNAME, so
/// every path that reports a CNAME for a prefix reports exactly what this returns:
///
/// * `CheckDNSAvailability$FullyQualifiedCNAME`, "the fully qualified CNAME to
///   reserve when `CreateEnvironment` is called with the provided prefix" — which
///   is by definition the value the environment created on that prefix then
///   publishes, so it is read off the same mint before the prefix is taken and
///   after it is free again;
/// * `EnvironmentDescription$CNAME`, what the environment holding the prefix
///   publishes ([`Environment::published_cname`]);
/// * the name quoted when a launch is refused for a prefix another environment
///   holds, which is read off that environment's own record
///   ([`super::stated_cname_prefix_refusal`]).
///
/// An ADDRESS and not a name in Amazon Web Services' own zone, because a client of
/// this emulator resolves no DNS (see the module docs): what it is handed for a
/// CNAME it will dial, write into a configuration file or compare an environment's
/// published value against has to lead back to this process, and the same value
/// cannot be both that and a host in a zone AWS serves. A client that DOES point
/// the name a prefix forms here is served the same environment, by the host it
/// states ([`published_host`]).
///
/// The prefix is folded into ONE path segment ([`addressing::dns_label`]) and the
/// Region through the same label grammar the stored names are read by
/// ([`published_region`]), so the value reads back as that prefix in that Region
/// ([`super::environment_address_parts`]) — the one reading the plane serves a
/// request to it by — and a caller-supplied prefix cannot add a segment, a port or
/// an authority of its own choosing to it.
pub fn fully_qualified_cname(
    plane_authority: &str,
    region: &str,
    cname_prefix: &str,
) -> String {
    format!(
        "{plane_authority}{}",
        environment_plane_path(
            published_region(region),
            &addressing::dns_label(cname_prefix)
        )
    )
}

/// The ADDRESS this emulator answers the environment `environment_id`'s OWN
/// traffic in `region` at: the `host:port` the environment plane is served on,
/// then the plane path that names the Region and that environment
/// ([`super::environment_own_plane_path`]).
///
/// What an environment PUBLISHES as its `EndpointURL`
/// ([`Environment::endpoint_url`]): an address a client can dial, which is the
/// only kind of value a client of this emulator can be handed for what answers an
/// environment's traffic (see the module docs).
///
/// Keyed by the `EnvironmentId` and not by a CNAME prefix, because this address
/// belongs to the ENVIRONMENT and no swap moves it: the prefix an environment
/// carries can change, its id cannot. The Region is read through the same label
/// grammar the stored names are ([`published_region`]).
pub fn published_environment_own_address(
    plane_authority: &str,
    region: &str,
    environment_id: &str,
) -> String {
    format!(
        "{plane_authority}{}",
        environment_own_plane_path(published_region(region), environment_id)
    )
}

/// The DNS zone an Elastic Beanstalk CNAME prefix forms its fully qualified NAME
/// in: `<prefix>.<region>.elasticbeanstalk.com`.
///
/// The ONE zone this service's own names sit in: the name an environment's record
/// carries for the prefix it took ([`published_environment_cname`]) leads with
/// that prefix in that zone, and a client that resolves such a name HERE is served
/// that environment ([`published_host`] reads it back). What this service REPORTS
/// for a prefix is the address it answers that name's traffic at
/// ([`fully_qualified_cname`]), since a client of this emulator resolves no name
/// in a zone Amazon Web Services serves.
pub const CNAME_ZONE: &str = "elasticbeanstalk.com";

/// The leading text of the LABEL an environment's published name carries under
/// its Region, as Elastic Beanstalk forms one: `eba-` followed by
/// [`PUBLISHED_NAME_LABEL_LENGTH`] characters
/// (`<prefix>.eba-xxxxxxxx.<region>.elasticbeanstalk.com`).
///
/// RECORDED BEHAVIOUR, not modelled: `DNSCname` is a plain string, and the label
/// an environment's name carries under the Region is the form the recorded
/// `EnvironmentDescription$CNAME` answers of this project's corpus are in.
pub const PUBLISHED_NAME_LABEL_PREFIX: &str = "eba-";

/// How many characters that label carries after [`PUBLISHED_NAME_LABEL_PREFIX`].
/// Same source.
pub const PUBLISHED_NAME_LABEL_LENGTH: usize = 8;

/// The LABEL the environment `environment_id` publishes its name under: the form
/// above, over the leading characters of that environment's own id.
///
/// Derived from the id, so the label is stable however often the name is read,
/// differs between environments, and names no value a request supplied. The id's
/// own body is lower-case alphanumerics ([`new_environment_id`]), which is what a
/// DNS label can carry; a shorter id (one no mint of this service produces) is
/// taken as far as it goes.
pub fn published_name_label(environment_id: &str) -> String {
    let body: String = addressing::dns_label(environment_id)
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .take(PUBLISHED_NAME_LABEL_LENGTH)
        .collect();
    format!("{PUBLISHED_NAME_LABEL_PREFIX}{body}")
}

/// The DNS NAME the environment `environment_id` PUBLISHES for the CNAME prefix
/// `cname_prefix` it took in `region` — what `EnvironmentDescription$CNAME`
/// carries ([`Environment::published_cname`]).
///
/// The name the prefix forms ([`fully_qualified_cname`]) with a label of the
/// environment's OWN between that prefix and the Region
/// ([`published_name_label`]): `<prefix>.eba-xxxxxxxx.<region>.<zone>`. Elastic
/// Beanstalk gives each environment's name a label of its own under the Region, so
/// the name an environment answers at is distinct from the bare name a prefix
/// reserves even where two environments take one prefix in turn.
///
/// The PREFIX is still the first label — the documented route back to it, which a
/// client recovers as the leading label and hands to `CheckDNSAvailability` or
/// `SwapEnvironmentCNAMEs` — and the Region is still the label before the zone, so
/// the name reads back as that prefix in that Region
/// ([`super::environment_address_parts`]). The prefix is folded into one DNS label
/// ([`addressing::dns_label`]), since a `.`, a `:` or a `/` in it would add a
/// label, a port or a path to the name.
///
/// A NAME and nothing else: no scheme, no port and no path. WHERE this emulator
/// answers the traffic sent to it is the listener's question (see the module docs).
pub fn published_environment_cname(
    region: &str,
    cname_prefix: &str,
    environment_id: &str,
) -> String {
    format!(
        "{}.{}.{}.{CNAME_ZONE}",
        addressing::dns_label(cname_prefix),
        published_name_label(environment_id),
        published_region(region)
    )
}

/// The DNS zone Amazon Web Services publishes a load balancer's own host under,
/// behind the load-balancing service's label: `<load balancer>.<region>.elb.<zone>`
/// ([`load_balancer_host`]).
pub const LOAD_BALANCER_ZONE: &str = "amazonaws.com";

/// The DNS name of the load balancer `load_balancer_name` of an environment in
/// `region`, as Amazon Web Services publishes one
/// (`<load balancer>.<region>.elb.<domain>`).
///
/// What a load-balanced environment publishes as its `EndpointURL` — "the URL to
/// the LoadBalancer" ([`Environment::endpoint_url`]) — and the form
/// [`published_host`] reads a load balancer's host back in, so a request stating
/// one is served the environment that load balancer fronts: the load balancer's
/// own name as one DNS label ([`addressing::dns_label`]), then the Region and the
/// load-balancing service's label under `zone`.
pub fn load_balancer_host(zone: &str, region: &str, load_balancer_name: &str) -> String {
    format!(
        "{}.{}.{LOAD_BALANCER_SEGMENT}.{zone}",
        addressing::dns_label(load_balancer_name),
        published_region(region)
    )
}

/// The IP ADDRESS of the Amazon EC2 instance `instance_id` — what a
/// single-instance environment publishes as its `EndpointURL`, "the IP address of
/// the instance" ([`Environment::endpoint_url`]).
///
/// An address of the machine THIS EMULATOR RUNS ON, because the instance whose
/// address this is runs the environment's application inside this process: it is
/// drawn from the loopback range (`127.0.0.0/8`, the interface the core binds its
/// listeners on), never from a range Amazon Web Services or anybody else answers
/// on. No octet is zero, so the address is a host address of that range and never
/// the one a client reaches this emulator's own endpoint at.
///
/// Derived from the instance's own id, so the instance keeps one address however
/// often it is read and two instances have two — which is what lets a request
/// stating one be served the environment running it ([`published_host`],
/// [`environment_at_instance_address`]). A replacement of the instances gives each
/// new instance its own id and so its own address, exactly as a replaced instance
/// comes up on a new one.
pub fn instance_address(instance_id: &str) -> String {
    use ::sha2::{Digest as _, Sha256};

    let digest = Sha256::digest(instance_id.as_bytes());
    // A host octet of the range: 1..=254, so no octet is the network's or the
    // broadcast's and none of them is zero.
    let octet = |at: usize| 1 + u32::from(digest[at]) % 254;
    format!("127.{}.{}.{}", octet(0), octet(1), octet(2))
}

/// The Region as a published name carries it: the label the Region grammar admits,
/// and this service's default Region for a value that is no Region label at all —
/// the same reading the stored names are compared by
/// ([`super::environment_serving_cname_prefix`]), so a request's Region and a
/// stored name cannot disagree about which Region the name sits in.
fn published_region(region: &str) -> &str {
    ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION)
}

/// What a published HOST names: one of the addresses an environment publishes,
/// taken apart into the parts that identify it.
///
/// They are different questions. A NAME is answered by whichever environment
/// CARRIES it now — the point of `SwapEnvironmentCNAMEs`, where the names move and
/// the environments do not — a load balancer's host by the environment that load
/// balancer fronts, and an instance's address by the environment running that
/// instance; neither of the last two is moved by a swap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishedHost<'r> {
    /// The name the CNAME prefix `cname_prefix` forms in `region`
    /// ([`fully_qualified_cname`]).
    Name {
        region: &'r str,
        cname_prefix: &'r str,
    },
    /// The host of the load balancer `load_balancer` of an environment in `region`
    /// ([`load_balancer_host`]).
    LoadBalancer {
        region: &'r str,
        load_balancer: &'r str,
    },
    /// The ADDRESS of an environment's own instance ([`instance_address`]), which
    /// is an address literal and so names neither a Region nor a service.
    Instance { address: &'r str },
}

/// What the host `host` names, or `None` for a host that is no published address
/// of this service.
///
/// The reading of the names above, anchored at the END: the label of the SERVICE
/// the name belongs to — this service's own for a CNAME, the load-balancing
/// service's for a load balancer — with the domain the name sits in behind it
/// (which carries at least one label of its own, since a name is a name only with
/// a domain under it), the Region in front of it, and the resource the name is
/// ABOUT as the leading label: the CNAME prefix, or the load balancer.
///
/// Anchored that way because the DOMAIN a client wrote is not this service's to
/// fix: what identifies the environment is the leading labels — the resource and
/// its Region — so a client that pointed a name of its own at this emulator is
/// served the same request. At most ONE label of the NAME's own may sit between
/// those two, which is the label an environment's published name carries under the
/// Region ([`published_environment_cname`]); a host carrying more labels than that
/// between them names no published address of this service.
///
/// Any userinfo, the port and a trailing root dot are not part of the name and are
/// dropped first, and the service label is compared ignoring case, the way DNS
/// compares names.
///
/// A host that is an ADDRESS LITERAL rather than a name names an INSTANCE: the
/// address an environment publishes for its own instance is such a literal, and a
/// literal has neither a service label nor a Region to read.
pub fn published_host(host: &str) -> Option<PublishedHost<'_>> {
    let named = addressing::host_only(host).trim_end_matches('.');
    if named.parse::<::std::net::IpAddr>().is_ok() {
        return Some(PublishedHost::Instance { address: named });
    }
    let labels: Vec<&str> = named.split('.').collect();
    if labels.iter().any(|label| label.is_empty()) {
        return None;
    }
    // The service's label sits two labels in — the resource and its Region — or
    // three, where the name carries the one label of its own an environment's
    // published name does; and at least one label out, the domain the name sits in.
    let (kind, region) = [2usize, 3]
        .into_iter()
        .filter(|at| at + 1 < labels.len())
        .find_map(|at| {
            let kind = labels.get(at).copied().and_then(kind_of)?;
            let region = labels.get(at - 1).copied()?;
            Some((kind, region))
        })?;
    let resource = labels.first().copied()?;
    Some(match kind {
        PublishedService::Environment => PublishedHost::Name {
            region,
            cname_prefix: resource,
        },
        PublishedService::LoadBalancer => PublishedHost::LoadBalancer {
            region,
            load_balancer: resource,
        },
    })
}

/// WHICH service a label in a published host names, and `None` for a label that
/// names neither.
fn kind_of(label: &str) -> Option<PublishedService> {
    if label.eq_ignore_ascii_case(DATA_PLANE_SEGMENT) {
        return Some(PublishedService::Environment);
    }
    label
        .eq_ignore_ascii_case(LOAD_BALANCER_SEGMENT)
        .then_some(PublishedService::LoadBalancer)
}

/// The service a published host's own label names ([`kind_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublishedService {
    /// This service, which assigns an environment its CNAME.
    Environment,
    /// Elastic Load Balancing, which names the load balancer in front of one.
    LoadBalancer,
}

impl Environment {
    /// Whether this environment has an ENDPOINT to publish at all — whether the
    /// `EndpointURL` below is reported for it or left out.
    ///
    /// It is PROVISIONED: the `EndpointURL` is answered by the load balancer or
    /// the instance behind the environment's name. An environment whose INITIAL
    /// deployment has not finished — the one status the model documents as
    /// "Launching: Environment is in the process of initial deployment"
    /// ([`super::STATUS_LAUNCHING`]) — has nothing provisioned to answer at yet, so
    /// it publishes none: a client reads the presence of that address as the
    /// environment having a reachable endpoint, and the answer to "where do I send
    /// traffic?" is not a value for an environment that is still coming up. Every
    /// later status (running, updating, shutting down or shut down) is past that
    /// deployment, so the address the launch provisioned is reported from then on.
    ///
    /// The NAME the environment carries ([`Self::cname`]) and the prefix it
    /// reserves are the LAUNCH's, taken the moment it is accepted — that is what
    /// makes the prefix unavailable to every later launch
    /// ([`super::environment_holding_cname_prefix`]) and what a
    /// `SwapEnvironmentCNAMEs` moves — so this decides only what is PUBLISHED,
    /// never what is held.
    pub fn publishes_an_endpoint(&self) -> bool {
        self.status != STATUS_LAUNCHING
    }

    /// `EnvironmentDescription$CNAME` — "the URL to the CNAME for this
    /// environment": the ONE value this service reports for the CNAME prefix this
    /// environment HOLDS ([`fully_qualified_cname`], composed over
    /// `plane_authority` — the `host:port` the environment plane is served on,
    /// [`super::ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::plane_authority`]).
    ///
    /// Read off the SAME mint `CheckDNSAvailability` reports a free prefix's CNAME
    /// from and a refused launch is quoted
    /// ([`super::stated_cname_prefix_refusal`]), so the value a client pre-flights a
    /// prefix for, the value the environment taking it publishes and the value a
    /// second launch on it is refused for are one string.
    ///
    /// The NAME in this service's own zone is [`Self::cname`], the record of WHICH
    /// name this environment carries ([`published_environment_cname`], minted by the
    /// launch that took that prefix and moved by a `SwapEnvironmentCNAMEs`); the
    /// PREFIX and the Region of that name are what the reported value carries
    /// ([`super::environment_address_parts`] reads either form back as the same
    /// two), so a client recovers the prefix it feeds back into
    /// `CheckDNSAvailability` or `SwapEnvironmentCNAMEs` from it.
    ///
    /// WHEN it is reported follows from whether the CALLER STATED the prefix
    /// ([`Self::cname_prefix_stated`]): "if specified, the environment attempts to
    /// use this value as the prefix for the CNAME in your Elastic Beanstalk
    /// environment URL. If not specified, the CNAME is generated automatically by
    /// appending a random alphanumeric string to the environment name"
    /// (`CreateEnvironmentMessage$CNAMEPrefix`). A launch that STATED its prefix
    /// therefore knows the CNAME it will answer at from the moment the call is
    /// accepted — taking that prefix is what makes it unavailable to every later
    /// launch — so that call's own response carries it; a launch that stated none
    /// has its name GENERATED by the provisioning, so nothing is reported for it
    /// until that initial deployment has finished
    /// ([`Self::publishes_an_endpoint`]).
    ///
    /// `None` for a record no launch resolved a name for.
    pub fn published_cname(&self, plane_authority: &str) -> Option<String> {
        if !self.publishes_an_endpoint() && !self.cname_prefix_stated {
            return None;
        }
        let (region, cname_prefix) = environment_address_labels(&self.cname)?;
        Some(fully_qualified_cname(plane_authority, region, cname_prefix))
    }

    /// `EnvironmentDescription$EndpointURL` — "for load-balanced, autoscaling
    /// environments, the URL to the LoadBalancer. For single-instance
    /// environments, the IP address of the instance".
    ///
    /// The address this emulator answers this environment's OWN traffic at
    /// ([`published_environment_own_address`], composed over `plane_authority` the
    /// way the `CNAME` beside it is): what the load balancer in front of it answers,
    /// or what the instance running its application answers where it has none — one
    /// address either way, because both of them are served by this process, and
    /// neither the host Amazon Web Services publishes a load balancer under
    /// ([`load_balancer_host`]) nor an instance's own address
    /// ([`instance_address`]) is a value a client here can dial.
    ///
    /// It is the environment's OWN: no `SwapEnvironmentCNAMEs` moves it, because the
    /// NAMES trade places and what answers behind each stays where it is, which is
    /// what distinguishes a CNAME cut-over from a redeploy
    /// ([`super::environment_at_own_address`] serves it).
    ///
    /// `None` for an environment that holds no resources at all — one the clock has
    /// terminated ("Terminated: Environment is not running"), which has neither a
    /// load balancer nor an instance left to answer at it — and for one whose
    /// initial deployment has not finished, which has nothing answering for it
    /// yet ([`Self::publishes_an_endpoint`]).
    pub fn endpoint_url(&self, plane_authority: &str) -> Option<String> {
        if !self.publishes_an_endpoint() {
            return None;
        }
        let resources = self.resources.as_ref()?;
        if resources.load_balancer.is_none() && resources.instances.is_empty() {
            return None;
        }
        Some(published_environment_own_address(
            plane_authority,
            &self.region,
            &self.environment_id,
        ))
    }
}

/// The live environment in `store` whose own instance answers at the address
/// `address` — the one a request stating an environment's published `EndpointURL`
/// is served by, where that environment has no load balancer in front of it
/// ([`instance_address`]).
///
/// The environment's own address, not a name: a `SwapEnvironmentCNAMEs` moves the
/// NAMES and moves neither environment, so an instance goes on answering for the
/// environment running it — the same question [`super::environment_behind_load_balancer`]
/// answers for a load balancer's host. Compared against the address the
/// environment's own stored inventory mints, so nothing but an instance this
/// service provisioned answers here, and an address literal names no Region, so
/// every live environment of the store is asked.
pub fn environment_at_instance_address<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    address: &str,
) -> Option<&'store Environment> {
    store.environments.values().find(|environment| {
        !environment.is_terminated()
            && environment
                .resources
                .as_ref()
                .is_some_and(|resources| {
                    resources.load_balancer.is_none()
                        && resources
                            .instances
                            .iter()
                            .any(|instance| instance_address(instance) == address)
                })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the value an environment PUBLISHES for a client to reach the name its
    /// CNAME prefix holds is the address this emulator answers that traffic at —
    /// the `host:port` the plane is served on, then the plane path naming the
    /// Region and that prefix — and it reads back as that prefix in that Region.
    #[test]
    fn a_published_address_is_the_one_this_emulator_answers_at() {
        // One authority stands for the socket the core assigned: what the rows
        // span is what the composition generalises over — the Region, the length
        // and case of the prefix, a Region no Region label admits, and a prefix
        // carrying the delimiters an authority or a path is written with.
        let authority = "127.0.0.1:34567";
        let rows: &[(&str, &str, &str)] = &[
            ("a name", "us-west-2", "published-name"),
            ("another region", "eu-central-1", "published-name"),
            (
                "a region whose name has three parts",
                "ap-southeast-2",
                "published-name",
            ),
            ("the shortest prefix", "us-west-2", "abcd"),
            ("the longest prefix", "us-west-2", &"q".repeat(63)),
            ("a mixed-case prefix", "us-west-2", "Published-NAME"),
            (
                "a region that is no region label",
                "us-west-2/../another",
                "published-name",
            ),
            (
                "a prefix carrying an authority delimiter",
                "us-west-2",
                "evil.example:8080/x",
            ),
        ];
        for (case, region, prefix) in rows {
            let published = fully_qualified_cname(authority, region, prefix);
            let label = addressing::dns_label(prefix);
            assert_eq!(
                published,
                format!(
                    "{authority}{}",
                    environment_plane_path(published_region(region), &label)
                ),
                "case {case:?}: expected the socket's own address and the plane path of this \
                 prefix in this Region, got {published:?}"
            );
            // The address a client dials is this emulator's own: the authority it
            // names is the one the plane answers on, whatever a request's values
            // carried — a prefix cannot move the port or the host.
            assert!(
                published.starts_with(&format!("{authority}/")),
                "case {case:?}: expected the address this emulator answers on, got {published:?}"
            );
            // And it reads back as that prefix in that Region, which is the one
            // reading the plane serves a request to it by.
            assert_eq!(
                environment_address_parts(&published),
                Some((published_region(region), label.as_str())),
                "case {case:?}: expected the Region and the prefix to read back, got \
                 {published:?}"
            );
        }
    }

    /// RULE: a CNAME prefix in a Region names ONE value — the one
    /// [`fully_qualified_cname`] mints — and the environment that TAKES that
    /// prefix publishes exactly that value, read off the name its own record
    /// carries, so the two reads cannot be two strings. A launch that STATED its
    /// prefix knows that value from the accepted call onwards; one that stated
    /// none has its name generated by the provisioning and publishes nothing until
    /// the initial deployment has finished.
    #[test]
    fn an_environment_publishes_the_one_value_its_prefix_names() {
        // One authority stands for the socket the core assigned. The rows span
        // what the mint generalises over: the Region, the length and case of the
        // prefix, and a prefix carrying the delimiters an authority or a path is
        // written with.
        let authority = "127.0.0.1:34567";
        let rows: &[(&str, &str, &str)] = &[
            ("a name", "us-west-2", "published-name"),
            ("another region", "eu-central-1", "published-name"),
            (
                "a region whose name has three parts",
                "ap-southeast-2",
                "published-name",
            ),
            ("the shortest prefix", "us-west-2", "abcd"),
            ("the longest prefix", "us-west-2", &"q".repeat(63)),
            ("a mixed-case prefix", "us-west-2", "Published-NAME"),
            (
                "a prefix carrying an authority delimiter",
                "us-west-2",
                "evil.example:8080/x",
            ),
        ];
        for (case, region, prefix) in rows {
            let one_value = fully_qualified_cname(authority, region, prefix);
            // A launch that STATED this prefix: the value is the environment's
            // from the accepted call onwards, in every status.
            let mut stated = launched_for(region, prefix, true);
            for status in [STATUS_LAUNCHING, STATUS_READY] {
                stated.status = status.to_string();
                let published = stated.published_cname(authority);
                assert_eq!(
                    published.as_deref(),
                    Some(one_value.as_str()),
                    "case {case:?}: a stated prefix names one value in {status}, got {published:?}"
                );
            }
            // A launch that stated NONE has its name generated by the
            // provisioning, so nothing is published until that has finished — and
            // then it is the same one value.
            let mut generated = launched_for(region, prefix, false);
            assert_eq!(
                generated.published_cname(authority),
                None,
                "case {case:?}: a generated prefix publishes nothing while launching"
            );
            generated.status = STATUS_READY.to_string();
            assert_eq!(
                generated.published_cname(authority).as_deref(),
                Some(one_value.as_str()),
                "case {case:?}: the provisioned environment publishes the one value its prefix \
                 names"
            );
            // Which reads back as that prefix in that Region — the reading the
            // plane serves a request to it by, and the route back to the prefix a
            // client feeds into `CheckDNSAvailability` or `SwapEnvironmentCNAMEs`.
            assert_eq!(
                environment_address_parts(&one_value),
                Some((
                    published_region(region),
                    addressing::dns_label(prefix).as_str()
                )),
                "case {case:?}: expected the Region and the prefix to read back, got \
                 {one_value:?}"
            );
        }
    }

    /// An environment freshly launched on the CNAME prefix `cname_prefix` in
    /// `region`, which is the record the published value is read off. `stated` is
    /// whether the launch's caller named that prefix.
    fn launched_for(region: &str, cname_prefix: &str, stated: bool) -> Environment {
        Environment::launching(EnvironmentLaunch {
            environment_id: "e-abcdef1234".to_string(),
            environment_name: "published-value".to_string(),
            sequence: 1,
            region,
            cname_prefix: cname_prefix.to_string(),
            cname_prefix_stated: stated,
            application_name: "published-value-app",
            version_label: None,
            solution_stack_name: None,
            platform_arn: None,
            template_name: None,
            description: None,
            tier: None,
            option_settings: Vec::new(),
            operations_role: None,
            tags: Vec::new(),
            environment_links: Vec::new(),
            request_id: "published-value-request",
        })
    }

    /// RULE: the address an environment publishes for its own INSTANCE is an
    /// address of the machine this emulator runs on — a host address of the
    /// loopback range — one per instance, and it reads back as that instance's
    /// address rather than as a name.
    #[test]
    fn an_instances_address_is_one_of_this_machines() {
        let instances = ["i-0123456789abcdef0", "i-00000000000000001", "i-abcdef"];
        let mut minted: Vec<String> = Vec::new();
        for instance in instances {
            let address = instance_address(instance);
            assert_eq!(
                address,
                instance_address(instance),
                "case {instance:?}: expected one address however often it is read"
            );
            let parsed: ::std::net::IpAddr = address.parse().unwrap_or_else(|_| {
                panic!("case {instance:?}: expected an IP address, got {address:?}")
            });
            assert!(
                parsed.is_loopback(),
                "case {instance:?}: expected an address of this machine, got {address:?}"
            );
            assert!(
                !address.contains(':') && !address.contains('/'),
                "case {instance:?}: an address carries no port and no path, got {address:?}"
            );
            assert_eq!(
                published_host(&address),
                Some(PublishedHost::Instance {
                    address: address.as_str()
                }),
                "case {instance:?}: expected {address:?} to read back as that instance's address"
            );
            minted.push(address);
        }
        let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "expected one address per instance, got {minted:?}"
        );
    }

    /// RULE: the plane PATH that addresses an environment ITSELF is keyed by its
    /// `EnvironmentId`, so it is never read as the published name of a prefix —
    /// which is what keeps a request to it reaching its own environment when a
    /// swap moves the names.
    #[test]
    fn an_environments_own_address_is_keyed_by_its_id() {
        let rows: &[(&str, &str, &str)] = &[
            ("an environment of this Region", "us-west-2", "e-abcdef1234"),
            ("an environment of another Region", "eu-central-1", "e-0000000001"),
        ];
        for (case, region, environment_id) in rows {
            let own = environment_own_plane_path(region, environment_id);
            assert_eq!(
                addressed_environment_path(&own),
                Some((
                    AddressedEnvironment::OwnAddress {
                        region,
                        environment_id,
                    },
                    "/"
                )),
                "case {case:?}: expected {own:?} to address the environment itself"
            );
            assert_eq!(
                environment_address_parts(&format!("127.0.0.1:34567{own}")),
                None,
                "case {case:?}: expected an own address to name no CNAME prefix, got {own:?}"
            );
        }
    }

    /// RULE: the host of an environment's LOAD BALANCER, as Amazon Web Services
    /// publishes one, reads back as that load balancer in that Region — which is
    /// what a load-balanced environment publishes as its `EndpointURL`
    /// ([`Environment::endpoint_url`]) and how a request stating it is served the
    /// environment it fronts ([`super::environment_behind_load_balancer`]).
    #[test]
    fn a_load_balancers_host_reads_back_as_that_load_balancer() {
        // The rows span what the form generalises over: the zone the name sits in,
        // the Region, and the case and delimiters of the load balancer's own name.
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a load balancer of this Region",
                LOAD_BALANCER_ZONE,
                "us-west-2",
                "awseb-e-abcdef-stack-AWSEBLoadBalancer-XYZ",
                "awseb-e-abcdef-stack-awsebloadbalancer-xyz",
            ),
            (
                "a load balancer of another Region",
                "emulator.test",
                "eu-central-1",
                "AWSEBLoadBalancer-Xyz",
                "awsebloadbalancer-xyz",
            ),
            (
                "a name carrying the delimiters of an authority",
                "localhost",
                "us-west-2",
                "evil.example:8080/x",
                &::service_common::data_plane_addressing::dns_label("evil.example:8080/x"),
            ),
        ];
        for (case, zone, region, load_balancer_name, label) in rows {
            let host = load_balancer_host(zone, region, load_balancer_name);
            assert!(
                host.ends_with(&format!(".{LOAD_BALANCER_SEGMENT}.{zone}")),
                "case {case:?}: expected the load-balancing service's label in {zone:?}, got \
                 {host:?}"
            );
            assert_eq!(
                published_host(&host),
                Some(PublishedHost::LoadBalancer {
                    region: published_region(region),
                    load_balancer: label,
                }),
                "case {case:?}: expected {host:?} to read back as that load balancer"
            );
        }
    }

    /// RULE: a host that is no published address of this service reads back as
    /// none — whatever it is shaped like.
    #[test]
    fn a_host_that_names_no_published_address_reads_back_as_none() {
        // The rows span the ways a host misses the form: another service's label,
        // too few labels, an empty label, and the emulator's own endpoint by name.
        let rows: &[(&str, &str)] = &[
            ("another service's name", "queue.us-west-2.sqs.localhost"),
            ("no domain under the name", "published-name.us-west-2.elasticbeanstalk"),
            ("no service label", "published-name.us-west-2"),
            ("an empty leading label", ".us-west-2.elasticbeanstalk.localhost"),
            ("the emulator's own endpoint", "localhost"),
            ("nothing at all", ""),
            // This service's own API endpoint, which is no environment's address:
            // its leading label is the service's own.
            (
                "the service's regional endpoint",
                "elasticbeanstalk.us-west-2.amazonaws.com",
            ),
            // More labels than a published name carries between its prefix and
            // its Region: an environment's name carries ONE label of its own
            // there ([`published_environment_cname`]), never two.
            (
                "a name carrying two sub-domains of its own",
                "published-name.eba-abcdef12.e-abcdef1234.us-west-2.elasticbeanstalk.com",            ),
        ];
        for (case, host) in rows {
            let read = published_host(host);
            assert!(
                read.is_none(),
                "case {case:?}: expected {host:?} to name no published address, got {read:?}"
            );
        }
    }

    /// RULE: the port a client dialled is not part of the name, and neither is a
    /// trailing root dot or the case a client wrote the service label in; and an
    /// environment's published name — which carries a label of its own between the
    /// prefix and the Region — reads back as the same prefix in the same Region as
    /// the bare name that prefix reserves.
    #[test]
    fn a_published_host_is_read_the_way_dns_compares_names() {
        let expected = PublishedHost::Name {
            region: "us-west-2",
            cname_prefix: "published-name",
        };
        for host in [
            "published-name.us-west-2.elasticbeanstalk.com",
            "published-name.us-west-2.elasticbeanstalk.com:8080",
            "published-name.us-west-2.elasticbeanstalk.com.",
            "published-name.us-west-2.ElasticBeanstalk.com",
            "published-name.us-west-2.elasticbeanstalk.localhost",
            // The name an environment PUBLISHES for that prefix, with the label
            // the environment itself is named by under the Region.
            "published-name.eba-abcdef12.us-west-2.elasticbeanstalk.com",
            "published-name.eba-abcdef12.us-west-2.elasticbeanstalk.com:8080",
        ] {
            assert_eq!(
                published_host(host),
                Some(expected),
                "case {host:?}: expected the same published name"
            );
        }
    }

    /// RULE: the name an environment PUBLISHES for the prefix it took is that
    /// prefix as its first label, the environment's own label, the Region and this
    /// service's zone — carrying no port and no path — and it reads back as that
    /// prefix in that Region, which is the reading a request to it is served by.
    #[test]
    fn a_published_environment_name_leads_with_the_prefix_it_took() {
        // The rows span what the composition generalises over: the Region, the
        // length and the case of the prefix, and a prefix carrying the delimiters
        // a name cannot hold.
        let rows: &[(&str, &str, &str, &str)] = &[
            ("a name", "us-west-2", "published-name", "e-abcdef1234"),            (
                "another region",
                "eu-central-1",
                "published-name",
                "e-0000000001",
            ),
            ("the shortest prefix", "us-west-2", "abcd", "e-abcdef1234"),
            (
                "the longest prefix",
                "us-west-2",
                &"q".repeat(63),
                "e-abcdef1234",
            ),
            (
                "a mixed-case prefix",
                "us-west-2",
                "Published-NAME",
                "e-abcdef1234",
            ),
            (
                "a prefix carrying an authority delimiter",
                "us-west-2",
                "evil.example:8080/x",
                "e-abcdef1234",
            ),
        ];
        for (case, region, prefix, environment_id) in rows {
            let published = published_environment_cname(region, prefix, environment_id);
            let label = addressing::dns_label(prefix);
            let own = published_name_label(environment_id);
            assert_eq!(
                published,
                format!("{label}.{own}.{}.{CNAME_ZONE}", published_region(region)),
                "case {case:?}: expected the prefix, this environment's label, the Region and \
                 the zone, got {published:?}"
            );
            assert!(
                own.starts_with(PUBLISHED_NAME_LABEL_PREFIX)
                    && own.len()
                        == PUBLISHED_NAME_LABEL_PREFIX.len() + PUBLISHED_NAME_LABEL_LENGTH,
                "case {case:?}: expected the label Elastic Beanstalk forms, got {own:?}"
            );
            assert!(
                !published.contains(':') && !published.contains('/'),
                "case {case:?}: a name carries no port and no path, got {published:?}"
            );
            assert_eq!(
                published.split('.').next(),
                Some(label.as_str()),
                "case {case:?}: expected the prefix as the first label, got {published:?}"
            );
            assert_eq!(
                environment_address_parts(&published),
                Some((published_region(region), label.as_str())),
                "case {case:?}: expected the Region and the prefix to read back, got \
                 {published:?}"
            );
        }
    }
}
