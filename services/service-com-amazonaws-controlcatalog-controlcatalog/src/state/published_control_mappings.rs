// SPDX-License-Identifier: CC0-1.0

//! The control mappings the Control Catalog publishes, as data: one entry per control,
//! carrying that control's published mapping rows in the order the catalog publishes
//! them.
//!
//! ## Why a control's mapping set is content rather than a derivation
//!
//! `ListControlMappings` "[r]eturns a paginated list of control mappings from the Control
//! Catalog", each row carrying the control's ARN, a `MappingType` and the matching
//! `Mapping` union member
//! (`smithy_query(query="operation", operation="ListControlMappings",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! Which rows a control has — which compliance-framework requirement, under which
//! framework designator, and which common control — is a fact the catalog PUBLISHES about
//! that control, exactly as its name and its description are: it is not a function of the
//! control's row, of the objective the control implements or of anything in the request,
//! and the catalog is account- and Region-independent, so one control ARN carries one
//! mapping set for every caller and on every run. So a control whose published rows this
//! crate records is served from them, in the order they are published, rather than from
//! the cross-walk of the objective it implements.
//!
//! A control this table does not name keeps that cross-walk
//! (`super::published_controls::framework_mappings`, plus the common control its row says
//! it implements), which is all a control whose published mapping set is not recorded here
//! can be served under. The relations between two published controls are recorded with the
//! pair they hold between (`super::published_controls::RELATED_CONTROLS`) rather than per
//! control, because a relation is reported from both sides; a control's RELATED_CONTROL
//! rows therefore come from there whether or not this table names it.
//!
//! ## Where the values come from
//!
//! Source: the Control Catalog's own published control-mapping table — the rows
//! `ListControlMappings` returns for the control. A FRAMEWORK row names a published
//! framework by the designator the catalog publishes it under, paired with that
//! framework's own identifier for the requirement (the designators are the ones
//! `super::published_controls` declares); a COMMON_CONTROL row names the common control
//! the control implements, written here as that entry's slug in
//! `super::published_ontology` so the row is served under the ARN the catalog serves that
//! entry under and resolves through `ListCommonControls`.
//!
//! An entry carries the published rows this crate HOLDS for its control, which for a
//! control the catalog publishes many rows for is part of that control's published set:
//! a row this crate does not hold is left out rather than minted, because a
//! framework/item pair the catalog never published for a control is invented evidence in
//! a compliance report. For the same reason a row naming a common control or a control
//! this catalog does not publish is left out: the mapping set stays referentially closed,
//! so every row resolves through the operation that owns what it names. A COMMON_CONTROL
//! row therefore names its target by the identifier the catalog PUBLISHES for it
//! ([`every_recorded_common_control_row_names_a_published_entry`]) — a row served under an
//! identifier derived here would join to nothing in the taxonomy a client reads through
//! `ListCommonControls` — so a control whose published COMMON_CONTROL row names a common
//! control this crate holds no published identifier for carries no COMMON_CONTROL row at
//! all, rather than one naming a different common control.
//!
//! Each row below is one the catalog's own answer for that control carries. Where that
//! answer also fixes the row's PLACE in the set, the row is recorded in that place, so a
//! client reading the set in order reads it in the order the catalog publishes it. A row
//! whose place this crate does not hold takes the first place the publication leaves
//! free, and a place held by a published row this crate cannot name — one naming a common
//! control or a control the catalog does not publish — counts as free, because nothing
//! can be served there: so the rows after such a place close up, and the set is the
//! published sequence with the rows this crate cannot serve removed rather than a
//! resequencing of it.

use super::published_controls::{
    FrameworkItem, ACSC_ESSENTIAL_EIGHT_NOV_2022, ACSC_ISM_02_MAR_2023, AWS_WAF_V10,
    CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, CIS_AWS_BENCHMARK_V1_2, CIS_CONTROLS_V7_1,
    CIS_CONTROLS_V8_0, CMMC_LEVEL_2, CRI_PROFILE_V2_2, FEDRAMP_R4, FEDRAMP_R5,
    ISO_IEC_27001_2013_ANNEX_A, ISO_IEC_27001_2022_ANNEX_A, NIST_CSF_V1_1, NIST_SP_800_53_R5,
    NIST_SP_800_171_R2, PCI_DSS_V3_2_1, PCI_DSS_V4_0, SSAE_18_SOC_2_OCT_2023,
};

