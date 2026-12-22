Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: c8045ab0ae6cba53289ea6188723c944d2838a0f

# Read the Region of an Availability Zone name through service_common::aws_availability_zones instead of re-deriving it in the discovery pass

_Filed: 2026-12-22T02:58:17Z_
_Operation: ListLinuxSubscriptionInstances | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c8045ab0ae6cba53289ea6188723c944d2838a0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The discovery pass decides which source Region an EC2 instance belongs to by re-deriving "the Region part of an Availability Zone name" by hand, in `zone_is_in_region`. That reading already exists once in this tree, in `service_common::aws_availability_zones::region_of_zone`, whose module doc states the very same rule and whose `split_zone` implements it — and `service-common` is already a direct dependency of this crate (it is how the crate reads JWTs, ARNs, page tokens and the caller principal). Keeping a second private copy of the `<region><letter>` grammar means the two can drift: the shared module is maintained alongside the published zone names (it already carries the per-Region zone-letter table and the Local/Wavelength-Zone cases), while this copy is a two-line `strip_prefix` that nothing outside this file pins.

The fix is to express `zone_is_in_region(zone, region)` as `region_of_zone(zone) == Some(region)` and delete the private copy. Every zone name the EC2 emulator mints for a discovered instance is the canonical `<region><letter>` form, which both spellings answer identically, so no response and no existing test changes.

## Evidence

The hand-rolled copy, with the doc sentence it derives the grammar from — `services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/state/discovery.rs:657`:

    /// Whether the Availability Zone `zone` is in Region `region`.
    ///
    /// An Availability Zone is named by "the Region code, followed by a letter identifier"
    /// (Amazon EC2 User Guide, "Regions and Zones"), which is also how the owner of zones names
    /// them, so the Region an instance runs in is the one its `Placement$AvailabilityZone`
    /// carries. A zone name of any other form — a Local Zone's, say — names no Region here and
    /// so belongs to none of the source Regions.
    fn zone_is_in_region(zone: &str, region: &str) -> bool {
        zone.strip_prefix(region).is_some_and(|identifier| {
            identifier.len() == 1 && identifier.bytes().all(|byte| byte.is_ascii_lowercase())
        })
    }

Its one call site — `.../src/state/discovery.rs:636`:

        if !zone_is_in_region(zone, region) {
            return None;
        }

The shared reading the workspace already holds — `services/common/src/aws_availability_zones.rs:66`:

    /// The Region part of an Availability Zone name, or `None` for a value that is not of the
    /// `<region><letter>` form (the Region part ends in the Region's number).
    pub fn region_of_zone(zone: &str) -> Option<&str> {
        split_zone(zone).map(|(region, _)| region)
    }

and `services/common/src/aws_availability_zones.rs:74`:

    fn split_zone(zone: &str) -> Option<(&str, &str)> {
        let last_digit = zone.rfind(|c: char| c.is_ascii_digit())?;
        let (region, letter) = zone.split_at(last_digit + 1);
        (!letter.is_empty() && letter.chars().all(|c| c.is_ascii_alphabetic()))
            .then_some((region, letter))
    }

It is exported — `services/common/src/lib.rs:300`: `pub mod aws_availability_zones;` — and the crate already depends on it, `services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/Cargo.toml:36`: `service-common = { path = "../common" }`.

Test coverage that pins the behaviour this must not change: `tests/all/discovery_from_ec2.rs` (instances launched through the EC2 emulator in a source Region are reported by both discovery lists), `tests/all/shared_discovery_report.rs`, `tests/all/discovery_partial_inventory_read.rs` and `tests/all/discovery_hops_ask_a_page_the_owner_serves.rs` — all of which drive the pass end to end with canonical `<region><letter>` zone names.

## Steps to Reproduce

1. Open services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/state/discovery.rs and read `zone_is_in_region` at line 657 and its call from `held_instance` at line 636.
2. Open services/common/src/aws_availability_zones.rs and read `region_of_zone` (line 66) with `split_zone` (line 74): the same `<region><letter>` reading, stated once for the workspace.
3. Confirm the dependency is already declared: services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/Cargo.toml:36 names `service-common`, and services/common/src/lib.rs:300 exports `aws_availability_zones`.
4. Observe that the discovery pass therefore carries a private second copy of a rule the shared module already owns, with nothing keeping the two in step.
