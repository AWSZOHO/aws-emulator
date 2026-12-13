// SPDX-License-Identifier: CC0-1.0

//! The OPERATING SYSTEM RELEASE METADATA of a machine's guest: the `os-release` file a Linux
//! guest publishes about itself, and the release a Windows guest reports instead.
//!
//! # Why it is shared
//!
//! One fact, read by two components. The service that owns the MACHINE publishes the file
//! itself into the guest's own filesystem, because `/etc/os-release` is a file of that
//! machine's storage and "`. /etc/os-release`" is how every script inside a guest asks which
//! distribution it is on. The service that keeps a NODE's inventory reports the same file's
//! `NAME` and `VERSION_ID` as the platform of that node, because the agent inside the guest
//! reads them out of exactly that file. So the catalog lives here, once: the two cannot
//! disagree about the operating system of one machine.
//!
//! # Where the values come from
//!
//! An image's contents are not modelled by any API, so the one record that says which
//! operating system a guest holds is the IMAGE it was launched from — and the published name
//! of an image states its family and, for most families, its release. What each family's own
//! `os-release` file carries is published by that distribution rather than derived here
//! ([`LINUX_FAMILIES`]), in the format the os-release specification states: newline-separated
//! `KEY=value` lines, the values quoted, `ID` the lower-case identifier of the distribution
//! and `VERSION_ID` the release of it.
//!
//! An image whose name names no family below has no release metadata at all — a guest of it
//! publishes no such file and a node of it reports no platform — rather than a plausible wrong
//! one; and a family whose release the name does not spell carries the family's identity
//! without a version.

/// The path a Linux guest publishes its own release metadata at: the os-release file "the
/// operating system identification file", which `/usr/lib/os-release` is the vendor copy of.
pub const OS_RELEASE_PATH: &str = "/etc/os-release";

/// What one guest's operating system says about itself, as its own os-release file carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsRelease {
    /// `ID`: "a lower-case string identifying the operating system" (`amzn`, `ubuntu`).
    pub id: String,
    /// `NAME`: the operating system's name without a version.
    pub name: String,
    /// `VERSION_ID`: the release of it, or `None` for an image whose name spells no release of
    /// its family.
    pub version_id: Option<String>,
}

impl OsRelease {
    /// The CONTENTS of the os-release file this release metadata is published in: the keys in
    /// the order the published files of these distributions carry them, each value quoted the
    /// way they quote it, so a script that SOURCES the file reads the bare value and one that
    /// greps a line reads the line the real file carries.
    ///
    /// A release nothing spelled writes no `VERSION` and no `VERSION_ID` line — a key a
    /// distribution has no value for is absent from its own file rather than empty — and the
    /// `PRETTY_NAME` of such a guest is the family's name alone.
    #[must_use]
    pub fn file_contents(&self) -> String {
        let mut file = format!("NAME=\"{}\"\n", self.name);
        if let Some(version_id) = self.version_id.as_deref() {
            file.push_str(&format!("VERSION=\"{version_id}\"\n"));
        }
        file.push_str(&format!("ID=\"{}\"\n", self.id));
        if let Some(version_id) = self.version_id.as_deref() {
            file.push_str(&format!("VERSION_ID=\"{version_id}\"\n"));
        }
        file.push_str(&format!("PRETTY_NAME=\"{}\"\n", self.pretty_name()));
        file
    }

    /// `PRETTY_NAME`: "a pretty operating system name in a format suitable for presentation",
    /// which these distributions write as the name followed by the release — and as the name
    /// alone for one that carries no release.
    #[must_use]
    pub fn pretty_name(&self) -> String {
        match self.version_id.as_deref() {
            Some(version_id) => format!("{} {version_id}", self.name),
            None => self.name.clone(),
        }
    }
}

