// SPDX-License-Identifier: CC0-1.0

//! The SERVICE CATALOGUE Amazon EVS publishes: which VCF versions it provides, which ESXi
//! builds it offers, and which EC2 instance types it offers them on.
//!
//! One concern, in one module, because it is read in two directions at once: `GetVersions`
//! PUBLISHES it ([`provided_vcf_versions`], [`instance_type_esx_versions`]) and the create
//! paths APPLY it ([`unprovided_instance_type_failure`],
//! [`unavailable_esx_version_failure`]), so the discovery call and the requests it
//! describes cannot disagree about what the service provides.
//!
//! The entries are catalogue DATA: Broadcom publishes a build per release and Amazon EVS
//! adds hardware over time, so which builds, versions and instance types are listed moves
//! while the FORM of an entry — and every projection in this module — does not.

use super::*;

/// The `VcfVersionInfo$status` values, from that member's own documentation
/// (`smithy_query(query="shape", shape="VcfVersionInfo")`): "The status for this VCF
/// version. Valid values are: `AVAILABLE` - This VCF version is available to you.
/// `RESTRICTED` - This VCF version has limited availability."
pub const VERSION_STATUS_AVAILABLE: &str = "AVAILABLE";
/// See [`VERSION_STATUS_AVAILABLE`]. Reported for a version whose availability is
/// LIMITED, which version that is being a fact of the service catalogue Amazon EVS
/// publishes per version rather than of the caller: every entry of
/// [`PROVIDED_VCF_VERSIONS`] carries its own status, so both documented values are
/// reportable and neither is substituted for the other.
pub const VERSION_STATUS_RESTRICTED: &str = "RESTRICTED";

/// The one `VcfVersion` value whose VCF the CALLER installs: "`SELF_DEPLOYED`:
/// You install VCF yourself" (`smithy_query(query="doc", shape="CreateEnvironmentRequest",
/// member="vcfVersion")`).
///
/// It decides the deployment MODE only ([`installs_vcf`]): Amazon EVS still provides the
/// ESX hosts such an environment is built from, so the catalogue reports it with a status,
/// a default ESX build and instance types exactly as it reports every other modelled
/// version ([`PROVIDED_VCF_VERSIONS`]).
pub const VCF_VERSION_SELF_DEPLOYED: &str = "SELF_DEPLOYED";

/// Whether Amazon EVS INSTALLS VCF for `vcf_version`: every `VcfVersion` but
/// [`VCF_VERSION_SELF_DEPLOYED`] — "When you specify any other VCF version, Amazon EVS
/// installs and configures VCF for you" (`CreateEnvironment` doc).
///
/// The one place this service decides the deployment MODE, so the request members that
/// mode does not support ([`StoredEnvironment::installs_vcf`]) and the installation
/// steps it does not perform are judged by one rule.
pub fn installs_vcf(vcf_version: &str) -> bool {
    vcf_version != VCF_VERSION_SELF_DEPLOYED
}

/// One ESXi BUILD Amazon EVS offers, as its version catalogue states it.
///
/// An ESX version Amazon EVS reports is a build identifier —
/// `ESXi-<vSphere release>-<build number>` — and not a bare vSphere version number: a
/// build is what Broadcom pins in a Bill Of Materials and what a host is installed from,
/// so it is what `VcfVersionInfo$defaultEsxVersion` ("The default ESX version for this VCF
/// version. It is based on Broadcom's Bill Of Materials (BOM)") and
/// `InstanceTypeEsxVersionsInfo$esxVersions` ("The list of ESX versions offered for this
/// instance type") carry. Both are `EsxVersion`, a string of at most 128 characters
/// (`smithy_query(query="shape", shape="EsxVersion")`), which every identifier below is
/// inside.
#[derive(Debug, Clone, Copy)]
pub struct EsxBuild {
    /// The build identifier itself: the value the catalogue reports for this build.
    pub esx_version: &'static str,
    /// The RELEASE LINE this build belongs to — the prefix every build identifier of that
    /// line carries. A VCF version's Bill Of Materials is built on ONE vSphere release, so
    /// the line is what decides which builds a host of a given VCF version can be
    /// installed from ([`available_esx_versions`]): a version is offered the builds of the
    /// line its catalogue entry names ([`ProvidedVcfVersion::esx_line`]) and no others.
    ///
    /// It is also what decides which builds are offered ON a given EC2 instance type
    /// ([`ProvidedInstanceType::esx_lines`]): hardware is qualified for a vSphere release
    /// as a whole, so a type is offered the builds of the lines its own catalogue entry
    /// names.
    pub line: &'static str,
}

