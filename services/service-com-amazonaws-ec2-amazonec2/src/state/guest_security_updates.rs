// SPDX-License-Identifier: CC0-1.0

//! The SECURITY UPDATES one instance's guest has PENDING, and what its package manager answers
//! about them.
//!
//! # Why a guest needs them
//!
//! A machine image is a SNAPSHOT of a distribution's packages at the instant it was built, and
//! the distribution goes on publishing security advisories afterwards. So the updates a guest
//! has pending are the ones published SINCE — and that is the whole of what a client scanning a
//! fleet through Run Command reads: the package manager's `check-update` exits
//! [`UPDATES_AVAILABLE`] when the filter it was given matches at least one update and
//! [`NO_UPDATES_AVAILABLE`] when it matches none, so an agent-side script branches on that
//! status (`check-update --security; if [ $? -eq 100 ]; then …`). A host launched from a build a
//! family has superseded is behind by more advisories than one launched from that family's
//! CURRENT build, and a package manager that answers the same for both tells every such scan the
//! fleet is clean however stale the image under it is.
//!
//! # Where the values come from
//!
//! An image's CONTENTS are not modelled by any API, so the one record that says which packages a
//! guest holds is the image it was launched from: the family its published NAME states
//! ([`::service_common::guest_os_release`]) says which distribution publishes those packages, and
//! the image's own `CreationDate` says when they were installed. The advisories pending on top of
//! them are the releases of that family's own security-update stream that fall between the two —
//! which is why a guest's package state is read off the AMI and never off the request that sent
//! it a command.
//!
//! WHICH advisory ids, package version streams and repositories a family publishes is
//! service-published data no model describes, so [`ADVISORY_STREAMS`] carries what those families
//! publish rather than anything derived; the build number within a release and the sequence
//! number of an advisory are DERIVED from the release's own ordinal, so a later release always
//! carries a higher build and a higher sequence than the one before it.
//!
//! # Bounds
//!
//! How many releases of pending advisories one guest enumerates is bounded
//! ([`MAX_PENDING_RELEASES`]): an image may carry whatever creation date the client that
//! registered it wrote, so what one invocation can make this process build is bounded here rather
//! than by that date.

use ::std::time::{SystemTime, UNIX_EPOCH};

use ::chrono::Datelike as _;
use ::service_common::guest_os_release::OsRelease;
use ::service_common::guest_package_query::{rpm_architecture, QueriedPackage};

/// The status a package manager's `check-update` exits with when at least one update matching the
/// filter it was given IS available — the exit-code contract the `yum` and `dnf` manual pages
/// publish for that subcommand ("returns exit value of 100 if there are packages available for an
/// update"), and the one a patch scan's own `if [ $? -eq 100 ]` branches on.
pub const UPDATES_AVAILABLE: i32 = 100;

/// The status it exits with when the filter matches NONE: the same contract's "0 if not", which
/// is the status of a program that did what it was asked.
pub const NO_UPDATES_AVAILABLE: i32 = 0;

/// The `ID` the os-release file of every Amazon Linux family carries
/// ([`::service_common::guest_os_release`]) — the family whose package manager publishes the
/// `updateinfo` advisory metadata read here.
const AMAZON_LINUX_ID: &str = "amzn";

/// The seconds in one day.
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// How many days one release of a distribution's security updates stands before the next.
///
/// A vendor publishes its updates on a MONTHLY release cycle, so the releases a guest is behind
/// by is the number of these intervals that closed between the build of its image and now.
const RELEASE_INTERVAL_DAYS: u64 = 30;

/// How many releases of pending advisories ONE guest enumerates.
///
/// THE EMULATOR'S OWN BOUND: an image carries whatever `CreationDate` the client that registered
/// it wrote, so what one `updateinfo` invocation can make this process build is bounded here. It
/// is two years of releases — far beyond the backlog of any build a published family still
/// offers — and the lines they come to stay well inside what one run may report
/// ([`super::guest_commands::MAX_GUEST_RUN_OUTPUT_LINES`]).
pub const MAX_PENDING_RELEASES: u64 = 24;

