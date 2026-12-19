// SPDX-License-Identifier: CC0-1.0

//! The Availability Zones a deployment's `Fn::GetAZs` lists: the zones of its Region the
//! ACCOUNT can place a resource in, which is what that function answers with.
//!
//! ## The rule this module implements
//!
//! "The intrinsic function `Fn::GetAZs` returns an array that lists Availability Zones for a
//! specified Region", and the zones it lists are the ones the ACCOUNT has a DEFAULT SUBNET in
//! rather than every zone the Region publishes: the function exists so a template can place a
//! subnet or an instance in a zone the account can really use, so a zone whose default subnet
//! the account removed is not one of them. The set is therefore a fact of Amazon EC2's own
//! subnets, read from that service where the template is deployed
//! ([`zones_with_a_default_subnet`]) — not derived from the Region's name — so a change to the
//! account's default subnets moves what a redeployed template resolves.
//!
//! Read WHERE THE TEMPLATE IS DEPLOYED and then kept by the stack
//! ([`super::StoredStack::availability_zones`]), exactly as the outputs an
//! `Fn::GetStackOutput` reads are ([`super::stack_outputs`]): the deployment resolves the
//! zones once, and the stack goes on reporting what it resolved until its own next
//! deployment.
//!
//! A deployment that could not read them at all holds none, and then the zones the Region
//! PUBLISHES answer instead ([`super::template::availability_zones`]) — the same answer every
//! other read this emulator cannot make leaves in place, and never a zone list invented for
//! the occasion. An account that holds no default subnet ANYWHERE in the Region is read the
//! same way, for the reason [`zones_with_a_default_subnet`] gives.
//!
//! ## Bounds
//!
//! ONE read per deployment, of one Region's subnets, and at most
//! [`super::template::MAX_RESOLVED_LIST_LEN`] zones are kept out of it — the bound every
//! other list an expression resolves to is held to.

use ::serde_json::Value;

use super::provisioning::{call_query, xml_scalar_children_of_each};

/// Amazon EC2's signing name and the API version a request names beside the action, from its
/// model (`sigv4Name: ec2`, `version: 2016-11-15`).
const EC2_SIGNING_NAME: &str = "ec2";
const EC2_API_VERSION: &str = "2016-11-15";

/// The read that answers which zones the account has a default subnet in: "describes your
/// subnets", narrowed by the filter that service publishes for exactly this question —
/// "default-for-az - Indicates whether this is the default subnet for the Availability Zone"
/// (`DescribeSubnets$Filter`).
const DESCRIBE_SUBNETS: &str = "DescribeSubnets";
const DEFAULT_FOR_AZ_FILTER: &str = "default-for-az";

/// The element each subnet of the answer travels as, and the two members of it this read
/// uses: the zone the subnet is in and whether it is that zone's default subnet
/// (`Subnet$AvailabilityZone` / `Subnet$DefaultForAz`, in the `ec2Query` spelling of their
/// names).
const SUBNET_ITEM: &str = "item";
const AVAILABILITY_ZONE_MEMBER: &str = "availabilityZone";
const DEFAULT_FOR_AZ_MEMBER: &str = "defaultForAz";

/// How a boolean member travels in that answer.
const TRUE: &str = "true";

/// The Availability Zones of `region` the account holds a DEFAULT SUBNET in, in zone-name
/// order and without repeats, or `None` when this emulator established no such set.
///
/// Asked of Amazon EC2 itself, over that service's own wire, so the answer is the subnets that
/// service really holds — a default subnet the account deleted there stops being one of them
/// at once, and one it created again counts again. A call this emulator does not serve, or one
/// that failed inside it, establishes nothing: the caller then holds no zone set at all and the
/// Region's published zones answer instead.
///
/// So does an answer with NO default subnet in it: an account holds its default subnets inside
/// its default VPC, so having none anywhere in the Region is the state of an account that has
/// no default VPC there rather than a statement that it can use no zone of it — and a list with
/// nothing in it would leave every template that places a resource by zone undeployable. That
/// is why the reading below answers `None` for such an answer rather than an empty set.
pub async fn zones_with_a_default_subnet(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<Vec<String>> {
    let answered = call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        DESCRIBE_SUBNETS,
        &[
            ("Filter.1.Name".to_string(), DEFAULT_FOR_AZ_FILTER.to_string()),
            ("Filter.1.Value.1".to_string(), TRUE.to_string()),
        ],
    )
    .await
    .ok()?;
    default_subnet_zones_in(&answered)
}