/// The ESXi 8.0 Update 3 release line, the vSphere release the VCF 5.2 Bill Of Materials
/// is built on: every build identifier of that line opens with this prefix.
pub(super) const ESX_LINE_8_0_U3: &str = "ESXi-8.0U3";

/// The ESXi 9 release line, the vSphere release the VCF 9 Bill Of Materials is built on.
pub(super) const ESX_LINE_9: &str = "ESXi-9.";

/// The ESXi builds Amazon EVS offers, in the order its catalogue states them.
///
/// Service-catalogue data: Broadcom publishes a build per release and Amazon EVS adds it
/// to this list, so the entries change over time while their FORM does not. A build is
/// offered on the EC2 instance types whose own catalogue entry names its release line (see
/// [`instance_type_esx_versions`]), and a `VcfVersion` is offered the builds of the
/// release line its own catalogue entry names ([`available_esx_versions`]), one of which
/// its Bill Of Materials makes the default ([`default_esx_version`]).
pub const OFFERED_ESX_BUILDS: &[EsxBuild] = &[
    EsxBuild {
        esx_version: "ESXi-8.0U3b-24280767",
        line: ESX_LINE_8_0_U3,
    },
    EsxBuild {
        esx_version: "ESXi-8.0U3g-24859861",
        line: ESX_LINE_8_0_U3,
    },
    EsxBuild {
        esx_version: "ESXi-9.0.2.0.25148076",
        line: ESX_LINE_9,
    },
    EsxBuild {
        esx_version: "ESXi-9.0.2.0100.25595025",
        line: ESX_LINE_9,
    },
    EsxBuild {
        esx_version: "ESXi-9.1.0.0100.25433460",
        line: ESX_LINE_9,
    },
    EsxBuild {
        esx_version: "ESXi-9.1.0.0200.25557999",
        line: ESX_LINE_9,
    },
    EsxBuild {
        esx_version: "ESXi-9.1.1.0.25714478",
        line: ESX_LINE_9,
    },
    EsxBuild {
        esx_version: "ESXi-8.0U3i-25205845",
        line: ESX_LINE_8_0_U3,
    },
    EsxBuild {
        esx_version: "ESXi-8.0U3j-25429389",
        line: ESX_LINE_8_0_U3,
    },
    EsxBuild {
        esx_version: "ESXi-8.0U3k-25595708",
        line: ESX_LINE_8_0_U3,
    },
];

