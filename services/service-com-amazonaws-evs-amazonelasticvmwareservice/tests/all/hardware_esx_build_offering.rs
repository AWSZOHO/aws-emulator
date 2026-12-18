// SPDX-License-Identifier: CC0-1.0

//! Which ESXi builds Amazon EVS offers ON which EC2 hardware, over awsJson1_0.
//!
//! The rule under test: `GetVersions` reports one `instanceTypeEsxVersions` entry per EC2
//! instance type Amazon EVS provides, and each entry carries the builds offered for THAT
//! hardware — the whole vSphere release lines its hardware is qualified for, stated in the
//! one order the catalogue states its builds in — rather than one list repeated for every
//! type; and the two halves of the response agree, so every build a provided VCF version can
//! be installed from is offered on every instance type that version lists, which is what the
//! create path then installs a host from.
//!
//! Where the rule comes from (`smithy_query(query="shape",
//! shape="InstanceTypeEsxVersionsInfo,VcfVersionInfo,EsxVersion,InstanceType")` and
//! `smithy_query(query="operation", operation="GetVersions,CreateEnvironmentHost")`):
//!
//! * "Information about ESX versions offered for each EC2 instance type." / "The list of ESX
//!   versions offered for this instance type." (`InstanceTypeEsxVersionsInfo`, both members
//!   `@required`) — the list is stated PER instance type, so it is a fact of that hardware.
//! * "The default ESX version for this VCF version. It is based on Broadcom's Bill Of
//!   Materials (BOM)." (`VcfVersionInfo$defaultEsxVersion`) — a BOM is built on one vSphere
//!   release, so a version's installable builds are the builds of its default's release line.
//! * "EC2 instance types provided by Amazon EVS for this VCF version for creating
//!   environments." (`VcfVersionInfo$instanceTypes`, `@required`.)
//! * "If you don't specify an ESX version when adding hosts using CreateEnvironmentHost
//!   action, Amazon EVS automatically uses the default ESX version for your environment's VCF
//!   version. To find the available ESX versions for a particular VCF version, use the
//!   GetVersions action." (`CreateEnvironmentHost`) — what the catalogue publishes is what a
//!   host is installed from.
//!
//! The rows differ along what the rule generalises over: which EC2 instance type is read and
//! how many release lines its hardware carries, which provided VCF version a host runs, and
//! which published build the request names — one its hardware and its version both offer, and
//! one they do not. Every row is read off the WIRE catalogue, so a catalogue that gains
//! hardware or a build gains rows instead of leaving this suite behind.
//! `tests/all/esx_build_catalogue.rs` owns the FORM of a build identifier and the per-version
//! release-line restriction; `tests/all/provided_instance_types.rs` owns which types are
//! published at all.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::environment_lifecycle::{call, emulator, error_type, Emulator, HOST_KEY_PAIR_NAME};
use crate::esx_build_catalogue::stored_esx_version;
use crate::host_instance_type_catalogue::{deployed_environment, named_members, slug};

/// The prefix of every ESXi build identifier Amazon EVS reports.
const BUILD_PREFIX: &str = "ESXi-";

/// The vSphere RELEASE LINE a build identifier names, taken as everything up to and
/// including the first separator after the `ESXi-` prefix: `ESXi-8.0U3b-24280767` and
/// `ESXi-8.0U3k-25595708` are builds of the `ESXi-8.` line, `ESXi-9.1.1.0.25714478` of the
/// `ESXi-9.` line. Derived from the identifier rather than written out, because which lines
/// the catalogue carries is data that moves.
fn release_line(esx_version: &str) -> &str {
    let after_prefix = BUILD_PREFIX.len().min(esx_version.len());
    match esx_version[after_prefix..].find(['.', '-']) {
        Some(offset) => &esx_version[..after_prefix + offset + 1],
        None => esx_version,
    }
}

/// One `GetVersions` response, as the two halves this suite holds to each other.
struct Published {
    /// `instanceType -> esxVersions`, in the order the response reported them.
    hardware: Vec<(String, Vec<String>)>,
    /// One provided VCF version: its value, its default build and the instance types it is
    /// provided on, in the order the response reported them.
    versions: Vec<(String, String, Vec<String>)>,
}

impl Published {
    /// The builds offered for `instance_type`, or an empty slice for hardware the response
    /// reports no entry for.
    fn offered(&self, instance_type: &str) -> &[String] {
        self.hardware
            .iter()
            .find(|(reported, _)| reported == instance_type)
            .map(|(_, offered)| offered.as_slice())
            .unwrap_or(&[])
    }