/// One package a family publishes security advisories for: its name, the version stream that
/// family publishes it in, and the severity its advisories for that package carry.
///
/// The severities are the levels an Amazon Linux security advisory rates an update at, in the
/// casing the advisories publish them.
type UpdatedPackage = (&'static str, &'static str, &'static str);

/// ONE Amazon Linux family's own security-update stream.
#[derive(Debug)]
struct AdvisoryStream {
    /// The `VERSION_ID` that family's os-release file carries, which is what a guest of it reports
    /// about itself.
    version_id: &'static str,
    /// The prefix the advisory ids that family publishes carry — the Amazon Linux Security
    /// Advisory names, whose published sample ids spell them `ALAS-2018-1058` for the original
    /// family and `ALAS2-2021-1594` for Amazon Linux 2.
    advisory_prefix: &'static str,
    /// The distribution tag the `RELEASE` of one of its packages ends with, as the published
    /// sample releases spell them (`9.56.amzn1`, `1.amzn2`).
    package_dist: &'static str,
    /// The repository its updated packages are published in, as that family's own repository
    /// configuration names it.
    repository: &'static str,
    /// The packages it publishes security advisories for, each in the version stream that family
    /// ships it in.
    packages: &'static [UpdatedPackage],
}

/// The severity level an advisory for a package the distribution's kernel or C library publishes
/// carries, which is the level most of a family's advisories are rated at.
const SEVERITY_IMPORTANT: &str = "Important";

/// The level an Amazon Linux advisory names where a Red Hat advisory names it `Moderate`.
const SEVERITY_MEDIUM: &str = "Medium";

/// The lowest level a rated advisory carries.
const SEVERITY_LOW: &str = "Low";

/// The security-update streams of the Amazon Linux families this emulator publishes images of
/// ([`super::published_amazon_linux_specs`]), one row per family.
///
/// A family with no row here publishes no `updateinfo` advisory metadata through these managers
/// at all, so a guest of it has nothing pending rather than a plausible wrong backlog — which is
/// every distribution whose own package manager is not the one answering here.
const ADVISORY_STREAMS: &[AdvisoryStream] = &[
    AdvisoryStream {
        version_id: "2018.03",
        advisory_prefix: "ALAS",
        package_dist: "amzn1",
        repository: "amzn-updates",
        packages: &[
            ("kernel", "4.14", SEVERITY_IMPORTANT),
            ("glibc", "2.17", SEVERITY_IMPORTANT),
            ("openssl", "1.0.2k", SEVERITY_MEDIUM),
            ("curl", "7.61.1", SEVERITY_LOW),
        ],
    },
    AdvisoryStream {
        version_id: "2",
        advisory_prefix: "ALAS2",
        package_dist: "amzn2",
        repository: "amzn2-core",
        packages: &[
            ("kernel", "4.14", SEVERITY_IMPORTANT),
            ("glibc", "2.26", SEVERITY_IMPORTANT),
            ("openssl", "1.0.2k", SEVERITY_MEDIUM),
            ("curl", "7.79.1", SEVERITY_LOW),
        ],
    },
    AdvisoryStream {
        version_id: "2023",
        advisory_prefix: "ALAS2023",
        package_dist: "amzn2023",
        repository: "amazonlinux",
        packages: &[
            ("kernel", "6.1", SEVERITY_IMPORTANT),
            ("glibc", "2.34", SEVERITY_IMPORTANT),
            ("openssl", "3.0.8", SEVERITY_MEDIUM),
            ("curl", "8.5.0", SEVERITY_LOW),
        ],
    },
    AdvisoryStream {
        version_id: "2027",
        advisory_prefix: "ALAS2027",
        package_dist: "amzn2027",
        repository: "amazonlinux",
        packages: &[
            ("kernel", "7.1", SEVERITY_IMPORTANT),
            ("glibc", "2.41", SEVERITY_IMPORTANT),
            ("openssl", "3.5.0", SEVERITY_MEDIUM),
            ("curl", "8.14.1", SEVERITY_LOW),
        ],
    },
];

/// ONE security advisory a guest's distribution published for a package that guest holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestSecurityAdvisory {
    /// The id the distribution published the advisory under.
    pub id: String,
    /// The severity it rates the update at.
    pub severity: String,
    /// The package build it updates to.
    pub package: QueriedPackage,
    /// The repository that build is published in.
    pub repository: String,
}