/// Where the release a family's guest reports comes from.
#[derive(Debug, Clone, Copy)]
enum Release {
    /// The family is one release, whose version its images' names do not vary: Amazon Linux
    /// 2's os-release carries `VERSION_ID="2"` whichever build an instance was launched from.
    Published(&'static str),
    /// The release is the first version the image NAME spells, kept to that many
    /// dot-separated components — the form that family's own `VERSION_ID` carries
    /// (`RHEL-9.6.0_HVM-…` is `9.6`).
    InImage(usize),
    /// The release is the major version and service pack a SUSE image name spells
    /// (`suse-sles-15-sp7-…`), which SUSE's `VERSION_ID` joins with a dot (`15.7`).
    ServicePack,
}

/// One operating-system family an image name names.
#[derive(Debug)]
struct GuestFamily {
    /// The prefix an image name of this family carries, compared case-insensitively — the
    /// longest matching prefix wins, so `amzn2` is not read as `amzn`.
    image_name_prefix: &'static str,
    /// The `ID` this family's os-release file carries.
    id: &'static str,
    /// The `NAME` it carries, which is also what a node of this family reports as its platform
    /// name.
    name: &'static str,
    /// Where its guests' `VERSION_ID` comes from.
    release: Release,
}

/// The Linux families an image name can name, each with the `ID`, `NAME` and `VERSION_ID` its
/// own os-release file carries.
///
/// The Amazon Linux rows are the families whose images this emulator publishes; the rows after
/// them are the distributions AWS publishes beside them and the ones a client registers an
/// image of its own under, named as those projects publish their images. Amazon Linux's own
/// os-release renamed itself after its first family — `NAME="Amazon Linux AMI"` with
/// `VERSION_ID="2018.03"` on the original, `NAME="Amazon Linux"` with the bare family number
/// on every release since — while its `ID` has been `amzn` throughout.
///
/// Each prefix carries the segment that identifies the FAMILY, not only its first word, so an
/// image of another kind published under the same first word — Amazon's macOS images, whose
/// names open `amzn-ec2-macos-` — names no family here and reports no release metadata at all
/// rather than a plausible wrong one.
const LINUX_FAMILIES: &[GuestFamily] = &[
    GuestFamily {
        image_name_prefix: "al2023-ami",
        id: "amzn",
        name: "Amazon Linux",
        release: Release::Published("2023"),
    },
    GuestFamily {
        image_name_prefix: "al2027-preview-ami",
        id: "amzn",
        name: "Amazon Linux",
        release: Release::Published("2027"),
    },
    GuestFamily {
        image_name_prefix: "amzn2-ami",
        id: "amzn",
        name: "Amazon Linux",
        release: Release::Published("2"),
    },
    GuestFamily {
        image_name_prefix: "amzn-ami",
        id: "amzn",
        name: "Amazon Linux AMI",
        release: Release::Published("2018.03"),
    },
    GuestFamily {
        image_name_prefix: "rhel",
        id: "rhel",
        name: "Red Hat Enterprise Linux",
        release: Release::InImage(2),
    },
    GuestFamily {
        image_name_prefix: "suse-sles",
        id: "sles",
        name: "SLES",
        release: Release::ServicePack,
    },
    GuestFamily {
        image_name_prefix: "ubuntu",
        id: "ubuntu",
        name: "Ubuntu",
        release: Release::InImage(2),
    },
    GuestFamily {
        image_name_prefix: "debian",
        id: "debian",
        name: "Debian GNU/Linux",
        release: Release::InImage(1),
    },
    GuestFamily {
        image_name_prefix: "centos",
        id: "centos",
        name: "CentOS Linux",
        release: Release::InImage(1),
    },
    GuestFamily {
        image_name_prefix: "rocky",
        id: "rocky",
        name: "Rocky Linux",
        release: Release::InImage(2),
    },
    GuestFamily {
        image_name_prefix: "almalinux",
        id: "almalinux",
        name: "AlmaLinux",
        release: Release::InImage(2),
    },
];

/// The token a Windows Server image name carries after `Windows_Server-`, and what a guest
/// launched from a base image of that release reports: the edition those images run, and the
/// NT version Microsoft publishes for the release ("Windows Server release information",
/// Microsoft Learn).
///
/// The releases are the ones AWS publishes an `ami-windows-latest` image of, and the base
/// images of each are the Datacenter edition.
const WINDOWS_RELEASES: &[(&str, &str, &str)] = &[
    (
        "2025",
        "Microsoft Windows Server 2025 Datacenter",
        "10.0.26100",
    ),
    (
        "2022",
        "Microsoft Windows Server 2022 Datacenter",
        "10.0.20348",
    ),
    (
        "2019",
        "Microsoft Windows Server 2019 Datacenter",
        "10.0.17763",
    ),
    (
        "2016",
        "Microsoft Windows Server 2016 Datacenter",
        "10.0.14393",
    ),
    (
        "2012-r2",
        "Microsoft Windows Server 2012 R2 Datacenter",
        "6.3.9600",
    ),
    (
        "2012",
        "Microsoft Windows Server 2012 Datacenter",
        "6.2.9200",
    ),
];

/// How a Windows Server image name introduces the release it is a build of.
const WINDOWS_NAME_PREFIX: &str = "windows_server-";

/// The token a SUSE image name carries for the variant built for SAP workloads, which stands
/// between the family and the release.
const SUSE_SAP_VARIANT: &str = "-sap";

/// The characters an image name separates its segments with, which is what makes a segment a
/// version rather than a run of digits inside a word (`gp3`, `x86_64`, `ec2`).
const NAME_SEPARATORS: &[char] = &['-', '_', '/', ' '];

/// How many digits the first component of a release may carry: a published release numbers its
/// family (`9`, `24`, `2023`), while the longer run of digits a name carries is the `YYYYMMDD`
/// build date of that build — which is not a version of anything, so a name that spells only
/// one reports no version at all.
const MAX_RELEASE_COMPONENT_DIGITS: usize = 4;

/// The release metadata the LINUX guest of a machine launched from the image named `image_name`
/// publishes — or `None` for an image whose name names no family this reads, which includes
/// every image published under no name at all.
#[must_use]
pub fn linux_os_release(image_name: &str) -> Option<OsRelease> {
    let image_name = image_name.to_ascii_lowercase();
    let family = LINUX_FAMILIES
        .iter()
        .filter(|family| image_name.starts_with(family.image_name_prefix))
        .max_by_key(|family| family.image_name_prefix.len())?;
    Some(OsRelease {
        id: family.id.to_string(),
        name: family.name.to_string(),
        version_id: match family.release {
            Release::Published(version) => Some(version.to_string()),
            Release::InImage(components) => release_in_name(&image_name, components),
            Release::ServicePack => service_pack_release(&image_name),
        },
    })
}

/// What the WINDOWS guest of a machine launched from the image named `image_name` reports
/// instead of an os-release file: the edition of Windows Server those images run and the NT
/// version of it, read off the release its name carries — the longest release token the name
/// introduces, so `2012-r2` is not read as `2012`.
///
/// `None` for an image whose name names no Windows Server release.
#[must_use]
pub fn windows_release(image_name: &str) -> Option<OsRelease> {
    let image_name = image_name.to_ascii_lowercase();
    let (_, name, nt_version) = WINDOWS_RELEASES
        .iter()
        .filter(|(token, _, _)| image_name.contains(&format!("{WINDOWS_NAME_PREFIX}{token}")))
        .max_by_key(|(token, _, _)| token.len())?;
    Some(OsRelease {
        // Windows publishes no os-release file, so the identifier is the one the systemd
        // os-release specification reserves for it, which is what a reader of that file on a
        // Windows machine is given.
        id: "windows".to_string(),
        name: (*name).to_string(),
        version_id: Some((*nt_version).to_string()),
    })
}

/// The release `image_name` spells, kept to its first `components` dot-separated parts, or
/// `None` when the name spells none.
///
/// A release is a whole SEGMENT of the name ([`NAME_SEPARATORS`]) made of digits and dots, so
/// the digits inside a word — the `3` of `gp3`, the `2` of `ec2`, the `86` of `x86_64` — are
/// not read as one, and its first component is a family number rather than a build date
/// ([`MAX_RELEASE_COMPONENT_DIGITS`]).
fn release_in_name(image_name: &str, components: usize) -> Option<String> {
    image_name
        .split(NAME_SEPARATORS)
        .filter(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|character| character.is_ascii_digit() || character == '.')
        })
        .map(|segment| {
            segment
                .split('.')
                .filter(|part| !part.is_empty())
                .collect::<Vec<&str>>()
        })
        .find(|parts| {
            parts.len() >= components
                && parts
                    .first()
                    .is_some_and(|major| major.len() <= MAX_RELEASE_COMPONENT_DIGITS)
        })
        .map(|parts| {
            parts
                .into_iter()
                .take(components)
                .collect::<Vec<&str>>()
                .join(".")
        })
}