    /// Every build the response offers on any hardware.
    fn all_builds(&self) -> BTreeSet<&str> {
        self.hardware
            .iter()
            .flat_map(|(_, offered)| offered.iter().map(String::as_str))
            .collect()
    }
}

/// Read both halves of the catalogue, failing the test if `GetVersions` does not answer them.
async fn published(router: &Emulator) -> Published {
    let (status, body) = call(router, "GetVersions", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the published catalogue\": expected 200 from GetVersions, got {status} ({}) \
         {body}",
        error_type(&body)
    );
    let hardware = body["instanceTypeEsxVersions"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case \"the published catalogue\": no instanceTypeEsxVersions in {body}")
        })
        .iter()
        .map(|entry| (member(entry, "instanceType"), list(entry, "esxVersions")))
        .collect();
    let versions = body["vcfVersions"]
        .as_array()
        .unwrap_or_else(|| panic!("case \"the published catalogue\": no vcfVersions in {body}"))
        .iter()
        .map(|entry| {
            (
                member(entry, "vcfVersion"),
                member(entry, "defaultEsxVersion"),
                list(entry, "instanceTypes"),
            )
        })
        .collect();
    let published = Published { hardware, versions };
    assert!(
        !published.hardware.is_empty() && !published.versions.is_empty(),
        "case \"the published catalogue\": Amazon EVS publishes at least one instance type \
         and one VCF version, got {body}"
    );
    published
}

/// One `@required` string member of a reported entry.
fn member(entry: &Value, name: &str) -> String {
    entry[name]
        .as_str()
        .unwrap_or_else(|| panic!("{name} is a required member, got {entry}"))
        .to_string()
}