impl GuestSecurityAdvisory {
    /// `name-version-release.architecture`, the form the package tooling names ONE build of a
    /// package by ([`::service_common::guest_package_query::DEFAULT_QUERY_FORMAT`]).
    #[must_use]
    pub fn nevra(&self) -> String {
        format!(
            "{}-{}-{}.{}",
            self.package.name, self.package.version, self.package.release, self.package.architecture
        )
    }

    /// The line `updateinfo list` writes for this advisory: its id, the severity and the kind of
    /// update it is, and the package build it updates to — the three columns that listing
    /// carries, with the severity written the way the program writes it.
    #[must_use]
    pub fn listed(&self) -> String {
        format!(
            "{} {}/Sec. {}",
            self.id,
            self.severity.to_ascii_lowercase(),
            self.nevra()
        )
    }

    /// The line `check-update` writes for the package this advisory updates: the package under the
    /// architecture it is built for, the version it updates TO, and the repository it comes from —
    /// the three columns that table carries.
    #[must_use]
    pub fn pending_line(&self) -> String {
        format!(
            "{}.{} {}-{} {}",
            self.package.name,
            self.package.architecture,
            self.package.version,
            self.package.release,
            self.repository
        )
    }
}

/// Where one guest's package database CAME FROM, as the machine it runs on states it: the family
/// whose packages its image shipped, the architecture they were built for, and the instant that
/// image was built — which is the instant those packages were installed.
///
/// Held by the environment a program of the guest runs in
/// ([`super::guest_services::installed_programs`]), so the package manager answers out of the
/// machine's own image rather than out of anything the request that sent the command carried.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuestPackages {
    /// What the guest's operating system says about itself, read off the image it was launched
    /// from ([`super::ComAmazonawsEc2Amazonec2State::image_os_release`]). `None` for a machine
    /// whose image publishes none, which holds no package database this reads.
    pub os_release: Option<OsRelease>,
    /// The machine's processor architecture, as Amazon EC2 reports it (`Image$Architecture`),
    /// which is the architecture the packages of its image were built for.
    pub architecture: String,
    /// When the image the machine was launched from was BUILT (`Image$CreationDate`), and `None`
    /// for a machine whose image this store holds no creation date of.
    pub built_at: Option<SystemTime>,
}

