// SPDX-License-Identifier: CC0-1.0

//! The plugin packages the SERVICE publishes, which every account sees beside the
//! packages it created itself.
//!
//! `DescribePackages` "describes all packages available to Amazon OpenSearch Service"
//! — not "the packages this account created" — so the packages the service publishes
//! are part of the set every package READ answers from: a client discovers an
//! installable plugin by listing it here, reads its versions with
//! `GetPackageVersionHistory`, and then associates one with a domain.
//!
//! WHICH plugins that is: the ones the service VENDS for a client to install — the
//! separately licensed third-party plugins it manages on their vendor's behalf, whose
//! `PackageOwner` is that vendor and whose `AvailablePackageConfiguration` states the
//! licence the plugin cannot run without. A plugin the ENGINE ships is already on every
//! domain the service runs, so it is nothing a client can associate and the catalog
//! publishes no package of one: what the catalog offers is the software a domain does
//! not already have.
//!
//! A ZIP plugin package carries ONE plugin built against ONE engine release, so the
//! catalog publishes a package per (plugin, release) pair: one row per plugin, holding
//! one [`PublishedBuild`] per release the service publishes that plugin for
//! ([`PublishedPackage::releases`]). A build STATES the `PackageID` the catalog
//! addresses it by ([`published_package_id`]) and the instant each numbered version of
//! its content was published ([`PublishedBuild::published_at`]), rather than either
//! being computed from what the package is: both are catalog data a client reads the
//! same in every account and Region — the id it stores to pin a domain to a managed
//! plugin, and the instants it sorts and renders a catalogue of software by — so the
//! catalog publishes exactly the builds it states that data for, and a release a row
//! states no build for is published no package of that plugin at all. The catalog
//! publishes a plugin's packages NEWEST RELEASE FIRST, so the newest build of a plugin
//! leads the listing a client reads a page of ([`published_catalog`]).
//!
//! A published package is the SERVICE's resource, not the account's, so the rows below
//! are read-only reference data held as a table rather than inserted into the store:
//! every answer about one is [`PublishedPackage::record`] of the same row, which is
//! what makes two reads of a published package agree and makes the catalog identical
//! in every Region and on every call. Nothing here is written, so no read of it can
//! write.
//!
//! What a ROW declares — the vendor that publishes the plugin, the licence file it needs,
//! whether it takes configuration of its own, the builds the service publishes of it with
//! each one's id and publication instants, its published description, its entry-point
//! class, its build number and its uncompressed
//! size — is the VENDOR's published content as this emulator states it: AWS publishes
//! no machine-readable record of its managed package catalog, and the Smithy model
//! constrains only the shape of these answers. What the operations guarantee is the shape
//! and the resolution rules above, so a row may be added or a published value corrected
//! without changing any of them.
//!
//! The 2015-01-01 surface of this service
//! (`service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015`) publishes
//! the SAME catalog: a package is one resource of the service published through two API
//! versions, so that surface reads the rows below rather than stating a catalog of its own
//! (that crate's `state::published_package_catalog`), and reports each row through its own
//! narrower `PackageDetails`, which has no member for an engine version, a plugin's
//! properties or a package configuration. A plugin named below is named here alone.

use super::*;

/// `PackageDetails$PackageOwner` for the separately licensed third-party analyzer the
/// catalog vends: "the owner of the package" is the VENDOR that publishes the plugin,
/// named as the vendor publishes itself — a company, not this account, not a slug and
/// not the engine distribution.
pub const PACKAGE_PUBLISHER_BABEL_STREET: &str = "Babel Street Rosette Ltd";

/// `RequirementLevel`'s `NONE`: the package needs nothing of this kind.
pub const REQUIREMENT_LEVEL_NONE: &str = "NONE";

/// `RequirementLevel`'s `OPTIONAL`: the package accepts one but runs without it.
pub const REQUIREMENT_LEVEL_OPTIONAL: &str = "OPTIONAL";