/// [`zones_with_a_default_subnet`] for SEVERAL Regions at once, keyed by Region: what a stack
/// set's operation needs, whose instances each deploy into a Region of their own.
///
/// One read per DISTINCT Region named, made before the store is locked like the single-Region
/// read is, and a Region whose read could not be served carries no entry at all — so the
/// deployments into it fall back to that Region's published zones exactly as a deployment that
/// made no reading does.
pub async fn zones_by_region<I, S>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    regions: I,
) -> ::std::collections::BTreeMap<String, Vec<String>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut by_region = ::std::collections::BTreeMap::new();
    for region in regions {
        let region = region.as_ref();
        if by_region.contains_key(region) {
            continue;
        }
        if let Some(zones) = zones_with_a_default_subnet(ctx, region).await {
            by_region.insert(region.to_string(), zones);
        }
    }
    by_region
}

/// The zones the subnets one `DescribeSubnets` answer reports are the default subnet OF, read
/// off that answer's own entries, and `None` for an answer that reports none.
///
/// A separate function so the reading is testable without a call: an entry counts only while it
/// carries the zone it is in and reports itself as that zone's default subnet, so an answer the
/// filter was not applied to is read the same way as one it was.
fn default_subnet_zones_in(answered: &str) -> Option<Vec<String>> {
    let mut zones: Vec<String> = xml_scalar_children_of_each(answered, SUBNET_ITEM)
        .iter()
        .filter(|subnet| {
            subnet
                .get(DEFAULT_FOR_AZ_MEMBER)
                .and_then(Value::as_str)
                .is_some_and(|reported| reported.eq_ignore_ascii_case(TRUE))
        })
        .filter_map(|subnet| {
            subnet
                .get(AVAILABILITY_ZONE_MEMBER)
                .and_then(Value::as_str)
                .filter(|zone| !zone.is_empty())
                .map(ToString::to_string)
        })
        .collect();
    // "lists Availability Zones for a specified Region in alphabetical order", and one zone is
    // listed once however many subnets it holds.
    zones.sort();
    zones.dedup();
    zones.truncate(super::template::MAX_RESOLVED_LIST_LEN);
    (!zones.is_empty()).then_some(zones)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `DescribeSubnets` entry, as that service's `ec2Query` wire renders it.
    fn subnet(zone: &str, default_for_az: &str) -> String {
        format!(
            "<item><subnetId>subnet-0123456789abcdef0</subnetId>\
             <availabilityZone>{zone}</availabilityZone>\
             <defaultForAz>{default_for_az}</defaultForAz>\
             <tagSet><item><key>Name</key><value>a subnet</value></item></tagSet></item>"
        )
    }

    /// One row: the subnets one answer reports, as (zone, `DefaultForAz`) pairs, and the zones
    /// the reading must take out of it — `None` where it establishes none.
    struct Row {
        case: &'static str,
        entries: &'static [(&'static str, &'static str)],
        expected: Option<&'static [&'static str]>,
    }

    /// RULE: the zones read off an answer are the ones its DEFAULT subnets are in, in
    /// alphabetical order and once each — whatever else the answer carries — and an answer
    /// reporting no default subnet at all establishes no set.
    #[test]
    fn the_zones_read_are_the_ones_the_default_subnets_are_in() {
        let rows: &[Row] = &[
            Row {
                case: "a default subnet in each of three zones",
                entries: &[
                    ("us-west-2a", "true"),
                    ("us-west-2b", "true"),
                    ("us-west-2c", "true"),
                ],
                expected: Some(&["us-west-2a", "us-west-2b", "us-west-2c"]),
            },
            Row {
                case: "the zones answered out of order",
                entries: &[("eu-west-1c", "true"), ("eu-west-1a", "true")],
                expected: Some(&["eu-west-1a", "eu-west-1c"]),
            },
            Row {
                case: "a subnet that is not its zone's default",
                entries: &[("ap-south-1a", "true"), ("ap-south-1b", "false")],
                expected: Some(&["ap-south-1a"]),
            },
            Row {
                case: "two subnets of one zone",
                entries: &[("us-east-1a", "true"), ("us-east-1a", "true")],
                expected: Some(&["us-east-1a"]),
            },
            Row {
                case: "an entry carrying no zone",
                entries: &[("", "true"), ("us-east-2b", "true")],
                expected: Some(&["us-east-2b"]),
            },
            Row {
                case: "no default subnet at all",
                entries: &[("us-east-1a", "false")],
                expected: None,
            },
            Row {
                case: "no subnet at all",
                entries: &[],
                expected: None,
            },
        ];
        for row in rows {
            let case = row.case;
            let answered = format!(
                "<DescribeSubnetsResponse><subnetSet>{}</subnetSet></DescribeSubnetsResponse>",
                row.entries
                    .iter()
                    .map(|(zone, default_for_az)| subnet(zone, default_for_az))
                    .collect::<String>()
            );
            let zones = default_subnet_zones_in(&answered);
            let expected: Option<Vec<String>> = row
                .expected
                .map(|zones| zones.iter().map(ToString::to_string).collect());
            assert_eq!(
                zones, expected,
                "case {case:?}: expected {expected:?}, got {zones:?}"
            );
        }
    }
}