impl GuestPackages {
    /// The security advisories this guest has PENDING at `now`: every advisory of every release
    /// of its family's security-update stream published after its packages were installed.
    ///
    /// `applied_at` is when a program of the guest last APPLIED the available updates, which
    /// leaves it holding the distribution's packages as of that instant — so the packages were
    /// installed at the later of that instant and the build of the image, and only the releases
    /// after it are pending. The advisories come back oldest FIRST, which is the order the
    /// listing publishes them in.
    #[must_use]
    pub fn pending_security_advisories(
        &self,
        applied_at: Option<SystemTime>,
        now: SystemTime,
    ) -> Vec<GuestSecurityAdvisory> {
        let Some(stream) = self.stream() else {
            return Vec::new();
        };
        // The packages were installed at the LATER of the image's build and the last time a
        // program of the guest applied the distribution's updates.
        let installed_at = match (self.built_at, applied_at) {
            (Some(built), Some(applied)) => Some(built.max(applied)),
            (Some(built), None) => Some(built),
            (None, applied) => applied,
        };
        let Some(installed_at) = installed_at else {
            return Vec::new();
        };
        let current = release_ordinal(now);
        let installed = release_ordinal(installed_at);
        if installed >= current {
            return Vec::new();
        }
        // The releases published after those packages were installed, bounded to the most recent
        // ones ([`MAX_PENDING_RELEASES`]).
        let oldest = (installed + 1).max(current.saturating_sub(MAX_PENDING_RELEASES - 1));
        let architecture = rpm_architecture(&self.architecture);
        let mut advisories = Vec::new();
        for ordinal in oldest..=current {
            for (index, (name, version, severity)) in stream.packages.iter().enumerate() {
                // The advisory's own sequence number within its family's published stream, which
                // is what makes a later advisory carry a higher one.
                let sequence = ordinal
                    .saturating_mul(stream.packages.len() as u64)
                    .saturating_add(index as u64);
                advisories.push(GuestSecurityAdvisory {
                    id: format!(
                        "{}-{}-{sequence:04}",
                        stream.advisory_prefix,
                        release_year(ordinal)
                    ),
                    severity: (*severity).to_string(),
                    package: QueriedPackage {
                        name: (*name).to_string(),
                        version: (*version).to_string(),
                        // The build of the package that release shipped, which rises with the
                        // release it went out in.
                        release: format!("{ordinal}.{}", stream.package_dist),
                        architecture: architecture.clone(),
                    },
                    repository: stream.repository.to_string(),
                });
            }
        }
        advisories
    }

    /// The security-update stream of this guest's own family, or `None` for a machine whose
    /// operating system publishes none through these managers.
    fn stream(&self) -> Option<&'static AdvisoryStream> {
        let os_release = self.os_release.as_ref()?;
        if os_release.id != AMAZON_LINUX_ID {
            return None;
        }
        let version_id = os_release.version_id.as_deref()?;
        ADVISORY_STREAMS
            .iter()
            .find(|stream| stream.version_id == version_id)
    }
}

/// The lines `check-update` writes for `advisories`: ONE per package, carrying the NEWEST build an
/// update is available to, in package-name order.
///
/// The subcommand lists the packages an update is available FOR rather than the advisories that
/// published them, so a package several releases published an advisory for is one line — the line
/// of the newest of them, which is the build an update would install.
#[must_use]
pub fn pending_update_lines(advisories: &[GuestSecurityAdvisory]) -> Vec<String> {
    // Walked NEWEST first, so the first advisory seen for a package is the build an update
    // would install and every older one for it is passed over.
    let mut newest: Vec<&GuestSecurityAdvisory> = Vec::new();
    for advisory in advisories.iter().rev() {
        if !newest
            .iter()
            .any(|held| held.package.name == advisory.package.name)
        {
            newest.push(advisory);
        }
    }
    newest.sort_by(|left, right| left.package.name.cmp(&right.package.name));
    newest
        .into_iter()
        .map(GuestSecurityAdvisory::pending_line)
        .collect()
}

/// What `updateinfo` with no listing verb writes: the summary of the advisory metadata the guest
/// has pending — the total, and the count of each severity in it.
///
/// A guest with nothing pending has no advisory metadata to summarise, so it writes NOTHING: the
/// summary is a report of what is available, and there is nothing available to report.
#[must_use]
pub fn update_information_summary(advisories: &[GuestSecurityAdvisory]) -> Vec<String> {
    if advisories.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        SUMMARY_WITH_UPDATES_AVAILABLE.to_string(),
        format!("    {} Security notice(s)", advisories.len()),
    ];
    // One line per severity, in the order the levels are rated, counting the advisories rated at
    // it — the breakdown the summary carries under its total.
    for severity in [SEVERITY_IMPORTANT, SEVERITY_MEDIUM, SEVERITY_LOW] {
        let rated = advisories
            .iter()
            .filter(|advisory| advisory.severity == severity)
            .count();
        if rated > 0 {
            lines.push(format!("        {rated} {severity} Security notice(s)"));
        }
    }
    lines
}