/// `RequirementLevel`'s `REQUIRED`: the package cannot be used without one.
pub const REQUIREMENT_LEVEL_REQUIRED: &str = "REQUIRED";

/// How many milliseconds one second holds, the scale [`PublishedBuild::published_at`]
/// states a publication instant on.
const MILLIS_PER_SECOND: u64 = 1_000;

/// The patch number of the engine release a plugin's version is stated against.
///
/// An engine plugin declares the engine version it is built for in full — `X.Y.Z` — and
/// the service publishes its releases as `X.Y`, which is that line's first patch. So the
/// release a package names is stated as `X.Y.0` inside a plugin's own version, with the
/// vendor's build number for that release after it ([`PublishedPackage::build`]).
const RELEASE_PATCH: &str = "0";

/// Installing or removing a plugin replaces the nodes of the domain it runs on, so a
/// configuration update a plugin package is a prerequisite for needs a blue/green
/// deployment (`PackageConfiguration$RequiresRestartForConfigurationUpdate`).
const PLUGIN_REQUIRES_RESTART: bool = true;

/// One BUILD of a published plugin: the engine release it is built for, the id the
/// catalog addresses that build by, and when each numbered version of its content was
/// published.
///
/// A ZIP plugin package carries one plugin built against one engine release, so a build
/// is one package of the catalog: it is what a `PackageID` names, what a version history
/// is read of, and what an association puts on a domain.
#[derive(Debug, Clone, Copy)]
pub struct PublishedBuild {
    /// `PackageDetails$EngineVersion` — the engine release the vendor built this
    /// package of the plugin for. It is a release [`SUPPORTED_ENGINE_VERSIONS`]
    /// publishes, which [`catalog_publishes_published_releases`] holds, since a
    /// package built against a release nothing runs could be associated with no
    /// domain.
    pub engine_version: &'static str,
    /// `PackageDetails$PackageID` — the id the catalog publishes this build under.
    ///
    /// STATED rather than computed: an id a client reads here is the one it stores or
    /// writes into an infrastructure template to pin a domain to this plugin, and the
    /// same build is addressable by the same id in every account and Region, so the id
    /// is catalog data this row publishes and not a function of the row's other
    /// members. It satisfies `PackageID`'s own `^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$`, in
    /// the `pkg-` form over [`PACKAGE_ID_DIGEST_DIGITS`] lowercase hexadecimal digits
    /// that every published id of this API carries; a package the ACCOUNT creates
    /// belongs to the other population and is minted ([`account_package_id`]).
    pub package_id: &'static str,
    /// When each numbered version of this build's content was published — version
    /// [`FIRST_PACKAGE_VERSION`] first and each later one after it — in MILLISECONDS
    /// since the epoch, the precision this API reports an instant at.
    ///
    /// How many entries it holds is how many revisions of its content the catalog
    /// offers for this build, so the version history is that many entries long and the
    /// newest of them is the version an association would put on a domain. Each one is
    /// `PackageVersionHistory$CreatedAt` of that entry; the first is the package's
    /// `CreatedAt` and the last its `LastUpdatedAt`. They are published data too, so
    /// they are stated here rather than spaced out from a seed, and two builds of one
    /// plugin carry whatever instants the catalog publishes for each.
    pub published_at: &'static [u64],
}

impl PublishedBuild {
    /// How many numbered versions of this build's content the catalog publishes.
    pub fn revisions(&self) -> u32 {
        u32::try_from(self.published_at.len()).unwrap_or(u32::MAX)
    }

    /// When version `revision` of this build's content was published, counting from
    /// [`FIRST_PACKAGE_VERSION`], and `None` for a version it publishes none of.
    fn published_at(&self, revision: u32) -> Option<SystemTime> {
        let index = usize::try_from(revision.checked_sub(FIRST_PACKAGE_VERSION)?).ok()?;
        let millis = *self.published_at.get(index)?;
        Some(
            SystemTime::UNIX_EPOCH
                + Duration::new(
                    millis / MILLIS_PER_SECOND,
                    u32::try_from((millis % MILLIS_PER_SECOND) * 1_000_000).unwrap_or_default(),
                ),
        )
    }
}

