// SPDX-License-Identifier: CC0-1.0

//! The SOURCE REGIONS of a Region: the Amazon Web Services Regions a cross-Region read
//! replica, DB snapshot copy or automated-backup replication can be made FROM into the
//! Region a request was signed for.
//!
//! `DescribeSourceRegions` "returns a list of the source Amazon Web Services Regions where
//! the current Amazon Web Services Region can create a read replica, copy a DB snapshot
//! from, or replicate automated backups from", and that list is SERVICE DATA rather than a
//! property of any stored resource: it is the same answer before and after anything is
//! created, exactly as the engine-version and option catalogs of this front door are. What
//! it reports is therefore derived here, from the Region catalog this emulator publishes,
//! and not from the records a Region happens to hold — a Region holding no resource yet is
//! still a Region a snapshot can be copied from.
//!
//! One rule decides membership, and it comes from what a cross-Region feature of this
//! service can reach: a source Region is in the SAME PARTITION as the Region of the call —
//! the ARN namespace a cross-Region source is named by carries the partition
//! (`StartDBInstanceAutomatedBackupsReplication$SourceDBInstanceArn`,
//! "arn:aws:rds:us-west-2:123456789012:db:mydatabase"), and no cross-Region copy or
//! replication of this service crosses from one partition into another. The Region of the
//! CALL is one of them: a read replica and a snapshot copy can both be made from a resource
//! in the Region they are made in, so the report names that Region too — with the one of its
//! columns that IS cross-Region only (`SupportsDBInstanceAutomatedBackupsReplication`)
//! answered `false` for it.
//!
//! What each record REPORTS about its Region is published per-Region data rather than one
//! value repeated down the report: the endpoint AWS publishes for that Region's own Amazon RDS
//! API ([`source_region_endpoint`], carried for the Regions a cross-Region call reaches
//! ACROSS; the Region of the call is named by this service's Region-less endpoint in that
//! Region's own partition, [`source_region_endpoint_in`]) and whether automated backups
//! replicate from it into the Region of the call
//! ([`supports_automated_backups_replication`]) are each looked up for the Region of the row.

/// The `Status` of a source Region this emulator reports: `available`.
///
/// `SourceRegion$Status` is "the status of the source Amazon Web Services Region", with no
/// modelled vocabulary. Every Region this report names is one this emulator serves the
/// cross-Region operations of — a copy, a read replica and a backup replication naming a
/// source in it are all answered here — so each is reported available; a Region that is not
/// a source at all is left out of the report rather than named with another status.
pub const SOURCE_REGION_AVAILABLE_STATUS: &str = "available";

/// Every Amazon Web Services Region cross-Region automated-backup replication is AVAILABLE
/// in, in ascending Region-code order.
///
/// Source: the Region-support list of "Replicating automated backups to another Amazon Web
/// Services Region" in the Amazon RDS User Guide, which publishes the Regions the feature is
/// available in — US East (N. Virginia), US East (Ohio), US West (N. California), US West
/// (Oregon), Asia Pacific (Mumbai), Asia Pacific (Seoul), Asia Pacific (Singapore), Asia
/// Pacific (Sydney), Asia Pacific (Tokyo), Canada (Central), Europe (Frankfurt) and Europe
/// (Ireland). Availability is a property of the REGION, published per Region, so it is
/// carried here as a catalog and looked up for each Region a report names rather than
/// answered with one value for every Region.
const AUTOMATED_BACKUPS_REPLICATION_REGIONS: [&str; 12] = [
    "ap-northeast-1",
    "ap-northeast-2",
    "ap-south-1",
    "ap-southeast-1",
    "ap-southeast-2",
    "ca-central-1",
    "eu-central-1",
    "eu-west-1",
    "us-east-1",
    "us-east-2",
    "us-west-1",
    "us-west-2",
];