/// The heading the summary of a guest WITH advisories pending opens with.
const SUMMARY_WITH_UPDATES_AVAILABLE: &str = "Updates Information Summary: available";

/// The ORDINAL of the release of a distribution's security-update stream that was current at
/// `at`: how many [`RELEASE_INTERVAL_DAYS`] intervals have closed since the epoch.
///
/// Counted from the epoch rather than from any one machine, so one release has the same ordinal
/// for every guest that reads it and a later release always has a higher one — which is what makes
/// the build numbers and advisory sequence numbers derived from it rise with time.
fn release_ordinal(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
        / (RELEASE_INTERVAL_DAYS * SECONDS_PER_DAY)
}

/// The calendar year the release `ordinal` was published in, which its advisory ids carry.
///
/// The whole calendar conversion is `chrono`'s: leap years and month lengths are the calendar's
/// rules rather than this module's.
fn release_year(ordinal: u64) -> i32 {
    let secs = ordinal.saturating_mul(RELEASE_INTERVAL_DAYS * SECONDS_PER_DAY);
    ::chrono::DateTime::from_timestamp(i64::try_from(secs).unwrap_or_default(), 0)
        .map_or(0, |at| at.year())
}

#[cfg(test)]
mod tests {
    use ::std::time::Duration;

    use super::*;

    /// The guest of a machine launched from an Amazon Linux image of `version_id`, built
    /// `days_ago` days before `now`.
    fn guest(version_id: &str, days_ago: u64, now: SystemTime) -> GuestPackages {
        GuestPackages {
            os_release: Some(OsRelease {
                id: AMAZON_LINUX_ID.to_string(),
                name: "Amazon Linux".to_string(),
                version_id: Some(version_id.to_string()),
            }),
            architecture: "x86_64".to_string(),
            built_at: Some(now - Duration::from_secs(days_ago * SECONDS_PER_DAY)),
        }
    }

    /// An instant far enough into the epoch that a build any number of days before it is still
    /// after the epoch.
    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    /// RULE: the updates a guest has pending are the security advisories its distribution
    /// published after the image it was launched from was built, so a guest of an older build is
    /// behind by strictly more of them than a guest of a newer build of the same family.
    ///
    /// The rows differ along what the rule generalises over: how far back the image was built
    /// (the same day, part of one release interval, several intervals, and further back than the
    /// bound keeps), and which family the image is of.
    #[test]
    fn the_pending_advisories_are_the_ones_published_since_the_image_was_built() {
        // (the case, the family, how long ago the image was built, how many releases are pending)
        let rows: &[(&str, &str, u64, u64)] = &[
            ("an image built now", "2", 0, 0),
            ("an image inside one release interval", "2", 10, 0),
            ("an image one interval back", "2", RELEASE_INTERVAL_DAYS, 1),
            ("an image five intervals back", "2", 5 * RELEASE_INTERVAL_DAYS, 5),
            (
                "an image fifteen intervals back",
                "2",
                15 * RELEASE_INTERVAL_DAYS,
                15,
            ),
            (
                "an image further back than the bound keeps",
                "2",
                100 * RELEASE_INTERVAL_DAYS,
                MAX_PENDING_RELEASES,
            ),
            ("the original family", "2018.03", 3 * RELEASE_INTERVAL_DAYS, 3),
            ("the current family", "2023", 3 * RELEASE_INTERVAL_DAYS, 3),
            ("the preview family", "2027", 3 * RELEASE_INTERVAL_DAYS, 3),
        ];
        for (case, version_id, days_ago, releases) in rows {
            let guest = guest(version_id, *days_ago, now());
            let pending = guest.pending_security_advisories(None, now());
            let packages = guest
                .stream()
                .unwrap_or_else(|| panic!("case {case:?}: this family publishes a stream"))
                .packages
                .len() as u64;
            let expected = releases * packages;
            assert_eq!(
                pending.len() as u64,
                expected,
                "case {case:?}: expected {expected} pending advisories, got {}",
                pending.len()
            );
        }
    }