/// One plugin of the published catalog: what it is, which builds of it the service
/// publishes, and when each of their content versions was published.
#[derive(Debug, Clone, Copy)]
pub struct PublishedPackage {
    /// `PackageDetails$PackageName` — the plugin's name in the vendor's distribution,
    /// which is what a ZIP plugin package installs. It satisfies that member's own
    /// constraints (`@length(3, 256)`, `@pattern("^[a-z][a-z0-9\\-]+$")`).
    pub name: &'static str,
    /// `PackageDetails$PackageDescription` and `PluginProperties$Description` — the
    /// plugin's own published description, carried VERBATIM as its vendor publishes it
    /// rather than summarised or re-worded here: both members report the one text, so a
    /// client that renders either reads what the catalog publishes.
    pub description: &'static str,
    /// `PluginProperties$ClassName` — "the name of the class to load", the plugin's
    /// entry point in the engine.
    pub class_name: &'static str,
    /// `PluginProperties$UncompressedSizeInBytes` — how large the plugin's content is
    /// once unpacked.
    pub uncompressed_size_in_bytes: i64,
    /// `PackageDetails$PackageOwner` — the vendor that publishes the plugin.
    pub publisher: &'static str,
    /// `PackageConfiguration$LicenseFilepath` — the relative path of the license a
    /// separately licensed plugin needs, and `None` for one that needs no license of
    /// its own. Whether a license is REQUIRED is read off this, so the two cannot
    /// disagree.
    pub license_filepath: Option<&'static str>,
    /// `PackageConfiguration$ConfigurationRequirement` — whether the plugin needs
    /// configuration of its own, as a `RequirementLevel`.
    pub configuration_requirement: &'static str,
    /// The vendor's BUILD number of this plugin for one engine release, which its
    /// `PluginProperties$Version` states after the release it is built for. A number
    /// the vendor publishes, not to be read as [`Self::builds`], which are the
    /// packages the catalog publishes of this plugin.
    pub build: u32,
    /// The packages the service publishes OF this plugin: one per engine release its
    /// vendor has shipped a build for, each stating its own id and publication
    /// instants.
    ///
    /// A ZIP plugin is built against ONE engine release, so a package of it exists only
    /// for a release its vendor has shipped a build for, which is why the span a plugin
    /// is published across is the vendor's and not the service's: a release the catalog
    /// states no build for is published no package of this plugin at all, and the newest
    /// `EngineVersion` the catalog reports for it is the plugin's OWN latest build
    /// rather than the service's latest release. Stated rather than spread over a span,
    /// because each build publishes an id and instants of its own that nothing about the
    /// plugin or the release implies.
    pub builds: &'static [PublishedBuild],
}

/// The plugins this service vends, in name order.
///
/// Each row is a plugin a client cannot get any other way: licensed third-party
/// software the service publishes as a package so a domain can take it. The members
/// every row projects are `PackageDetails`'s and `PluginProperties`'s own:
///
/// ```text
/// smithy_query(query="shape",shape="PackageDetails,PluginProperties",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
/// ```
pub const PUBLISHED_PACKAGES: &[PublishedPackage] = &[PublishedPackage {
    name: "babel-street-match",
    description: "Babel Street Match Plugin for OpenSearch is an AI-powered solution for \
                  high-stakes name screening that accurately matches names, organizations, \
                  addresses, and dates in over 24 languages, enhancing security operations and \
                  regulatory compliance while reducing false positives and increasing \
                  operational efficiency.",
    class_name: "com.basistech.rni.os.plugin.RNIPlugin",
    uncompressed_size_in_bytes: 268_435_456,
    publisher: PACKAGE_PUBLISHER_BABEL_STREET,
    license_filepath: Some("bt_root/rlp/rlp/licenses/rlp-license.xml"),
    configuration_requirement: REQUIREMENT_LEVEL_OPTIONAL,
    build: 1,
    builds: &[
        PublishedBuild {
            engine_version: "OpenSearch_2.15",
            package_id: "pkg-5b5c525545bcdf69b2f42299a6734c6bb940801f",
            published_at: &[1_784_891_705_548],
        },
        PublishedBuild {
            engine_version: "OpenSearch_2.17",
            package_id: "pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673",
            published_at: &[1_745_506_273_179, 1_753_272_650_518],
        },
    ],
}];