/// One VCF version Amazon EVS PROVIDES, as its version catalogue states it: everything
/// `GetVersions` reports about that version, plus the ESX release line the rest of the
/// service judges a host of it against.
///
/// One entry per `VcfVersion` the model declares, so no member of `VcfVersionInfo` is a
/// constant substituted for every version: the status, the default build and the instance
/// types are each a per-version fact of the catalogue.
#[derive(Debug, Clone, Copy)]
pub struct ProvidedVcfVersion {
    /// The `VcfVersion` value this entry describes.
    pub vcf_version: &'static str,
    /// This version's availability, one of [`VERSION_STATUS_AVAILABLE`] and
    /// [`VERSION_STATUS_RESTRICTED`] — "`AVAILABLE` - This VCF version is available to
    /// you. `RESTRICTED` - This VCF version has limited availability"
    /// (`VcfVersionInfo$status`).
    pub status: &'static str,
    /// The release line of [`OFFERED_ESX_BUILDS`] this version's Bill Of Materials is
    /// built on ([`EsxBuild::line`]): the builds a host of this version can be installed
    /// from, [`Self::default_esx_version`] among them.
    pub esx_line: &'static str,
    /// The build this version's Bill Of Materials names as its DEFAULT — "The default ESX
    /// version for this VCF version. It is based on Broadcom's Bill Of Materials (BOM)"
    /// (`VcfVersionInfo$defaultEsxVersion`). An entry of [`OFFERED_ESX_BUILDS`] on
    /// [`Self::esx_line`], so a version's default is always a build this service offers
    /// for it and the two halves of one `GetVersions` response cannot disagree.
    pub default_esx_version: &'static str,
    /// The EC2 instance types Amazon EVS offers this version on — "EC2 instance types
    /// provided by Amazon EVS for this VCF version for creating environments"
    /// (`VcfVersionInfo$instanceTypes`), stated PER version: a version is offered a subset
    /// of the hardware Amazon EVS provides ([`PROVIDED_INSTANCE_TYPES`]) — every type whose
    /// hardware is qualified for its release line, narrowed further for a version of
    /// limited availability. Published AND applied: a host is built on
    /// one of the types its environment's version names here
    /// ([`unprovided_instance_type_failure`]), so the discovery call does not report a
    /// restriction the create paths let through.
    pub instance_types: &'static [&'static str],
}

/// One EC2 instance type Amazon EVS PROVIDES, as its version catalogue states it: the
/// hardware itself and the ESX release lines Amazon EVS offers builds of ON it.
#[derive(Debug, Clone, Copy)]
pub struct ProvidedInstanceType {
    /// The `InstanceType` value this entry describes.
    pub instance_type: &'static str,
    /// The release lines of [`OFFERED_ESX_BUILDS`] ([`EsxBuild::line`]) Amazon EVS offers
    /// builds of on this hardware: "The list of ESX versions offered for this instance
    /// type" (`InstanceTypeEsxVersionsInfo$esxVersions`) is per TYPE, so hardware
    /// qualified for one vSphere release only is offered that line's builds and not the
    /// builds of a line it was never qualified for.
    pub esx_lines: &'static [&'static str],
}

/// The EC2 instance types Amazon EVS PROVIDES, in the order its version catalogue states
/// them.
///
/// Service-catalogue data, like [`OFFERED_ESX_BUILDS`]: which hardware Amazon EVS offers is
/// a fact it publishes per instance type, so this list moves as it adds hardware while its
/// FORM does not. It is NOT the `InstanceType` enum: that enum is every value the API can
/// SPELL — a value a request may carry and a response may name — while this is the hardware
/// the service offers environments on, which is what `GetVersions` reports
/// ([`instance_type_esx_versions`]) and what the create paths hold a host to
/// ([`unprovided_instance_type_failure`]). Every entry is a modelled `InstanceType`
/// ([`crate::ops::types::INSTANCE_TYPE_VALUES`]), because a type the API cannot spell
/// cannot be asked for.
///
/// Each entry carries the release lines offered ON that hardware, because newer hardware
/// is qualified for the newer vSphere release only: the builds of an older line were never
/// published for it, so the catalogue does not offer them there.
pub const PROVIDED_INSTANCE_TYPES: &[ProvidedInstanceType] = &[
    ProvidedInstanceType {
        instance_type: "i4i.metal",
        esx_lines: &[ESX_LINE_8_0_U3, ESX_LINE_9],
    },
    ProvidedInstanceType {
        instance_type: "i7i.metal-24xl",
        esx_lines: &[ESX_LINE_8_0_U3, ESX_LINE_9],
    },
    ProvidedInstanceType {
        instance_type: "i7i.metal-48xl",
        esx_lines: &[ESX_LINE_8_0_U3, ESX_LINE_9],
    },
    ProvidedInstanceType {
        instance_type: "r7i.metal-24xl",
        esx_lines: &[ESX_LINE_9],
    },
    ProvidedInstanceType {
        instance_type: "r7i.metal-48xl",
        esx_lines: &[ESX_LINE_9],
    },
    ProvidedInstanceType {
        instance_type: "i7ie.metal-24xl",
        esx_lines: &[ESX_LINE_9],
    },
];