/// One row of a control's published mapping set.
///
/// The variant names the `Mapping` union member the row carries, which is also what names
/// its `MappingType` (see [`super::MappingDetails::mapping_type`]), so a recorded row
/// cannot be published under a type its details do not match.
#[derive(Debug)]
pub(super) enum PublishedMapping {
    /// A published compliance-framework requirement the control satisfies:
    /// `(the framework's designator, that framework's own identifier for it)`.
    Framework(FrameworkItem),
    /// A common control the control implements, by its slug in
    /// [`super::published_ontology`].
    CommonControl(&'static str),
}

/// One control's published mapping set: the `slug` of its row in
/// [`super::published_controls`], and its rows in the order the catalog publishes them.
#[derive(Debug)]
pub(super) struct PublishedMappingSet {
    pub(super) slug: &'static str,
    pub(super) mappings: &'static [PublishedMapping],
}

/// The published mapping set of every control this crate records one for.
///
/// A `[n]` in a row's comment is the place the publication gives that row in the
/// control's set; a row with no such mark is one of the set whose place this crate does
/// not hold, and it takes the first place the publication leaves free (see the module
/// header).
pub(super) const PUBLISHED_CONTROL_MAPPINGS: &[PublishedMappingSet] = &[
    // The control over advanced security on an Amazon Cognito user pool: the catalog
    // publishes it against the authentication-strength requirements of the frameworks it
    // cross-walks into, at each edition it publishes those frameworks at — the two
    // FedRAMP baselines, the two PCI DSS editions, the 2013 Annex A numbering of
    // ISO/IEC 27001 and the dated CCCS cloud-control profile.
    PublishedMappingSet {
        slug: "cognito-user-pool-advanced-security-enabled",
        mappings: &[
            // [0] "Access permissions and authorizations are managed".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.AC-4")),
            // [1] "Rely on a centralized identity provider".
            PublishedMapping::Framework((AWS_WAF_V10, "SEC08-BP04")),
            // [2] "Require multi-factor authentication".
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "16.3")),
            // [3] "Strong authentication for users and administrators is established and
            // managed".
            PublishedMapping::Framework((PCI_DSS_V4_0, "8.2.1")),
            // [4] The same requirement at the edition before it, which numbered it 8.6.
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "8.6")),
            // [5], [6] "Session termination", in the revision-4 baseline and in the
            // dated CCCS profile — two publications composed of the same control
            // catalogue, each naming the control by its own identifier for it.
            PublishedMapping::Framework((FEDRAMP_R4, "AC-12")),
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "AC-12")),
            // "Access enforcement", in the revision-4 baseline.
            PublishedMapping::Framework((FEDRAMP_R4, "AC-3")),
            // [8] "Information access restriction", in the 2013 Annex A numbering.
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.9.4.1")),
            // [9] "Limit system access to the types of transactions and functions
            // authorized users are permitted to execute".
            PublishedMapping::Framework((NIST_SP_800_171_R2, "3.1.2")),
            // [10] "Protect information through access control lists".
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "14.6")),
            // [11] "Access enforcement", in the dated CCCS profile.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "AC-3")),
            // [12] "Multi-factor authentication is implemented".
            PublishedMapping::Framework((PCI_DSS_V4_0, "8.3.3")),
            // [13] "Session termination", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "AC-12")),
            // The place after it is a RELATED_CONTROL row naming a control this catalog
            // does not publish, so nothing can be served there and the rows below close
            // up (see the module header).
            //
            // The rows the publication gives the places after that one: the two
            // identifiers the control catalogue the baselines above are composed of gives
            // the access-enforcement and session-termination controls, the 2013 Annex A
            // control over access provisioning, and the identifier each of the two PCI DSS
            // editions gives the authentication requirement it states.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "AC-3")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "AC-12")),
            PublishedMapping::Framework((ISO_IEC_27001_2013_ANNEX_A, "A.9.2.3")),
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "8.2")),
            PublishedMapping::Framework((PCI_DSS_V4_0, "8.2.5")),
            // The common control this control is published against: advanced security on
            // a user pool IS the authentication-risk evaluation that common control
            // states, and the catalog serves it under the identifier it publishes for it.
            PublishedMapping::CommonControl("risk-based-authentication"),
        ],
    },
    // The Security Hub-implemented control over public access to a Redshift Serverless
    // workgroup: the catalog publishes it against the network-boundary and data-protection
    // requirements. The COMMON_CONTROL row its publication carries names a common control
    // this catalog publishes no identifier for, so the set carries none.
    PublishedMappingSet {
        slug: "securityhub-redshift-serverless-3",
        mappings: &[
            // [0] "Network segmentation is implemented".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-01.03")),
            // [1] "Access to assets is authorized".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.AA-03.02")),
            // [2] "Security of network services".
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.22")),
            // [3] "Boundary protection".
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SC-7")),
            // "Configure data access control lists".
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "3.3")),
            // [5] of the publication is a COMMON_CONTROL row naming a common control this
            // catalog publishes no identifier for, so nothing can be served in that place
            // either, and the rows below it close up.
            //
            // [6], [7] "Data at rest is protected" and "Data is protected in transit".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.DS-01.02")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.DS-01.01")),
            // [8] "Boundary protection | access points", a control enhancement of the
            // boundary-protection control, numbered as the publication numbers its
            // enhancements.
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SC-7(3)")),
            // [9] "Control traffic at all network layers".
            PublishedMapping::Framework((AWS_WAF_V10, "SEC05-BP02")),
            // [10] "Control the flow of CUI in accordance with approved authorizations".
            PublishedMapping::Framework((CMMC_LEVEL_2, "AC.L2-3.1.3")),
            // [11] "Network segmentation", in the dated ISM profile.
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1182")),
            // The place after it is a RELATED_CONTROL row naming a control this catalog
            // does not publish, so the rows below it close up.
            //
            // The boundary-protection enhancement in the dated CCCS profile and in the
            // revision-5 baseline — each publication writes an enhancement number the way
            // it writes its own, so the item is that publication's spelling of it — the
            // ISM control over network access, the CRI Profile's statement on authorized
            // access, and the Essential Eight requirement at the maturity level that model
            // states it at.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SC-7(3)")),
            PublishedMapping::Framework((ACSC_ISM_02_MAR_2023, "ISM-1181")),
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.AA-01.02")),
            PublishedMapping::Framework((FEDRAMP_R5, "SC-7 (3)")),
            PublishedMapping::Framework((ACSC_ESSENTIAL_EIGHT_NOV_2022, "ACSC-EE-ML3-5.4")),
        ],
    },
    // The control over detailed monitoring of an EC2 instance: the catalog publishes it
    // against the monitoring and event-detection requirements. Its published set also
    // carries a COMMON_CONTROL row ([1]) naming a common control, and a RELATED_CONTROL
    // row ([3]) naming a control, that this catalog does not publish; both are left out
    // rather than pointed at nothing, and this control's set therefore carries no
    // COMMON_CONTROL row at all — the one the catalog publishes for it names that
    // unrecorded common control, and no other common control is published for it. The
    // rows whose place this crate does not hold take those two places, so the set runs
    // one place short of the publication once they are used up.
    PublishedMappingSet {
        slug: "ec2-instance-detailed-monitoring-enabled",
        mappings: &[
            // [0] "Networks and network services are monitored".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.IR-04.01")),
            // "Monitoring activities".
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.9")),
            // [2] "Audit logs are reviewed".
            PublishedMapping::Framework((PCI_DSS_V4_0, "10.4.2")),
            // "Computing resources are monitored".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.PS-04.02")),
            // "Adverse events are analysed".
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "DE.AE-03.01")),
            // "Logging".
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.15")),
            // [8] "Monitoring activities", the clause after it.
            PublishedMapping::Framework((ISO_IEC_27001_2022_ANNEX_A, "8.16")),
        ],
    },
    // The control over the data-record retention an Amazon Kinesis data stream is
    // configured with: the catalog publishes it against the data-retention and
    // records-disposal requirements of the frameworks it cross-walks into, and against the
    // common control over data retention and records management that its row names.
    PublishedMappingSet {
        slug: "kinesis-stream-backup-retention-check",
        mappings: &[
            // [0] The first of the two requirements of the CRI Profile's records practice
            // the catalog cross-walks this control into.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.PS-04.01")),
            // The second of them.
            PublishedMapping::Framework((CRI_PROFILE_V2_2, "PR.PS-04.03")),
            // "Data is destroyed according to policy".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.IP-6")),
            // "Enforce data retention".
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "3.4")),
            // "Information handling and retention", in the dated CCCS profile.
            PublishedMapping::Framework((CCCS_MEDIUM_CLOUD_CONTROL_MAY_2019, "SI-12")),
            // The confidentiality criterion over the information an entity identifies as
            // confidential and retains, in the dated edition of SOC 2.
            PublishedMapping::Framework((SSAE_18_SOC_2_OCT_2023, "C1.1")),
            // "Keep cardholder data storage to a minimum by implementing data retention
            // and disposal policies", as the edition that numbers it 3.1 states it.
            PublishedMapping::Framework((PCI_DSS_V3_2_1, "3.1")),
            // The common control the control implements.
            PublishedMapping::CommonControl("data-retention-and-records-management-policies"),
            // The place after it is a RELATED_CONTROL row naming a control this catalog
            // does not publish, so the rows below it close up.
            //
            // "Information handling and retention" at the three publications composed of
            // one control catalogue that state it — the catalogue itself and the two
            // baselines read from it — and the retention requirement of the 4.0 edition of
            // PCI DSS.
            PublishedMapping::Framework((FEDRAMP_R4, "SI-12")),
            PublishedMapping::Framework((NIST_SP_800_53_R5, "SI-12")),
            PublishedMapping::Framework((FEDRAMP_R5, "SI-12")),
            PublishedMapping::Framework((PCI_DSS_V4_0, "3.2.1")),
        ],
    },
    // The proactive control over a security-group rule that opens a remote administration
    // port to the internet: the catalog publishes it against the boundary-protection,
    // flow-enforcement and network-architecture requirements, at both FedRAMP baselines
    // and at the edition of the CIS Amazon Web Services benchmark it cross-walks the
    // control at. Its published set also carries a RELATED_CONTROL row ([10]) naming a
    // control, and a COMMON_CONTROL row naming a common control, that this catalog does
    // not publish, so neither is served.
    PublishedMappingSet {
        slug: "require-ec2-security-group-no-public-admin-ingress",
        mappings: &[
            // [0] The boundary-protection enhancement over the remote devices a network
            // boundary admits, in the revision-5 baseline, which writes an enhancement
            // number with a space before the parenthesis.
            PublishedMapping::Framework((FEDRAMP_R5, "SC-7 (5)")),
            // [1] "Network integrity is protected".
            PublishedMapping::Framework((NIST_CSF_V1_1, "PR.AC-5")),
            // [2] The benchmark recommendation over a security group admitting remote
            // administration traffic from anywhere, numbered as the 1.2 edition numbers
            // its recommendations.
            PublishedMapping::Framework((CIS_AWS_BENCHMARK_V1_2, "4.2")),
            // [3] "Boundary protection", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "SC-7")),
            // [4] The enhancement at [0], in the revision-4 baseline.
            PublishedMapping::Framework((FEDRAMP_R4, "SC-7 (5)")),
            // [5] "Inbound traffic to the trusted network is restricted".
            PublishedMapping::Framework((PCI_DSS_V4_0, "1.3.1")),
            // [6] "Establish and maintain a secure network architecture".
            PublishedMapping::Framework((CIS_CONTROLS_V8_0, "12.2")),
            // [7] "Information flow enforcement", in the revision-5 baseline.
            PublishedMapping::Framework((FEDRAMP_R5, "AC-4")),
            // [9] The sub-control over communication on unauthorized ports, numbered as
            // the 7.1 edition numbered it.
            PublishedMapping::Framework((CIS_CONTROLS_V7_1, "12.4")),
        ],
    },
];