/// The id the catalog publishes the package of one plugin and one engine release under,
/// and `None` for a pair the catalog publishes no package of.
///
/// Read off the build's own [`PublishedBuild::package_id`] rather than computed, so one
/// id resolves one build wherever it is read: `PackageID` is "the unique identifier of
/// the package", and for a package the SERVICE publishes that identity is published
/// with the build, the same in every account and Region, which is what lets a client
/// hold the id of a managed plugin and resolve it later. A package the ACCOUNT creates
/// belongs to the other population and is minted when the create writes its record
/// ([`account_package_id`]).
pub fn published_package_id(name: &str, engine_version: &str) -> Option<&'static str> {
    PUBLISHED_PACKAGES
        .iter()
        .find(|published| published.name == name)?
        .build_for(engine_version)
        .map(|build| build.package_id)
}

impl PublishedPackage {
    /// The build of this plugin the catalog publishes for `engine_version`, and `None`
    /// for a release it publishes no build of it for.
    ///
    /// Resolved by the release the build STATES rather than by a span, so a release is
    /// published a package of this plugin exactly when the catalog states a build of it.
    pub fn build_for(&self, engine_version: &str) -> Option<&'static PublishedBuild> {
        self.builds
            .iter()
            .find(|build| build.engine_version == engine_version)
    }

    /// The engine releases the service publishes this plugin for, OLDEST FIRST.
    ///
    /// A ZIP plugin is built against ONE release, so one plugin is as many packages as
    /// there are builds of it the catalog states ([`Self::builds`]), ordered by
    /// [`upgrade_rank`] rather than by how the rows were written, so the order is a
    /// property of the releases themselves.
    pub fn releases(&self) -> Vec<&'static str> {
        let mut releases: Vec<&'static str> = self
            .builds
            .iter()
            .map(|build| build.engine_version)
            .collect();
        releases.sort_by_key(|release| upgrade_rank(release));
        releases
    }

    /// The configuration this plugin's packages are published with.
    ///
    /// A plugin that carries a license file of its own cannot be used without it, so
    /// the license is `REQUIRED` exactly where there is a license path to report; one
    /// without needs none.
    fn configuration(&self) -> PackageConfiguration {
        PackageConfiguration {
            license_requirement: match self.license_filepath {
                Some(_) => REQUIREMENT_LEVEL_REQUIRED.to_string(),
                None => REQUIREMENT_LEVEL_NONE.to_string(),
            },
            license_filepath: self.license_filepath.map(str::to_string),
            configuration_requirement: self.configuration_requirement.to_string(),
            requires_restart_for_configuration_update: Some(PLUGIN_REQUIRES_RESTART),
        }
    }

    /// `Version` is the PLUGIN's version, which for a plugin built against one engine
    /// release states that release and the vendor's build of it: the engine release as
    /// the engine itself versions it — the bare release ([`bare_engine_release`]) at its
    /// first patch ([`RELEASE_PATCH`]) — followed by [`Self::build`]. The member carries a
    /// version value rather than a sentence, so it names no engine — unlike the rendering
    /// a sentence states a version in ([`super::legacy_engine_version`]).
    fn plugin_version(&self, engine_version: &str) -> String {
        format!(
            "{release}.{RELEASE_PATCH}.{build}",
            release = bare_engine_release(engine_version),
            build = self.build,
        )
    }

    /// The plugin's own properties, as the `PluginProperties` every read of one of its
    /// packages reports.
    fn plugin_properties(&self, engine_version: &str) -> PluginProperties {
        PluginProperties {
            name: Some(self.name.to_string()),
            description: Some(self.description.to_string()),
            version: Some(self.plugin_version(engine_version)),
            class_name: Some(self.class_name.to_string()),
            uncompressed_size_in_bytes: Some(self.uncompressed_size_in_bytes),
        }
    }

    /// This plugin's package for `engine_version` as the [`Package`] every package
    /// operation answers from, or `None` for a release the catalog does not publish it
    /// for.
    ///
    /// Every value a read of one reports comes from the build the catalog states for
    /// that release — its id and the instant each of its content versions was published
    /// — so two reads of one published package agree and a read of it writes nothing.
    ///
    /// The content of a published package is held by the service, not in a caller's
    /// bucket, so it names no Amazon S3 source and carries no imported content; it is
    /// published already in place, so no status move is owed it and the status every
    /// read reports is [`PACKAGE_STATUS_AVAILABLE`].
    pub fn record(&self, engine_version: &str) -> Option<Package> {
        let build = self.build_for(engine_version)?;
        let configuration = self.configuration();
        let plugin_properties = self.plugin_properties(engine_version);
        let versions: Vec<PackageVersionRecord> = (FIRST_PACKAGE_VERSION
            ..FIRST_PACKAGE_VERSION.saturating_add(build.revisions()))
            .filter_map(|revision| {
                Some(PackageVersionRecord {
                    version: revision,
                    // "A message associated with the package version when it was
                    // uploaded": nothing uploads a package the service publishes, so
                    // there is no message to report for one.
                    commit_message: None,
                    created_at: build.published_at(revision)?,
                    configuration: Some(configuration.clone()),
                    plugin_properties: Some(plugin_properties.clone()),
                    // A ZIP plugin package carries a plugin archive, not the dictionary
                    // text an index's analysis chain reads, so there is no content to
                    // mount for one.
                    content: None,
                })
            })
            .collect();
        let created_at = build.published_at(FIRST_PACKAGE_VERSION)?;
        let updated_at = versions
            .last()
            .map_or(created_at, |latest| latest.created_at);
        Some(Package {
            package_id: build.package_id.to_string(),
            package_name: self.name.to_string(),
            package_type: PACKAGE_TYPE_ZIP_PLUGIN.to_string(),
            description: Some(self.description.to_string()),
            source: PackageSource::default(),
            status: PACKAGE_STATUS_AVAILABLE.to_string(),
            owed: None,
            available_version: versions.last().map(|latest| latest.version),
            versions,
            engine_version: Some(engine_version.to_string()),
            configuration: Some(configuration),
            plugin_properties: Some(plugin_properties),
            // "Package Vending Options" and "Encryption options for a package" are a
            // package OWNER's settings, which the service publishes none of for its
            // own packages.
            vending_options: None,
            encryption_options: None,
            // "A list of users who are allowed to view and associate the package. This
            // field is only visible to the owner of a package": the account owns no
            // published package, so there is no scope of one to report.
            allow_listed_users: Vec::new(),
            owner: self.publisher.to_string(),
            created_at,
            updated_at,
        })
    }
}