    /// RULE: a guest of a SUPERSEDED build carries strictly more pending advisories than a guest
    /// of the build that replaced it — the ordering a fleet scan reads between a deprecated image
    /// and the current one.
    #[test]
    fn an_older_build_is_behind_by_more_than_a_newer_one() {
        // (the case, the older build's age in days, the newer build's age in days)
        let rows: &[(&str, u64, u64)] = &[
            ("the catalog's older superseded build against the current one", 450, 150),
            ("its newer superseded build against the current one", 390, 150),
            ("two superseded builds of one family", 450, 390),
        ];
        for (case, older_days, newer_days) in rows {
            let older = guest("2", *older_days, now())
                .pending_security_advisories(None, now())
                .len();
            let newer = guest("2", *newer_days, now())
                .pending_security_advisories(None, now())
                .len();
            assert!(
                older > newer && newer > 0,
                "case {case:?}: expected the older build to be behind by more than the newer, and \
                 the newer by at least one, got {older} against {newer}"
            );
        }
    }

    /// RULE: applying the available updates leaves the guest holding the distribution's packages
    /// as of that instant, so only the releases after it are pending.
    #[test]
    fn applying_the_updates_clears_what_was_published_before_it() {
        let guest = guest("2", 15 * RELEASE_INTERVAL_DAYS, now());
        // (the case, how long ago the updates were applied, how many releases stay pending)
        let rows: &[(&str, u64, u64)] = &[
            ("nothing applied", 15 * RELEASE_INTERVAL_DAYS, 15),
            ("applied five intervals ago", 5 * RELEASE_INTERVAL_DAYS, 5),
            ("applied just now", 0, 0),
        ];
        for (case, applied_days_ago, releases) in rows {
            let applied_at = now() - Duration::from_secs(applied_days_ago * SECONDS_PER_DAY);
            let pending = guest.pending_security_advisories(Some(applied_at), now());
            let packages = guest
                .stream()
                .expect("Amazon Linux 2 publishes a stream")
                .packages
                .len() as u64;
            let expected = releases * packages;
            assert_eq!(
                pending.len() as u64,
                expected,
                "case {case:?}: expected {expected} pending advisories, got {}",
                pending.len()
            );
        }
    }

    /// RULE: a machine whose operating system publishes no advisory metadata through these
    /// managers has nothing pending at all, rather than a plausible wrong backlog.
    #[test]
    fn a_family_that_publishes_no_stream_has_nothing_pending() {
        // (the case, the os-release the machine publishes)
        let rows: &[(&str, Option<OsRelease>)] = &[
            ("a machine whose image publishes no release metadata", None),
            (
                "another distribution",
                Some(OsRelease {
                    id: "ubuntu".to_string(),
                    name: "Ubuntu".to_string(),
                    version_id: Some("22.04".to_string()),
                }),
            ),
            (
                "an Amazon Linux release this catalog holds no stream of",
                Some(OsRelease {
                    id: AMAZON_LINUX_ID.to_string(),
                    name: "Amazon Linux".to_string(),
                    version_id: Some("1999".to_string()),
                }),
            ),
            (
                "an Amazon Linux image whose name spelled no release",
                Some(OsRelease {
                    id: AMAZON_LINUX_ID.to_string(),
                    name: "Amazon Linux".to_string(),
                    version_id: None,
                }),
            ),
        ];
        for (case, os_release) in rows {
            let guest = GuestPackages {
                os_release: os_release.clone(),
                architecture: "x86_64".to_string(),
                built_at: Some(now() - Duration::from_secs(400 * SECONDS_PER_DAY)),
            };
            let pending = guest.pending_security_advisories(None, now());
            assert!(
                pending.is_empty(),
                "case {case:?}: expected nothing pending, got {pending:?}"
            );
        }
    }