/// One `@required` list-of-string member of a reported entry.
fn list(entry: &Value, name: &str) -> Vec<String> {
    entry[name]
        .as_array()
        .unwrap_or_else(|| panic!("{name} is a required member, got {entry}"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("{name} holds a non-string: {entry}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn each_instance_type_is_offered_the_whole_release_lines_its_hardware_carries() {
    let router = emulator();
    let published = published(&router).await;
    let all_builds = published.all_builds();

    // One row per instance type the catalogue publishes. "The list of ESX versions offered
    // for this instance type" is a fact of that hardware, and hardware is qualified for a
    // vSphere release as a whole: a type offered one build of a release line is offered every
    // build of it the catalogue carries, and a type offered none of them is offered none.
    let mut lines_per_type: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (instance_type, offered) in &published.hardware {
        assert!(
            !offered.is_empty(),
            "case {instance_type:?}: an instance type Amazon EVS provides is offered at least \
             one build, got {offered:?}"
        );
        let lines: BTreeSet<&str> = offered
            .iter()
            .map(|build| release_line(build.as_str()))
            .collect();
        for build in all_builds.iter().copied() {
            let carried = lines.contains(release_line(build));
            let listed = offered.iter().any(|candidate| candidate == build);
            assert_eq!(
                listed, carried,
                "case {instance_type:?}: the build {build:?} of the release line {:?} must be \
                 offered exactly when this hardware carries that line (carries it: {carried}), \
                 got {offered:?}",
                release_line(build)
            );
        }
        lines_per_type.insert(instance_type.as_str(), lines);
    }

    // And the lists are stated PER type rather than one list repeated: where the catalogue
    // offers one type fewer release lines than another, the response reports fewer builds for
    // it. Comparable by inclusion, because a line is offered on hardware qualified for it and
    // the catalogue carries no two unrelated offerings.
    let distinct: BTreeSet<&BTreeSet<&str>> = lines_per_type.values().collect();
    assert!(
        distinct.len() > 1,
        "case \"the published hardware\": the builds offered are a fact of each instance type, \
         so the catalogue must not report one shared list for every type, got {lines_per_type:?}"
    );
    for (one, one_lines) in &lines_per_type {
        for (other, other_lines) in &lines_per_type {
            assert!(
                one_lines.is_subset(other_lines) || other_lines.is_subset(one_lines),
                "case \"{one} against {other}\": the release lines one type carries must be \
                 comparable with another's, got {one_lines:?} and {other_lines:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_build_a_provided_version_installs_is_offered_on_every_type_it_lists() {
    let router = emulator();
    let published = published(&router).await;
    let all_builds = published.all_builds();

    // The two halves of ONE response, held to each other: a version's Bill Of Materials is
    // built on one vSphere release, so the builds it can be installed from are the builds of
    // its default's release line — and every instance type the version lists must be offered
    // all of them, or the catalogue would publish hardware a host of that version cannot be
    // installed on. One row per (version, instance type) pair the response states.
    for (vcf_version, default, instance_types) in &published.versions {
        let line = release_line(default);
        let installable: Vec<&str> = all_builds
            .iter()
            .copied()
            .filter(|build| release_line(build) == line)
            .collect();
        assert!(
            !installable.is_empty(),
            "case {vcf_version:?}: the default build {default:?} names the release line \
             {line:?}, which the catalogue must offer builds of, got {all_builds:?}"
        );
        assert!(
            !instance_types.is_empty(),
            "case {vcf_version:?}: a provided VCF version is offered on at least one instance \
             type, got {instance_types:?}"
        );
        for instance_type in instance_types {
            let offered = published.offered(instance_type);
            assert!(
                !offered.is_empty(),
                "case {vcf_version:?} on {instance_type:?}: an instance type a version lists \
                 must be published with the builds offered on it, got {:?}",
                published.hardware
            );
            for build in installable.iter().copied() {
                assert!(
                    offered.iter().any(|candidate| candidate == build),
                    "case {vcf_version:?} on {instance_type:?}: every build of this version's \
                     release line {line:?} must be offered on hardware it lists, expected \
                     {build:?} within {offered:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_host_is_installed_from_a_build_its_hardware_and_its_version_both_offer() {
    let router = emulator();
    let published = published(&router).await;
    let all_builds = published.all_builds();

    // One row per instance type the catalogue publishes, each at a VCF version that lists it:
    // the newest build that version's release line carries is installed on that hardware, and
    // a published build the pair does NOT offer names no build Amazon EVS can install for it
    // and is refused, naming `esxVersion`. The hardware with fewer release lines is a row
    // exactly like the hardware with more, which is what makes the per-type list apply rather
    // than merely publish.
    for (index, (instance_type, offered)) in published.hardware.iter().enumerate() {
        let Some((vcf_version, default, _)) = published
            .versions
            .iter()
            .find(|(_, _, listed)| listed.iter().any(|name| name == instance_type))
        else {
            panic!(
                "case {instance_type:?}: a published instance type is provided for some VCF \
                 version, got {:?}",
                published.versions
            );
        };
        let line = release_line(default);
        let installable: Vec<&str> = offered
            .iter()
            .map(String::as_str)
            .filter(|build| release_line(build) == line)
            .collect();
        let newest = installable.last().copied().unwrap_or_else(|| {
            panic!(
                "case {instance_type:?}: hardware a version lists is offered that version's \
                 builds, got {offered:?} for {vcf_version}"
            )
        });
        let environment = deployed_environment(
            &router,
            instance_type,
            vcf_version,
            &format!("hardware-builds-{index}"),
        )
        .await;

        let case = format!("{vcf_version} on {instance_type} with the build {newest}");
        let host_name = format!("esx-{}-{index}", slug(instance_type));
        let request = json!({
            "environmentId": environment,
            "esxVersion": newest,
            "host": {
                "hostName": host_name,
                "keyName": HOST_KEY_PAIR_NAME,
                "instanceType": instance_type,
            },
        });
        let (status, body) = call(&router, "CreateEnvironmentHost", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a build the catalogue offers on this hardware for this version \
             must be accepted, got {status} ({}) {body}",
            error_type(&body)
        );
        let stored = stored_esx_version(&router, &environment, &host_name);
        assert_eq!(
            stored.as_deref(),
            Some(newest),
            "case {case:?}: the host must run the build it named, got {stored:?}"
        );

        // And a published build this pair does not offer: either a build of another release
        // line, or one this hardware is not offered at all. A catalogue offering every build
        // of every line on every type leaves nothing to refuse, which this half of the rule
        // says nothing about.
        let Some(unavailable) = all_builds
            .iter()
            .copied()
            .find(|build| !installable.contains(build))
        else {
            continue;
        };
        let case = format!("{vcf_version} on {instance_type} with the build {unavailable}");
        let request = json!({
            "environmentId": environment,
            "esxVersion": unavailable,
            "host": {
                "hostName": format!("esx-refused-{index}"),
                "keyName": HOST_KEY_PAIR_NAME,
                "instanceType": instance_type,
            },
        });
        let (status, body) = call(&router, "CreateEnvironmentHost", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a build the catalogue does not offer for this pair names none \
             Amazon EVS can install, got {status} ({}) {body}",
            error_type(&body)
        );
        assert_eq!(
            error_type(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
        let members = named_members(&body);
        assert!(
            members.iter().any(|member| member == "esxVersion"),
            "case {case:?}: the refusal must name esxVersion, got {members:?} in {body}"
        );
    }
}