/// The published mapping rows the catalog records for the control `slug` names, or `None`
/// when this crate records none for it — in which case the control reports the cross-walk
/// of the objective it implements.
pub(super) fn published_mappings(slug: &str) -> Option<&'static [PublishedMapping]> {
    PUBLISHED_CONTROL_MAPPINGS
        .iter()
        .find(|set| set.slug == slug)
        .map(|set| set.mappings)
}

/// Does every recorded mapping set name a control the catalog publishes?
///
/// A renamed slug would otherwise leave its control served from the objective cross-walk
/// with no signal, which is the defect this table exists to close.
pub(super) fn every_recorded_set_names_a_published_control() -> bool {
    PUBLISHED_CONTROL_MAPPINGS.iter().all(|set| {
        super::published_controls::published_controls().any(|control| control.slug == set.slug)
    })
}

/// Does every recorded COMMON_CONTROL row name a common control the catalog publishes its
/// own identifier for?
///
/// A mapping row names its target by the identifier the CATALOG assigns it, which is what
/// a client joins the row to the common-control taxonomy by. A target this crate holds no
/// published identifier for would be served under one derived from its slug
/// ([`super::catalog_id`]), which names no entry the catalog publishes — so such a row is
/// left out rather than recorded here, and this is what keeps one from creeping back in.
pub(super) fn every_recorded_common_control_row_names_a_published_entry() -> bool {
    PUBLISHED_CONTROL_MAPPINGS.iter().all(|set| {
        set.mappings.iter().all(|mapping| match mapping {
            PublishedMapping::CommonControl(slug) => {
                super::published_ontology::published_catalog_identifier(
                    super::published_ontology::COMMON_CONTROL,
                    slug,
                )
                .is_some()
            }
            PublishedMapping::Framework(_) => true,
        })
    })
}
