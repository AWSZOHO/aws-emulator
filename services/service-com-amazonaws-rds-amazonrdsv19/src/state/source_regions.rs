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
//! Two rules decide membership, and both come from what a cross-Region feature of this
//! service can reach:
//!
//! * a source Region is in the SAME PARTITION as the Region of the call — the ARN namespace
//!   a cross-Region source is named by carries the partition
//!   (`StartDBInstanceAutomatedBackupsReplication$SourceDBInstanceArn`,
//!   "arn:aws:rds:us-west-2:123456789012:db:mydatabase"), and no cross-Region copy or
//!   replication of this service crosses from one partition into another;
//! * the Region of the CALL is not one of its own sources: the report names the Regions the
//!   CURRENT Region can take a replica or a copy FROM, and the current Region's own
//!   resources are already the ones it reports.

/// The `Status` of a source Region this emulator reports: `available`.
///
/// `SourceRegion$Status` is "the status of the source Amazon Web Services Region", with no
/// modelled vocabulary. Every Region this report names is one this emulator serves the
/// cross-Region operations of — a copy, a read replica and a backup replication naming a
/// source in it are all answered here — so each is reported available; a Region that is not
/// a source at all is left out of the report rather than named with another status.
pub const SOURCE_REGION_AVAILABLE_STATUS: &str = "available";

/// What a source Region this emulator reports answers for
/// `SourceRegion$SupportsDBInstanceAutomatedBackupsReplication` ("indicates whether the
/// source Amazon Web Services Region supports replicating automated backups to the current
/// Amazon Web Services Region"): `true`.
///
/// What decides whether `StartDBInstanceAutomatedBackupsReplication` serves a source at all
/// here is the source instance's ENGINE (`engine_replicates_automated_backups`) and not
/// which Region it is in — a source in any Region this report names is replicated into the
/// Region of the call — so no Region it names is reported as unable to.
pub const SOURCE_REGION_SUPPORTS_BACKUP_REPLICATION: bool = true;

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
/// It NAMES the Region rather than addressing this process: the report's whole subject is
/// which Regions can be sources, so each record has to name a Region a caller can tell from
/// the next, which the one address this emulator is served at cannot do — and a caller does
/// not dial it to use the feature either, since a cross-Region source is named to this
/// service by its Region or its ARN (`CopyDBClusterSnapshot$SourceRegion`,
/// `StartDBInstanceAutomatedBackupsReplication$SourceDBInstanceArn`) and the call stays on
/// the endpoint the client is configured with.
#[must_use]
pub fn source_region_endpoint(region: &str) -> String {
    format!(
        "https://{}",
        ::service_common::data_plane_addressing::partition_service_endpoint_host(
            super::ARN_NAMESPACE,
            region
        )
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

/// Every Region `region` can take a cross-Region read replica, DB snapshot copy or
/// replicated automated backup FROM, in ascending Region-code order.
///
/// The Regions of `region`'s own partition ([`region_partition`]) other than `region`
/// itself, drawn from the catalog of Regions this emulator publishes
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
        .filter(|candidate| {
            !candidate.eq_ignore_ascii_case(region) && region_partition(candidate) == partition
        })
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

    /// The sources of a Region are its partition's other Regions: the Region itself is never
    /// among them, every reported Region is in its partition, and the sequence is the
    /// catalog's ascending order with no repeats.
    #[test]
    fn a_regions_sources_are_its_partitions_other_regions() {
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
                !sources.contains(&region),
                "case {region:?}: a Region is not one of its own sources, got {sources:?}"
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
                "case {region:?}: expected the partition's other Regions, got none"
            );
        }
    }

    /// A source Region is named by the endpoint identity of this service IN THAT REGION: the
    /// scheme, this service's endpoint prefix, the Region and the zone that Region's partition
    /// publishes its endpoints in. The rows differ along the Region's partition and the shape
    /// of its code.
    #[test]
    fn a_source_regions_endpoint_names_that_region() {
        // The zone of each partition is the shared reading's
        // (`service_common::data_plane_addressing::partition_service_endpoint_host`), so this
        // module writes no second suffix table of its own.
        let cases: &[(&str, &str)] = &[
            ("us-east-1", "https://rds.us-east-1.amazonaws.com"),
            ("ap-southeast-4", "https://rds.ap-southeast-4.amazonaws.com"),
            ("cn-north-1", "https://rds.cn-north-1.amazonaws.com.cn"),
            ("us-gov-west-1", "https://rds.us-gov-west-1.amazonaws.com"),
            ("us-iso-east-1", "https://rds.us-iso-east-1.c2s.ic.gov"),
        ];
        for (region, expected) in cases {
            let endpoint = source_region_endpoint(region);
            assert_eq!(
                endpoint, *expected,
                "case {region:?}: expected that Region's own regional endpoint, got {endpoint:?}"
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
}