/// Whether the source Region `source` supports replicating automated backups INTO the Region
/// `current`, as `SourceRegion$SupportsDBInstanceAutomatedBackupsReplication` reports it
/// ("indicates whether the source Amazon Web Services Region supports replicating automated
/// backups to the current Amazon Web Services Region").
///
/// A replication has two ends and both are Regions the feature is available in
/// ([`AUTOMATED_BACKUPS_REPLICATION_REGIONS`]): the backups leave `source` and arrive in
/// `current`, so a Region outside the published list neither sends its automated backups nor
/// takes another Region's, and every row of a report made for such a Region answers `false`.
///
/// A Region is not a cross-Region source of ITSELF either: replicating automated backups is
/// cross-Region by definition — "to another Amazon Web Services Region" — so the record the
/// report carries for the Region of the call answers `false`, whichever Region that is.
///
/// Region names are matched however the caller spells them, as a Region read off a credential
/// scope is.
#[must_use]
pub fn supports_automated_backups_replication(source: &str, current: &str) -> bool {
    let available = |region: &str| {
        AUTOMATED_BACKUPS_REPLICATION_REGIONS
            .iter()
            .any(|published| published.eq_ignore_ascii_case(region))
    };
    !source.eq_ignore_ascii_case(current) && available(source) && available(current)
}

/// The ENDPOINT the source Region `source` is named by in a report made for the Region
/// `current`, as `SourceRegion$Endpoint` reports it ("the endpoint for the source Amazon Web
/// Services Region endpoint").
///
/// A Region OTHER than the Region of the call is named by the endpoint AWS publishes for this
/// service in it ([`source_region_endpoint`]) — the address a cross-Region source is reached
/// across Regions at. The record of the Region the call was made IN is reached across no
/// Region at all, and it is named by this service's REGION-LESS endpoint in that Region's own
/// partition ([`region_less_endpoint_host`]): the caller is already on that Region's endpoint,
/// so its record carries the service's own host rather than a second spelling of the address
/// the request was made to.
///
/// Region names are matched however the caller spells them, as a Region read off a credential
/// scope is.
#[must_use]
pub fn source_region_endpoint_in(source: &str, current: &str) -> String {
    if source.eq_ignore_ascii_case(current) {
        return format!("https://{}", region_less_endpoint_host(current));
    }
    source_region_endpoint(source)
}

/// The ENDPOINT the source Region `region`'s own Amazon RDS API is named by, as
/// `SourceRegion$Endpoint` reports it ("the endpoint for the source Amazon Web Services
/// Region endpoint").
///
/// The endpoint IDENTITY of this service in that Region — the `https` scheme, this service's
/// own `endpointPrefix` (`smithy_query(query="service_info")`: `endpointPrefix` `rds`, the
/// same token as its `arnNamespace`), the Region, and the zone THAT REGION'S partition
/// publishes its endpoints in — read through the tree's one statement of that name
/// (`service_common::data_plane_addressing::partition_service_endpoint_host`, "advertises the
/// endpoint of a region to a client that discovers it: both carry the service and the region,
/// which is what lets a caller tell one region's endpoint from another's"). The partition-aware
/// reading is the one this report needs, because the Regions it names are not all of the
/// partition this emulator's own ARNs name.
///
/// A Region AWS publishes a Region-less endpoint for ([`REGIONS_PUBLISHING_A_REGION_LESS_HOST`])
/// is named by that host instead, since the report carries the endpoint AWS publishes for a
/// Region rather than the host form rebuilt from the Region's code.
///
/// It NAMES the Region rather than addressing this process: the report's whole subject is
/// which Regions can be sources, so each record has to name a Region a caller can tell from
/// the next, which the one address this emulator is served at cannot do — and a caller does
/// not dial it to use the feature either, since a cross-Region source is named to this
/// service by its Region or its ARN (`CopyDBClusterSnapshot$SourceRegion`,
/// `StartDBInstanceAutomatedBackupsReplication$SourceDBInstanceArn`) and the call stays on
/// the endpoint the client is configured with.
#[must_use]
pub fn source_region_endpoint(region: &str) -> String {
    if REGIONS_PUBLISHING_A_REGION_LESS_HOST
        .iter()
        .any(|named| named.eq_ignore_ascii_case(region))
    {
        return format!("https://{}", region_less_endpoint_host(region));
    }
    format!(
        "https://{}",
        ::service_common::data_plane_addressing::partition_service_endpoint_host(
            super::ARN_NAMESPACE,
            region
        )
    )
}