/// The catalogue entry for `instance_type`, or `None` for a string that names no EC2
/// instance type Amazon EVS provides.
pub fn provided_instance_type(instance_type: &str) -> Option<&'static ProvidedInstanceType> {
    PROVIDED_INSTANCE_TYPES
        .iter()
        .find(|provided| provided.instance_type == instance_type)
}

/// The ESX builds Amazon EVS offers ON `instance_type`, in catalogue order — "The list of
/// ESX versions offered for this instance type".
///
/// A build is offered on hardware whose own catalogue entry names that build's release line
/// ([`ProvidedInstanceType::esx_lines`]), the rule [`available_esx_versions`] states for the
/// per-VERSION half of the same catalogue. EMPTY for a string the catalogue holds no entry
/// for, which is no evidence about any particular build rather than evidence against all of
/// them.
pub fn offered_esx_versions(instance_type: &str) -> Vec<&'static str> {
    let Some(provided) = provided_instance_type(instance_type) else {
        return Vec::new();
    };
    OFFERED_ESX_BUILDS
        .iter()
        .filter(|build| provided.esx_lines.contains(&build.line))
        .map(|build| build.esx_version)
        .collect()
}

/// The VCF versions Amazon EVS provides, in the order its catalogue states them (the
/// order the `VcfVersion` enum declares them).
///
/// Service-catalogue data, like [`OFFERED_ESX_BUILDS`]: which version is `RESTRICTED`,
/// which build its Bill Of Materials defaults to and which hardware it is offered on all
/// move as Amazon EVS publishes new builds, while the FORM of an entry does not. One entry
/// per `VcfVersion` the model declares (`smithy_query(query="shape", shape="VcfVersion")`
/// reports `VCF-5.2.1`, `VCF-5.2.2` and `SELF_DEPLOYED`), because `GetVersions` is the
/// discovery call that tells a caller what it may pass to `CreateEnvironment` and this
/// service accepts every declared version there.
pub const PROVIDED_VCF_VERSIONS: &[ProvidedVcfVersion] = &[
    ProvidedVcfVersion {
        vcf_version: "VCF-5.2.1",
        status: VERSION_STATUS_RESTRICTED,
        esx_line: ESX_LINE_8_0_U3,
        default_esx_version: "ESXi-8.0U3b-24280767",
        instance_types: &["i4i.metal", "i7i.metal-24xl"],
    },
    ProvidedVcfVersion {
        vcf_version: "VCF-5.2.2",
        status: VERSION_STATUS_AVAILABLE,
        esx_line: ESX_LINE_8_0_U3,
        default_esx_version: "ESXi-8.0U3g-24859861",
        instance_types: &["i4i.metal", "i7i.metal-24xl", "i7i.metal-48xl"],
    },
    ProvidedVcfVersion {
        vcf_version: VCF_VERSION_SELF_DEPLOYED,
        status: VERSION_STATUS_AVAILABLE,
        esx_line: ESX_LINE_9,
        default_esx_version: "ESXi-9.0.2.0.25148076",
        instance_types: &[
            "i4i.metal",
            "i7i.metal-24xl",
            "i7i.metal-48xl",
            "r7i.metal-24xl",
            "r7i.metal-48xl",
            "i7ie.metal-24xl",
        ],
    },
];

/// The catalogue entry for `vcf_version`, or `None` for a string that names no
/// `VcfVersion` this service provides.
pub fn provided_vcf_version(vcf_version: &str) -> Option<&'static ProvidedVcfVersion> {
    PROVIDED_VCF_VERSIONS
        .iter()
        .find(|provided| provided.vcf_version == vcf_version)
}

/// The ESX build `vcf_version`'s Bill Of Materials names as its default, or `None` for a
/// string no entry of [`PROVIDED_VCF_VERSIONS`] names — a version Amazon EVS provides
/// nothing for, which the catalogue then reports nothing about.
pub fn default_esx_version(vcf_version: &str) -> Option<&'static str> {
    provided_vcf_version(vcf_version).map(|provided| provided.default_esx_version)
}