/// The release a SUSE image name spells, in the form SUSE's own `VERSION_ID` carries: the
/// major version and the service pack, joined with a dot (`15-sp7` is `15.7`, `16-0` is
/// `16.0`).
///
/// The release is the part of the name between the family — with the workload variant a build
/// is of, which follows it — and the `v<build date>` every build of that family carries.
fn service_pack_release(image_name: &str) -> Option<String> {
    let rest = image_name.strip_prefix("suse-sles")?;
    let rest = rest.strip_prefix(SUSE_SAP_VARIANT).unwrap_or(rest);
    let release = rest.strip_prefix('-')?;
    let release = release.split("-v").next()?;
    let mut parts = release.split('-');
    let major = parts.next().filter(|major| !major.is_empty())?;
    let service_pack = parts.next().unwrap_or("0");
    let service_pack = service_pack.trim_start_matches("sp");
    (!service_pack.is_empty()).then(|| format!("{major}.{service_pack}"))
}

#[cfg(test)]
mod tests {
    use super::{linux_os_release, windows_release, OsRelease};

    /// What one row expects a family to publish: its `ID`, its `NAME` and its `VERSION_ID`,
    /// where it carries one.
    type ExpectedRelease = (&'static str, &'static str, Option<&'static str>);

    /// One row of the Linux table: what the case is, the image name it reads, and what that
    /// name's family publishes — `None` for a name of no family at all.
    type FamilyRow = (&'static str, &'static str, Option<ExpectedRelease>);

    /// One row of the Windows table: what the case is, the image name, and the edition and NT
    /// version a guest of it reports.
    type WindowsRow = (&'static str, &'static str, Option<(&'static str, &'static str)>);

    /// RULE: the release metadata a guest publishes is the one its image's FAMILY publishes,
    /// with the release that family's own `VERSION_ID` carries — read off the image name
    /// whichever form that family's names are written in.
    ///
    /// The rows span what the rule generalises over: which family the name opens with, whether
    /// the release is published by the family or spelled in the name, how many components of a
    /// spelled release the family's `VERSION_ID` keeps, a name whose longest run of digits is a
    /// build date rather than a version, and a name of no family at all.
    #[test]
    fn a_guests_release_metadata_is_read_off_its_images_family() {
        let rows: &[FamilyRow] = &[
            (
                "the current Amazon Linux family",
                "al2023-ami-kernel-6.1-x86_64",
                Some(("amzn", "Amazon Linux", Some("2023"))),
            ),
            (
                "the previous family, whose prefix shares a first word with the original",
                "amzn2-ami-kernel-5.10-hvm-2.0.20241113.1-x86_64-gp2",
                Some(("amzn", "Amazon Linux", Some("2"))),
            ),
            (
                "the original family, which named itself differently",
                "amzn-ami-hvm-2018.03.0.20230719.0-x86_64-gp2",
                Some(("amzn", "Amazon Linux AMI", Some("2018.03"))),
            ),
            (
                "a release spelled in the name, kept to two components",
                "RHEL-9.6.0_HVM-20250514-x86_64-0-Hourly2-GP3",
                Some(("rhel", "Red Hat Enterprise Linux", Some("9.6"))),
            ),
            (
                "a service pack joined with a dot",
                "suse-sles-15-sp7-v20250612-hvm-ssd-x86_64",
                Some(("sles", "SLES", Some("15.7"))),
            ),
            (
                "the SAP variant of the same family",
                "suse-sles-sap-16-0-v20251104-hvm-ssd-arm64",
                Some(("sles", "SLES", Some("16.0"))),
            ),
            (
                "a release spelled with two components",
                "ubuntu/images/hvm-ssd-gp3/ubuntu-noble-24.04-amd64-server-20250610",
                Some(("ubuntu", "Ubuntu", Some("24.04"))),
            ),
            (
                "a family whose VERSION_ID is the major version alone",
                "debian-12-amd64-20250530-2128",
                Some(("debian", "Debian GNU/Linux", Some("12"))),
            ),
            (
                "a name whose only run of digits is a build date",
                "ubuntu/images/hvm-ssd/ubuntu-jammy-server-20250610",
                Some(("ubuntu", "Ubuntu", None)),
            ),
            (
                "an image of another kind published under the same first word",
                "amzn-ec2-macos-14.6-20250101-x86_64",
                None,
            ),
            ("an image of no family this reads", "my-own-image", None),
        ];
        for (case, image_name, expected) in rows {
            let read = linux_os_release(image_name);
            let expected = expected.map(|(id, name, version_id)| OsRelease {
                id: id.to_string(),
                name: name.to_string(),
                version_id: version_id.map(str::to_string),
            });
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} for {image_name:?}, got {read:?}"
            );
        }
    }

    /// RULE: the file a Linux guest publishes is the os-release format — `KEY="value"` lines
    /// carrying the family's `ID`, `NAME` and `VERSION_ID` — so a script that sources it reads
    /// the bare values, and a release nothing spelled writes no version line at all.
    #[test]
    fn the_published_file_is_the_os_release_format() {
        let read = linux_os_release("amzn2-ami-kernel-5.10-hvm-2.0.20241113.1-x86_64-gp2")
            .expect("the published Amazon Linux 2 name names its family");
        assert_eq!(
            read.file_contents(),
            "NAME=\"Amazon Linux\"\nVERSION=\"2\"\nID=\"amzn\"\nVERSION_ID=\"2\"\n\
             PRETTY_NAME=\"Amazon Linux 2\"\n",
            "case \"a family with a published release\": got {:?}",
            read.file_contents()
        );
        let unversioned = OsRelease {
            id: "ubuntu".to_string(),
            name: "Ubuntu".to_string(),
            version_id: None,
        };
        assert_eq!(
            unversioned.file_contents(),
            "NAME=\"Ubuntu\"\nID=\"ubuntu\"\nPRETTY_NAME=\"Ubuntu\"\n",
            "case \"a family whose release the name does not spell\": got {:?}",
            unversioned.file_contents()
        );
    }

    /// RULE: a Windows guest reports the edition its image is a build of and the NT version
    /// Microsoft publishes for that release, with the longest release token the name
    /// introduces winning.
    #[test]
    fn a_windows_guest_reports_its_release_and_nt_version() {
        let rows: &[WindowsRow] = &[
            (
                "the current release",
                "Windows_Server-2025-English-Full-Base-2025-11-12",
                Some(("Microsoft Windows Server 2025 Datacenter", "10.0.26100")),
            ),
            (
                "a release whose token extends another's",
                "Windows_Server-2012-R2_RTM-English-64Bit-Base-2023-01-11",
                Some(("Microsoft Windows Server 2012 R2 Datacenter", "6.3.9600")),
            ),
            ("a Linux image", "al2023-ami-kernel-6.1-x86_64", None),
        ];
        for (case, image_name, expected) in rows {
            let read = windows_release(image_name);
            let reported = read
                .as_ref()
                .map(|release| (release.name.as_str(), release.version_id.as_deref()));
            let expected = expected.map(|(name, nt_version)| (name, Some(nt_version)));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?} for {image_name:?}, got {reported:?}"
            );
        }
    }
}