/// The Regions whose published Amazon RDS endpoint is this service's REGION-LESS host rather
/// than the regional host form.
///
/// Source: the Amazon RDS row of the AWS General Reference's service endpoints and quotas,
/// which publishes the endpoint of every Region this service is available in: each is the
/// regional host except the Region this service was first served in, whose published endpoint
/// is the Region-less one it has been reached at since before regional hosts existed.
const REGIONS_PUBLISHING_A_REGION_LESS_HOST: [&str; 1] = ["us-east-1"];

/// This service's REGION-LESS endpoint host in `region`'s own partition: this service's
/// `endpointPrefix` (`smithy_query(query="service_info")`: `rds`) in the zone THAT partition
/// publishes its endpoints in (`service_common::data_plane_addressing`'s one statement of that
/// zone), with no Region in it.
///
/// Derived from the Region's partition rather than written down, because the zone differs per
/// partition: a Region of the China partition carries that partition's zone and an isolated
/// Region its own, exactly as the regional host of [`source_region_endpoint`] does.
#[must_use]
pub fn region_less_endpoint_host(region: &str) -> String {
    format!(
        "{}.{}",
        super::ARN_NAMESPACE,
        ::service_common::data_plane_addressing::partition_endpoint_dns_suffix(region)
    )
}

/// The PARTITION the Region `region` belongs to, as an ARN names it.
///
/// Read off the Region code itself, which is where AWS states it: a Region of the China
/// partition is `cn-…` (`aws-cn`), one of the European Sovereign Cloud `eusc-…` (`aws-eusc`), a
/// GovCloud Region `us-gov-…` (`aws-us-gov`), an isolated Region carries `iso` in its second
/// group — `us-iso-east-1` (`aws-iso`), `us-isob-east-1` (`aws-iso-b`), `eu-isoe-west-1`
/// (`aws-iso-e`), `us-isof-south-1` (`aws-iso-f`) — and every other Region is in the commercial
/// partition (`aws`). The isolated partitions are named by the RULE that joins the letter after
/// `iso` to the partition name, rather than by a table of the four that exist, so a Region of an
/// isolated partition this emulator has not heard of still lands in its own partition instead of
/// in the commercial one.
#[must_use]
pub fn region_partition(region: &str) -> String {
    let folded = region.to_ascii_lowercase();
    let mut groups = folded.split('-');
    let first = groups.next().unwrap_or_default();
    let second = groups.next().unwrap_or_default();
    if first == "cn" {
        return "aws-cn".to_string();
    }
    if first == "eusc" {
        return "aws-eusc".to_string();
    }
    if second == "gov" {
        return format!("aws-{first}-gov");
    }
    if let Some(letter) = second.strip_prefix("iso") {
        return if letter.is_empty() {
            "aws-iso".to_string()
        } else {
            format!("aws-iso-{letter}")
        };
    }
    "aws".to_string()
}