/// The ESX versions Amazon EVS offers for `vcf_version` — the versions a caller finds
/// with `GetVersions`: "To find the available ESX versions for a particular VCF version,
/// use the GetVersions action" (`CreateEnvironmentHost` doc).
///
/// Taken from the catalogue `GetVersions` itself reports, so the two cannot disagree about
/// which versions exist: a VCF version is offered every build of the release line its own
/// catalogue entry names ([`ProvidedVcfVersion::esx_line`]), among them the one its Bill Of
/// Materials defaults to ([`default_esx_version`]). The line alone decides it,
/// independently of which build is the default, so adding a `VcfVersion` of a line the
/// build catalogue already carries offers that line's builds at once. EMPTY for a string
/// the catalogue holds no entry for, which is no evidence about any particular version
/// rather than evidence against all of them.
pub fn available_esx_versions(vcf_version: &str) -> Vec<&'static str> {
    let Some(provided) = provided_vcf_version(vcf_version) else {
        return Vec::new();
    };
    OFFERED_ESX_BUILDS
        .iter()
        .filter(|build| build.line == provided.esx_line)
        .map(|build| build.esx_version)
        .collect()
}

/// The `fieldList` entry for an `esxVersion` that is not one of the versions
/// [`available_esx_versions`] offers for the environment's VCF version.
///
/// The sentence is built from the request and the catalogue: the version that was asked
/// for, the VCF version it was asked for, and the versions that ARE available for it — so
/// a caller can correct the request without a second call.
pub fn unavailable_esx_version_failure(
    esx_version: &str,
    vcf_version: &str,
    available: &[&str],
) -> crate::ops::types::ValidationExceptionField {
    field_failure_stated(
        "esxVersion",
        format!(
            "esxVersion {esx_version} is not an ESX version Amazon EVS provides for VCF \
             version {vcf_version}. The available ESX versions for it are {available}.",
            available = available.join(", ")
        ),
    )
}

/// The EC2 instance types Amazon EVS provides `vcf_version` on — the hardware a caller
/// finds with `GetVersions`: "EC2 instance types provided by Amazon EVS for this VCF
/// version for creating environments" (`VcfVersionInfo$instanceTypes`).
///
/// Read from the catalogue `GetVersions` itself reports, so the discovery call and the
/// create paths cannot disagree about which hardware a version runs on: a version is
/// provided on the instance types its own catalogue entry names
/// ([`ProvidedVcfVersion::instance_types`]) and no others. EMPTY for a string the catalogue
/// holds no entry for, which is no evidence about any particular instance type rather than
/// evidence against all of them — the rule [`available_esx_versions`] states for the
/// sibling per-version restriction of the same entry.
pub fn provided_instance_types(vcf_version: &str) -> &'static [&'static str] {
    match provided_vcf_version(vcf_version) {
        Some(provided) => provided.instance_types,
        None => &[],
    }
}

/// The failure of the precondition that a host is built on EC2 hardware Amazon EVS
/// provides for its environment's VCF version, or `None` for a host that is: the
/// `instanceType` a request names is one of [`provided_instance_types`], because that list
/// is "EC2 instance types provided by Amazon EVS for this VCF version for creating
/// environments" (`VcfVersionInfo$instanceTypes`) and a type outside it names hardware
/// Amazon EVS does not offer that version on.
///
/// The per-version restriction is the CATALOGUE's, not one operation's, so every operation
/// that takes a `HostInfoForCreate` applies it through this one helper —
/// `CreateEnvironment` (per `hosts` entry) and `CreateEnvironmentHost` (for its single
/// `host`) — exactly as [`placement_conflict_failure`] carries the shape's own rule and
/// [`unavailable_esx_version_failure`] the sibling restriction of the same catalogue entry.
/// A VCF version the catalogue states no instance types for leaves nothing to judge a
/// requested type against, so nothing is refused for it.
///
/// The sentence is built from the request and the catalogue: the member, the type that was
/// asked for, the VCF version it was asked for and the types that ARE provided for it, so a
/// caller can correct the request without a second call.
pub fn unprovided_instance_type_failure(
    member: &str,
    instance_type: &str,
    vcf_version: &str,
) -> Option<crate::ops::types::ValidationExceptionField> {
    let provided = provided_instance_types(vcf_version);
    if provided.is_empty() || provided.contains(&instance_type) {
        return None;
    }
    Some(field_failure_stated(
        member,
        format!(
            "{member} {instance_type} is not an EC2 instance type Amazon EVS provides for \
             VCF version {vcf_version}. The provided EC2 instance types for it are \
             {provided}.",
            provided = provided.join(", ")
        ),
    ))
}