    /// RULE: a later release's advisory carries a higher sequence number and ships a higher
    /// package build than the release before it, and each advisory names a package of the family's
    /// own stream built for the machine's architecture.
    #[test]
    fn a_later_advisory_carries_a_higher_sequence_and_build() {
        let mut guest = guest("2", 4 * RELEASE_INTERVAL_DAYS, now());
        guest.architecture = "arm64".to_string();
        let pending = guest.pending_security_advisories(None, now());
        assert!(
            pending.len() >= 2,
            "expected several pending advisories, got {pending:?}"
        );
        let mut previous: Option<&GuestSecurityAdvisory> = None;
        for advisory in &pending {
            assert!(
                advisory.id.starts_with("ALAS2-"),
                "case {:?}: expected an Amazon Linux 2 advisory id, got {:?}",
                advisory.package.name,
                advisory.id
            );
            assert_eq!(
                advisory.package.architecture, "aarch64",
                "case {:?}: expected the package tooling's name for this machine, got {:?}",
                advisory.package.name, advisory.package.architecture
            );
            assert!(
                advisory.package.release.ends_with(".amzn2"),
                "case {:?}: expected the family's distribution tag, got {:?}",
                advisory.package.name,
                advisory.package.release
            );
            if let Some(previous) = previous {
                assert!(
                    advisory.id > previous.id,
                    "case {:?}: expected an id above {:?}, got {:?}",
                    advisory.package.name,
                    previous.id,
                    advisory.id
                );
            }
            previous = Some(advisory);
        }
    }

    /// RULE: `check-update` reports ONE line per package an update is available for, carrying the
    /// newest build it would install, while the listing reports one line per advisory.
    #[test]
    fn check_update_lists_packages_and_the_listing_lists_advisories() {
        let guest = guest("2", 6 * RELEASE_INTERVAL_DAYS, now());
        let pending = guest.pending_security_advisories(None, now());
        let packages = guest
            .stream()
            .expect("Amazon Linux 2 publishes a stream")
            .packages
            .len();
        let lines = pending_update_lines(&pending);
        assert_eq!(
            lines.len(),
            packages,
            "expected one line per package with an update available, got {lines:?}"
        );
        assert!(
            pending.len() > lines.len(),
            "expected more advisories than packages, got {} advisories and {} lines",
            pending.len(),
            lines.len()
        );
        // The line of a package carries the NEWEST build, which is the last advisory for it.
        let newest = pending
            .iter()
            .rfind(|advisory| advisory.package.name == "kernel")
            .expect("the kernel has advisories pending");
        assert!(
            lines.iter().any(|line| line == &newest.pending_line()),
            "expected the newest kernel build {:?} among {lines:?}",
            newest.pending_line()
        );
        // ... and the listing renders the advisory itself.
        assert_eq!(
            newest.listed(),
            format!("{} important/Sec. {}", newest.id, newest.nevra()),
            "expected the advisory listing's own three columns, got {:?}",
            newest.listed()
        );
    }

    /// RULE: the summary counts the pending advisories by the severity they are rated at, and a
    /// guest with none pending reports that it has none.
    #[test]
    fn the_summary_counts_the_pending_advisories_by_severity() {
        let pending = guest("2", 2 * RELEASE_INTERVAL_DAYS, now())
            .pending_security_advisories(None, now());
        let summary = update_information_summary(&pending);
        assert_eq!(
            summary.first().map(String::as_str),
            Some(SUMMARY_WITH_UPDATES_AVAILABLE),
            "expected the heading of a guest with advisories pending, got {summary:?}"
        );
        assert!(
            summary
                .iter()
                .any(|line| line.contains(&format!("{} Security notice(s)", pending.len()))),
            "expected the total {} among {summary:?}",
            pending.len()
        );
        assert!(
            summary
                .iter()
                .any(|line| line.contains(&format!("{SEVERITY_IMPORTANT} Security notice(s)"))),
            "expected a count of the important advisories among {summary:?}"
        );
        assert!(
            update_information_summary(&[]).is_empty(),
            "expected a guest with nothing pending to summarise nothing"
        );
    }
}