/// Every Region `region` can take a read replica, DB snapshot copy or replicated automated
/// backup FROM, in ascending Region-code order.
///
/// The Regions of `region`'s own partition ([`region_partition`]), `region` itself among
/// them, drawn from the catalog of Regions this emulator publishes
/// (`emulator_telemetry::policy::KNOWN_REGIONS`, "every AWS region the wire may carry",
/// already sorted) — the same source the Region catalog of the service that publishes each
/// Region's opt-in status derives from, rather than a second hand-written membership list
/// that would drift from it.
///
/// The order is the catalog's, which is ascending by Region code, and it is also the order
/// the report pages through: a `Marker` names a position in this sequence
/// (`super::paginate`).
#[must_use]
pub fn source_regions_of(region: &str) -> Vec<&'static str> {
    let partition = region_partition(region);
    ::emulator_telemetry::policy::KNOWN_REGIONS
        .iter()
        .copied()
        .filter(|candidate| region_partition(candidate) == partition)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Region's partition is read off its own code, by the rule rather than by a table:
    /// the rows below differ along the partition each Region names and along the shape of
    /// the code that names it.
    #[test]
    fn a_regions_partition_is_read_off_its_code() {
        let cases: &[(&str, &str)] = &[
            // The commercial partition: a plain cardinal direction, a compound one, and a
            // four-group code.
            ("us-east-1", "aws"),
            ("eu-central-1", "aws"),
            ("ap-southeast-4", "aws"),
            // The partitions whose Regions name them in a leading group.
            ("cn-north-1", "aws-cn"),
            ("cn-northwest-1", "aws-cn"),
            ("eusc-de-east-1", "aws-eusc"),
            ("us-gov-west-1", "aws-us-gov"),
            ("us-iso-east-1", "aws-iso"),
            ("us-isob-east-1", "aws-iso-b"),
            ("eu-isoe-west-1", "aws-iso-e"),
            ("us-isof-south-1", "aws-iso-f"),
            // A Region read off a credential scope matches whatever its case.
            ("US-GOV-EAST-1", "aws-us-gov"),
        ];
        for (region, expected) in cases {
            let partition = region_partition(region);
            assert_eq!(
                partition, *expected,
                "case {region:?}: expected the partition {expected:?}, got {partition:?}"
            );
        }
    }

    /// The sources of a Region are its partition's Regions, the Region of the call among
    /// them: every reported Region is in that partition, and the sequence is the catalog's
    /// ascending order with no repeats.
    #[test]
    fn a_regions_sources_are_its_partitions_regions() {
        // Rows differ along the partition and along how many Regions that partition holds —
        // the commercial one holds many, the China partition two, and an isolated partition
        // one beside the Region of the call.
        for region in [
            "us-east-1",
            "ap-southeast-4",
            "cn-north-1",
            "us-gov-west-1",
            "us-isof-east-1",
        ] {
            let sources = source_regions_of(region);
            let partition = region_partition(region);
            assert!(
                sources.contains(&region),
                "case {region:?}: a Region is a source of itself for a same-Region replica \
                 or copy, got {sources:?}"
            );
            assert!(
                sources
                    .iter()
                    .all(|source| region_partition(source) == partition),
                "case {region:?}: expected only Regions of {partition:?}, got {sources:?}"
            );
            assert!(
                sources.is_sorted() && sources.windows(2).all(|pair| pair[0] != pair[1]),
                "case {region:?}: expected the catalog's ascending order with no repeats, \
                 got {sources:?}"
            );
            assert!(
                !sources.is_empty(),
                "case {region:?}: expected the partition's Regions, got none"
            );
        }
    }

    /// Whether a source Region replicates its automated backups into the Region of the call
    /// is that PAIR of Regions' published fact, not one value for every row: both ends have
    /// to be Regions the feature is published as available in, and no Region replicates to
    /// itself. The rows differ along which end is outside the published list, along the
    /// partition, and along the case the Region is spelled in.
    #[test]
    fn backup_replication_support_is_looked_up_per_region_pair() {
        let cases: &[(&str, &str, bool)] = &[
            // Both ends published: replication is supported between them, in either
            // direction.
            ("us-east-1", "us-west-2", true),
            ("us-west-2", "us-east-1", true),
            // An entry the issue did not cite, read straight from the catalog.
            ("ap-northeast-2", "eu-west-1", true),
            // The SOURCE end is outside the published list: an opt-in Region, and two
            // default Regions the list does not carry.
            ("af-south-1", "us-west-2", false),
            ("eu-west-2", "us-west-2", false),
            ("sa-east-1", "us-west-2", false),
            // The CURRENT end is outside it, so every source is reported unable to
            // replicate into it.
            ("us-east-1", "il-central-1", false),
            // A Region is no cross-Region source of itself, published or not.
            ("us-west-2", "us-west-2", false),
            ("me-south-1", "me-south-1", false),
            // No Region of another partition is published for the feature at all.
            ("cn-north-1", "cn-northwest-1", false),
            ("us-gov-west-1", "us-gov-east-1", false),
            // A Region read off a credential scope matches whatever its case.
            ("US-EAST-1", "us-west-2", true),
        ];
        for (source, current, expected) in cases {
            let supported = supports_automated_backups_replication(source, current);
            assert_eq!(
                supported, *expected,
                "case {source:?} -> {current:?}: expected {expected:?}, got {supported:?}"
            );
        }
    }

    /// A source Region is named by the endpoint AWS PUBLISHES for this service in it: the
    /// regional host — the scheme, this service's endpoint prefix, the Region and the zone that
    /// Region's partition publishes its endpoints in — or the Region-less host of that
    /// partition where the published table names it. The record of the Region of the CALL is
    /// named by that Region-less host, which is its own partition's. The rows differ along the
    /// Region's partition and the shape of its code.
    #[test]
    fn a_source_regions_endpoint_names_that_region() {
        // The zone of each partition is the shared reading's
        // (`service_common::data_plane_addressing`), so this module writes no second suffix
        // table of its own. Per row: the Region, the endpoint another Region's report names it
        // by, and the endpoint ITS OWN report names it by.
        let cases: &[(&str, &str, &str)] = &[
            // The one Region whose PUBLISHED endpoint is the Region-less host
            // ([`REGIONS_PUBLISHING_A_REGION_LESS_HOST`]) — reported as published, not rebuilt
            // from the Region code.
            (
                "us-east-1",
                "https://rds.amazonaws.com",
                "https://rds.amazonaws.com",
            ),
            (
                "US-EAST-1",
                "https://rds.amazonaws.com",
                "https://rds.amazonaws.com",
            ),
            (
                "us-east-2",
                "https://rds.us-east-2.amazonaws.com",
                "https://rds.amazonaws.com",
            ),
            (
                "ap-southeast-4",
                "https://rds.ap-southeast-4.amazonaws.com",
                "https://rds.amazonaws.com",
            ),
            // Another partition's Regions carry THAT partition's zone, in the regional host
            // and in the Region-less one alike.
            (
                "cn-north-1",
                "https://rds.cn-north-1.amazonaws.com.cn",
                "https://rds.amazonaws.com.cn",
            ),
            (
                "us-gov-west-1",
                "https://rds.us-gov-west-1.amazonaws.com",
                "https://rds.amazonaws.com",
            ),
            (
                "us-iso-east-1",
                "https://rds.us-iso-east-1.c2s.ic.gov",
                "https://rds.c2s.ic.gov",
            ),
            (
                "eu-isoe-west-1",
                "https://rds.eu-isoe-west-1.cloud.adc-e.uk",
                "https://rds.cloud.adc-e.uk",
            ),
        ];
        for (region, expected, at_home) in cases {
            let endpoint = source_region_endpoint(region);
            assert_eq!(
                endpoint, *expected,
                "case {region:?}: expected that Region's own published endpoint, got \
                 {endpoint:?}"
            );
            // Named in a report made FOR another Region, the record carries that endpoint;
            // the record of the Region of the call carries its partition's Region-less host.
            let named_elsewhere = source_region_endpoint_in(region, "eu-central-1");
            assert_eq!(
                named_elsewhere, *expected,
                "case {region:?}: expected the published endpoint in another Region's report, \
                 got {named_elsewhere:?}"
            );
            let named_at_home = source_region_endpoint_in(region, region);
            assert_eq!(
                named_at_home, *at_home,
                "case {region:?}: the Region of the call is reached across no Region, so its \
                 own record names its partition's Region-less endpoint, got {named_at_home:?}"
            );
        }
    }

    /// Every Region the catalog holds is a source of some other Region of its partition: the
    /// report leaves no Region of the wire out, so a copy made from one has an origin to
    /// name.
    #[test]
    fn every_catalog_region_is_a_source_of_its_partition() {
        for region in ::emulator_telemetry::policy::KNOWN_REGIONS {
            let partition = region_partition(region);
            let elsewhere = ::emulator_telemetry::policy::KNOWN_REGIONS
                .iter()
                .find(|candidate| *candidate != region && region_partition(candidate) == partition);
            let Some(elsewhere) = elsewhere else {
                // A partition this emulator publishes exactly one Region of has no
                // cross-Region source at all, which is the right answer for it.
                continue;
            };
            let sources = source_regions_of(elsewhere);
            assert!(
                sources.contains(region),
                "case {region:?}: expected it among the sources of {elsewhere:?}, got {sources:?}"
            );
        }
    }

    /// Every Region the backup-replication catalog names is a Region of the wire, so a report
    /// made for any of them answers from the same roster the sources are drawn from.
    #[test]
    fn every_backup_replication_region_is_a_catalog_region() {
        for region in AUTOMATED_BACKUPS_REPLICATION_REGIONS {
            assert!(
                ::emulator_telemetry::policy::KNOWN_REGIONS.contains(&region),
                "case {region:?}: expected a Region of the published catalog, which does not \
                 carry it"
            );
        }
    }
}