/// Every VCF version Amazon EVS PROVIDES, with the status, default ESX version and EC2
/// instance types of each — what `GetVersions` reports as `vcfVersions`.
///
/// A projection of [`PROVIDED_VCF_VERSIONS`] in catalogue order and nothing else: every
/// member of a reported entry is read from that version's own entry, so a version whose
/// availability is limited reports [`VERSION_STATUS_RESTRICTED`] where an unrestricted one
/// reports [`VERSION_STATUS_AVAILABLE`], and a version offered on a subset of the modelled
/// instance types reports that subset. One entry per `VcfVersion` the model declares,
/// because `GetVersions` is the discovery call for what `CreateEnvironment` takes and this
/// service accepts every declared version there.
pub fn provided_vcf_versions() -> Vec<VcfVersionInfo> {
    PROVIDED_VCF_VERSIONS
        .iter()
        .map(|provided| VcfVersionInfo {
            vcf_version: provided.vcf_version.to_string(),
            status: provided.status.to_string(),
            default_esx_version: provided.default_esx_version.to_string(),
            instance_types: provided
                .instance_types
                .iter()
                .map(|instance_type| (*instance_type).to_string())
                .collect(),
        })
        .collect()
}

/// The ESX versions offered for each EC2 instance type — what `GetVersions` reports as
/// `instanceTypeEsxVersions`.
///
/// One entry per EC2 instance type Amazon EVS PROVIDES ([`PROVIDED_INSTANCE_TYPES`]) rather
/// than one per `InstanceType` the model declares: "Information about ESX versions offered
/// for each EC2 instance type" states the hardware the service offers, and a type it offers
/// no environment on is hardware it does not provide, so reporting one would offer ESX
/// builds on hardware no version can be created on. Each entry carries the builds offered
/// ON that hardware ([`offered_esx_versions`]) in catalogue order, which is per TYPE: "The
/// list of ESX versions offered for this instance type" is what Amazon EVS can install on
/// that hardware, and hardware qualified for one vSphere release only is offered that
/// line's builds alone, so a single list repeated for every type would offer a build on
/// hardware it was never published for.
///
/// Consistent with [`provided_vcf_versions`] BY CONSTRUCTION: a version's default is an
/// entry of that same build catalogue on the release line the version's own entry names
/// ([`ProvidedVcfVersion::esx_line`]), and every type a version lists is hardware offered
/// that line's builds, so every provided VCF version's `defaultEsxVersion` appears among
/// the `esxVersions` of every instance type it lists and the two halves of one response
/// cannot disagree. Both halves are applied, not merely published: a host's ESX version and
/// its instance type are each judged against the entry of [`PROVIDED_VCF_VERSIONS`] its
/// environment's version owns ([`unavailable_esx_version_failure`],
/// [`unprovided_instance_type_failure`]).
pub fn instance_type_esx_versions() -> Vec<InstanceTypeEsxVersionsInfo> {
    PROVIDED_INSTANCE_TYPES
        .iter()
        .map(|provided| InstanceTypeEsxVersionsInfo {
            instance_type: provided.instance_type.to_string(),
            esx_versions: offered_esx_versions(provided.instance_type)
                .into_iter()
                .map(str::to_string)
                .collect(),
        })
        .collect()
}