/// The published catalog as package records, derived ONCE and held for the life of the
/// process.
///
/// The rows are immutable reference data, so the records they project are the same on
/// every call: deriving them once is what keeps a package read — which resolves an id
/// against the whole catalog — from re-projecting every row per request, exactly
/// as the published instance-type order is derived once for the offering catalog.
///
/// In the order the CATALOG publishes its packages: the plugins by name, and each
/// plugin's packages NEWEST RELEASE FIRST. A client reads a catalog of software from the
/// top for the build to install, so the newest build of a plugin leads its packages and
/// is what a first page — or a `MaxResults` smaller than the catalog — reports; that is
/// also the package whose `EngineVersion` is the plugin's own latest release. The order
/// is a property of what the rows ARE rather than of how they were written, so it is
/// stable across reads and across processes, which is what lets a pagination token name
/// a place in it.
fn published_catalog() -> &'static [Package] {
    static CATALOG: ::std::sync::OnceLock<Vec<Package>> = ::std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut plugins: Vec<&PublishedPackage> = PUBLISHED_PACKAGES.iter().collect();
        plugins.sort_by_key(|plugin| plugin.name);
        plugins
            .into_iter()
            .flat_map(|published| {
                published
                    .releases()
                    .into_iter()
                    .rev()
                    .filter_map(|engine_version| published.record(engine_version))
                    .collect::<Vec<Package>>()
            })
            .collect()
    })
}

/// The whole published catalog as package records, in the order the catalog publishes
/// them.
pub fn published_packages() -> Vec<Package> {
    published_catalog().to_vec()
}

/// The published package carrying `package_id`, if the catalog publishes one.
pub fn published_package(package_id: &str) -> Option<Package> {
    published_catalog()
        .iter()
        .find(|published| published.package_id == package_id)
        .cloned()
}

/// Whether the catalog publishes a well-formed set of builds: every build names a
/// release the service offers at all ([`offers_engine_version`]) — a package built
/// against a release nothing runs could be associated with no domain — no plugin states
/// two builds for one release, each build publishes at least its first content version,
/// every stated `PackageID` has the form a published id carries
/// ([`published_id_is_well_formed`]), and no two builds of the catalog share one, since
/// an id is what a read resolves ONE package by. Held by this service's package-catalog
/// suite.
pub fn catalog_publishes_published_releases() -> bool {
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    PUBLISHED_PACKAGES.iter().all(|published| {
        let releases = published.releases();
        !releases.is_empty()
            && releases.len() == published.builds.len()
            && releases
                .windows(2)
                .all(|pair| upgrade_rank(pair[0]) < upgrade_rank(pair[1]))
            && published.builds.iter().all(|build| {
                offers_engine_version(build.engine_version)
                    && !build.published_at.is_empty()
                    && published_id_is_well_formed(build.package_id)
                    && ids.insert(build.package_id)
            })
    })
}

/// Whether `package_id` has the form a published package's id carries: the `pkg-`
/// prefix `PackageID`'s own pattern admits over [`PACKAGE_ID_DIGEST_DIGITS`] lowercase
/// hexadecimal digits, the width every `pkg-` id this API answers with carries. A
/// stated id is data rather than a value this code builds, so the table cannot publish
/// one a client would read as malformed.
fn published_id_is_well_formed(package_id: &str) -> bool {
    package_id
        .strip_prefix("pkg-")
        .is_some_and(|digits| {
            digits.len() == PACKAGE_ID_DIGEST_DIGITS
                && digits
                    .chars()
                    .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plugin whose builds are written HERE rather than read off the published
    /// table, so the rule is exercised on rows the catalog does not publish: three
    /// releases, version counts of one, two and three, and publication instants that
    /// do NOT increase with the release — which the catalog's data is free to do,
    /// since when a vendor shipped a build is the vendor's business.
    const ROWS: PublishedPackage = PublishedPackage {
        name: "test-only-plugin",
        description: "A plugin this test states, to drive the rule on builds the catalog \
                      does not publish.",
        class_name: "com.example.TestPlugin",
        uncompressed_size_in_bytes: 1_024,
        publisher: "Example Vendor Ltd",
        license_filepath: Some("licenses/example.xml"),
        configuration_requirement: REQUIREMENT_LEVEL_OPTIONAL,
        build: 7,
        builds: &[
            PublishedBuild {
                engine_version: "OpenSearch_2.17",
                package_id: "pkg-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                published_at: &[1_600_000_000_001],
            },
            PublishedBuild {
                engine_version: "Elasticsearch_7.10",
                package_id: "pkg-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                published_at: &[1_700_000_000_002, 1_700_000_000_500],
            },
            PublishedBuild {
                engine_version: "OpenSearch_2.11",
                package_id: "pkg-cccccccccccccccccccccccccccccccccccccccc",
                published_at: &[1_500_000_000_999, 1_550_000_000_000, 1_560_000_000_250],
            },
        ],
    };

    /// RULE: a build's record carries the id and the publication instants the row
    /// STATES for it, whatever the plugin, the release or the number of versions, and
    /// a release the row states no build for is published no package at all.
    #[test]
    fn a_published_record_reports_the_id_and_instants_its_build_states() {
        for build in ROWS.builds {
            let case = build.engine_version;
            let record = ROWS
                .record(build.engine_version)
                .unwrap_or_else(|| panic!("case {case}: the row states a build for that release"));

            assert_eq!(
                record.package_id, build.package_id,
                "case {case}: expected the id the build states, got {}",
                record.package_id
            );
            assert_eq!(
                record.versions.len(),
                build.published_at.len(),
                "case {case}: expected one version per published instant, got {:?}",
                record.versions
            );
            for (position, (version, millis)) in record
                .versions
                .iter()
                .zip(build.published_at.iter())
                .enumerate()
            {
                let expected = SystemTime::UNIX_EPOCH + Duration::from_millis(*millis);
                assert_eq!(
                    version.created_at, expected,
                    "case {case}: version {position} must carry the instant the row states"
                );
                assert_eq!(
                    version.version,
                    FIRST_PACKAGE_VERSION + u32::try_from(position).unwrap_or_default(),
                    "case {case}: the versions are numbered from the first one"
                );
            }
            assert_eq!(
                record.created_at,
                SystemTime::UNIX_EPOCH + Duration::from_millis(build.published_at[0]),
                "case {case}: the package was created when its first version was published"
            );
            let newest = build.published_at[build.published_at.len() - 1];
            assert_eq!(
                record.updated_at,
                SystemTime::UNIX_EPOCH + Duration::from_millis(newest),
                "case {case}: the package last changed when its newest version was published"
            );
            assert_eq!(
                record.available_version,
                Some(build.revisions()),
                "case {case}: the newest published version is the available one"
            );
        }

        // A release the row states no build for: the service offers it, the plugin's
        // own span covers it, and the catalog still publishes no package of it.
        for release in ["OpenSearch_2.13", "OpenSearch_3.7", "Elasticsearch_6.8"] {
            assert!(
                ROWS.record(release).is_none(),
                "case {release}: a release the row states no build for publishes no package"
            );
            assert!(
                !ROWS.releases().contains(&release),
                "case {release}: it is no release the plugin is published for either"
            );
        }
    }

    /// RULE: a plugin's releases are reported oldest first by upgrade rank, whatever
    /// order its builds were written in.
    #[test]
    fn the_releases_of_a_plugin_are_ordered_by_upgrade_rank() {
        assert_eq!(
            ROWS.releases(),
            vec!["Elasticsearch_7.10", "OpenSearch_2.11", "OpenSearch_2.17"],
            "expected the stated releases in upgrade order, got {:?}",
            ROWS.releases()
        );
    }

    /// RULE: an id the catalog states has the published form — the rows the table
    /// publishes are checked by [`catalog_publishes_published_releases`], and the
    /// check itself refuses every other shape.
    #[test]
    fn only_a_published_id_shape_is_well_formed() {
        // (case, the value, whether the published form admits it)
        let rows: [(&str, &str, bool); 6] = [
            (
                "the published form",
                "pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673",
                true,
            ),
            ("a digit short", "pkg-10b3c5c4ab016794431c100a4963d8d1e07e367", false),
            (
                "a digit too many",
                "pkg-10b3c5c4ab016794431c100a4963d8d1e07e36733",
                false,
            ),
            (
                "upper-case digits",
                "pkg-10B3C5C4AB016794431C100A4963D8D1E07E3673",
                false,
            ),
            (
                "a digit outside hexadecimal",
                "pkg-10b3c5c4ab016794431c100a4963d8d1e07e367z",
                false,
            ),
            ("the form an account's own package carries", "F123456789", false),
        ];

        for (case, value, admitted) in rows {
            assert_eq!(
                published_id_is_well_formed(value),
                admitted,
                "case {case}: unexpected verdict for {value}"
            );
        }
    }
}
