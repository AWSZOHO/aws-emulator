// SPDX-License-Identifier: CC0-1.0

//! What one instance's GUEST reports about the MACHINE it runs on: the kernel it runs, the name
//! it answers to and the INSTRUCTION SET of the processor it is on.
//!
//! # Why a guest needs this
//!
//! "The architecture of the instance" (`Instance$Architecture`) is the one property a program
//! inside the machine cannot afford to guess: a build pipeline asks the machine it is on which
//! instruction set it has before it fetches a toolchain, a package manager resolves a repository
//! by it, and an installer refuses a payload built for another. Every one of them asks the same
//! way — `uname -m`, `arch`, `getconf LONG_BIT` — so a guest that answers nothing leaves a
//! client with no way to tell a Graviton machine from an Intel one, however faithfully
//! `DescribeInstances` reports the architecture.
//!
//! # One derivation, two readers
//!
//! Every value here is read off the stored instance: its own architecture
//! ([`super::InstanceRecord::architecture`], which is what `DescribeInstances` reports), the
//! kernel release its image names ([`super::ComAmazonawsEc2Amazonec2State::image_kernel_release`])
//! and the private DNS name the init system set the host name to. So the guest's own `uname` and
//! the control plane cannot disagree about one instance, and nothing here is echoed from a
//! request or invented for a machine this emulator holds no architecture for.
//!
//! WHAT the kernel calls an instruction set is the kernel's own naming rather than the API's
//! ([`machine_name`]): the model's `arm64` is `aarch64` to a kernel, which is exactly the
//! difference a program inside the guest reads.
//!
//! # No processor, no host
//!
//! The programs below are PROGRAMS OF THE GUEST, performed by the same bounded, in-process shell
//! session the guest's own boot script runs in ([`super::guest_console`]): they start no process,
//! read no host path and report only what the stored instance says — never this host's own
//! machine. An invocation asking for a value nothing here holds answers as a command that could
//! not be run rather than a value nothing stands behind.

use ::service_common::posix_shell_session::{EnvironmentPrograms, ProgramFiles, ProgramOutcome};

use super::guest_console::GuestMachine;

/// The program a guest reports the machine it runs on with.
pub const SYSTEM_NAME_PROGRAM: &str = "uname";

/// The program that reports that machine's instruction set alone: "arch is equivalent to
/// `uname -m`" (`arch(1)`).
pub const ARCHITECTURE_PROGRAM: &str = "arch";

/// The program a guest reads a system configuration value with.
pub const CONFIGURATION_PROGRAM: &str = "getconf";

/// The configuration variable that names the WORD SIZE of the machine: `LONG_BIT`, "the number
/// of bits in a long" (`getconf(1)`/`sysconf`), which is what a script reads to tell a 64-bit
/// machine from a 32-bit one.
pub const WORD_SIZE_VARIABLE: &str = "LONG_BIT";

/// The status a program of this guest exits with when it did what it was asked.
const SUCCESS: i32 = 0;

/// The KERNEL every guest of this emulator runs, which is the kernel its console's own lines
/// report booting ([`super::guest_console`]) — the `uname -s` of every published Amazon EC2
/// image.
const KERNEL_NAME: &str = "Linux";

/// The operating system it reports (`uname -o`), which is the one a Linux kernel with the GNU
/// userland reports.
const OPERATING_SYSTEM: &str = "GNU/Linux";

/// The kernel BUILD this emulator's guests report (`uname -v`), as the text that follows the
/// release in the kernel's own version line.
///
/// CHOSEN, for the reason [`super::guest_console::DEFAULT_KERNEL_RELEASE`] is: no EC2 API
/// publishes a guest's kernel build, and this emulator runs no kernel. It is the one statement of
/// it, so the console's version line and the guest's own `uname -v` report one build.
const KERNEL_BUILD: &str = "#1 SMP PREEMPT_DYNAMIC";

/// The machine name the Linux kernel gives each instruction set an `Architecture` names, for the
/// ones a 64-bit machine runs.
///
/// `ArchitectureValues` is `i386`, `x86_64`, `arm64`, `x86_64_mac` and `arm64_mac`
/// (`smithy_query(query="shape", shape="ArchitectureValues")`). A kernel names the 64-bit x86
/// instruction set by that same `x86_64`, the 64-bit Arm one `aarch64`, and the 32-bit x86 one
/// `i686` — the machine a kernel reports on a processor of that line. The `_mac` members name the
/// same two instruction sets on Apple hardware, so they report the same machine.
const MACHINE_NAMES: &[(&str, &str)] = &[
    ("i386", "i686"),
    ("x86_64", "x86_64"),
    ("arm64", "aarch64"),
    ("x86_64_mac", "x86_64"),
    ("arm64_mac", "aarch64"),
];

/// The word size of a machine whose instruction set is a 32-bit one, and of every other, which
/// is what `LONG_BIT` reports.
const WORD_SIZE_32: i32 = 32;
const WORD_SIZE_64: i32 = 64;

/// The machine name the KERNEL inside a guest gives `architecture`
/// ([`MACHINE_NAMES`]) — and `architecture` itself for a value no member of that enum names,
/// which is what the instance record states and all this emulator knows about it.
#[must_use]
pub fn machine_name(architecture: &str) -> &str {
    MACHINE_NAMES
        .iter()
        .find(|(named, _)| *named == architecture)
        .map_or(architecture, |(_, machine)| *machine)
}

/// The WORD SIZE of that machine: 32 bits for the 32-bit x86 instruction set, which is the one
/// 32-bit member of the architectures above, and 64 for every other.
#[must_use]
pub fn word_size(architecture: &str) -> i32 {
    if machine_name(architecture) == "i686" {
        WORD_SIZE_32
    } else {
        WORD_SIZE_64
    }
}

/// The kernel VERSION one machine reports (`uname -v`): the build above and the instant the
/// machine was launched, which is the text the kernel's own version line carries after the
/// release ([`super::guest_console`] renders that line out of this).
#[must_use]
pub fn kernel_version(machine: &GuestMachine) -> String {
    format!(
        "{KERNEL_BUILD} {}",
        super::iso8601_utc(machine.launch_time)
    )
}

/// One FIELD of what `uname` reports, as the option that selects it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    /// `-s`: the kernel name, which is what an invocation selecting nothing writes.
    KernelName,
    /// `-n`: "the network node hostname".
    NodeName,
    /// `-r`: the kernel release.
    KernelRelease,
    /// `-v`: the kernel version.
    KernelVersion,
    /// `-m`: "the machine hardware name", which is the instruction set.
    Machine,
    /// `-p`: "the processor type".
    Processor,
    /// `-i`: "the hardware platform".
    Platform,
    /// `-o`: "the operating system".
    OperatingSystem,
}

/// The fields `uname -a` writes, in the order it writes them: "behave as though all of the
/// options -mnrsv were specified", with the three GNU fields after them.
const ALL_FIELDS: &[Field] = &[
    Field::KernelName,
    Field::NodeName,
    Field::KernelRelease,
    Field::KernelVersion,
    Field::Machine,
    Field::Processor,
    Field::Platform,
    Field::OperatingSystem,
];

impl Field {
    /// The field the option letter `letter` selects, or `None` for a letter no field here is
    /// written for.
    fn of_letter(letter: char) -> Option<Self> {
        match letter {
            's' => Some(Self::KernelName),
            'n' => Some(Self::NodeName),
            'r' => Some(Self::KernelRelease),
            'v' => Some(Self::KernelVersion),
            'm' => Some(Self::Machine),
            'p' => Some(Self::Processor),
            'i' => Some(Self::Platform),
            'o' => Some(Self::OperatingSystem),
            _ => None,
        }
    }

    /// What `machine` reports in this field.
    ///
    /// The processor type and the hardware platform are the machine's instruction set, which is
    /// what a published Amazon EC2 image reports for them.
    fn value(self, machine: &GuestMachine) -> String {
        match self {
            Self::KernelName => KERNEL_NAME.to_string(),
            Self::NodeName => machine.private_dns_name.clone(),
            Self::KernelRelease => machine.kernel_release.clone(),
            Self::KernelVersion => kernel_version(machine),
            Self::Machine | Self::Processor | Self::Platform => {
                machine_name(&machine.architecture).to_string()
            }
            Self::OperatingSystem => OPERATING_SYSTEM.to_string(),
        }
    }
}

/// The fields the invocation `arguments` asks for, in the order `uname` writes them — and `None`
/// for an invocation carrying an option this program is not given.
///
/// An invocation selecting no field at all writes the kernel name, which is what the utility
/// writes when it is given no option. Each field is written once however many times it was
/// selected, and `-a` selects every one of them.
fn selected_fields(arguments: &[String]) -> Option<Vec<Field>> {
    let mut selected: Vec<Field> = Vec::new();
    for argument in arguments {
        let letters = argument.strip_prefix('-').filter(|rest| !rest.is_empty())?;
        for letter in letters.chars() {
            if letter == 'a' {
                selected.extend(ALL_FIELDS);
                continue;
            }
            selected.push(Field::of_letter(letter)?);
        }
    }
    if selected.is_empty() {
        return Some(vec![Field::KernelName]);
    }
    // The fields are written in the utility's own order, each one once.
    let mut written: Vec<Field> = ALL_FIELDS
        .iter()
        .copied()
        .filter(|field| selected.contains(field))
        .collect();
    written.dedup();
    Some(written)
}

/// The programs a guest reports the machine it runs on with, for a session that runs a program of
/// that guest.
///
/// Every machine has them: every instance has an architecture and a kernel, so there is no
/// machine here whose guest cannot say what it is.
#[must_use]
pub fn system_programs(machine: &GuestMachine) -> Box<dyn EnvironmentPrograms> {
    Box::new(SystemPrograms {
        machine: machine.clone(),
    })
}

/// The system-identity programs of one machine's guest.
///
/// Holds that machine and nothing else — no store guard, no engine and no host handle is
/// reachable from a program.
#[derive(Debug)]
struct SystemPrograms {
    /// The machine these programs report, read once when the programs were installed.
    machine: GuestMachine,
}

impl EnvironmentPrograms for SystemPrograms {
    /// `uname` writes the fields its options select, `arch` writes the machine's instruction set
    /// and `getconf LONG_BIT` writes its word size.
    ///
    /// A program named by its absolute path is the same program, as a shell resolving a name on
    /// `PATH` finds. An invocation carrying an option or a variable these programs are not given
    /// answers `None` — a form this guest performs nothing of — rather than a value that would
    /// not be the answer to what was asked.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let _ = files;
        let name = name.rsplit('/').next().unwrap_or(name);
        let written = match name {
            SYSTEM_NAME_PROGRAM => selected_fields(arguments)?
                .into_iter()
                .map(|field| field.value(&self.machine))
                .collect::<Vec<String>>()
                .join(" "),
            ARCHITECTURE_PROGRAM => {
                if !arguments.is_empty() {
                    return None;
                }
                machine_name(&self.machine.architecture).to_string()
            }
            CONFIGURATION_PROGRAM => {
                let [variable] = arguments else {
                    return None;
                };
                if variable != WORD_SIZE_VARIABLE {
                    return None;
                }
                word_size(&self.machine.architecture).to_string()
            }
            _ => return None,
        };
        Some(ProgramOutcome {
            status: SUCCESS,
            output: vec![written],
        })
    }

    /// The three programs this guest HAS, answered without performing anything (see
    /// [`::service_common::posix_shell_session::EnvironmentPrograms::provides`]): a program
    /// running inside the guest starts them as children of its own, and a child is a command
    /// SEARCH before it is a run.
    fn provides(&self, name: &str) -> bool {
        let name = ::service_common::posix_shell_session::command_base_name(name);
        matches!(
            name,
            SYSTEM_NAME_PROGRAM | ARCHITECTURE_PROGRAM | CONFIGURATION_PROGRAM
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree that holds nothing: the programs here reach no file, so what they answer cannot
    /// depend on one.
    struct NoFiles;

    impl ProgramFiles for NoFiles {
        fn read(&self, _path: &str) -> Option<String> {
            None
        }

        fn write(&mut self, _path: &str, _contents: &str) -> bool {
            false
        }

        fn remove(&mut self, _path: &str) -> bool {
            false
        }
    }

    /// A machine of the shape a launch stores, on `architecture`.
    fn machine(architecture: &str) -> GuestMachine {
        GuestMachine {
            instance_id: "i-0123456789abcdef0".to_string(),
            instance_type: "t4g.micro".to_string(),
            image_id: Some("ami-0123456789abcdef0".to_string()),
            architecture: architecture.to_string(),
            availability_zone: "us-west-2a".to_string(),
            private_ip: "10.0.0.5".to_string(),
            private_dns_name: "ip-10-0-0-5.us-west-2.compute.internal".to_string(),
            public_ip: None,
            launch_time: ::std::time::SystemTime::UNIX_EPOCH,
            kernel_release: "6.1.0".to_string(),
            os_release: None,
            root_device: None,
            processor: None,
            cpu: None,
            kernel_id: None,
            ramdisk_id: None,
            metadata_endpoint_enabled: true,
            metadata_token_required: false,
            instance_profile: None,
            block_devices: Vec::new(),
            // A machine whose guest presents the one device every machine has, this slice not
            // being about its interfaces.
            network_devices: vec![crate::state::GuestNetworkDevice::loopback()],
            managed_ssh_keys: Vec::new(),
            user_data: None,
            placement_group_name: None,
            placement_partition_number: None,
            instance_lifecycle: crate::state::INSTANCE_LIFECYCLE_ON_DEMAND.to_string(),
        }
    }

    /// RULE: the machine a guest reports is the KERNEL's name for the instruction set its
    /// instance's architecture names, and its word size follows from the same reading — over
    /// every member of that architecture enum and a value outside it.
    #[test]
    fn the_machine_reported_is_the_kernels_name_for_the_instances_architecture() {
        // Every member of `ArchitectureValues` (smithy_query(query="shape",
        // shape="ArchitectureValues")), and a value no member names.
        // (case, the architecture, the machine, the word size)
        let rows = [
            ("the 64-bit x86 instruction set", "x86_64", "x86_64", 64),
            ("the 64-bit Arm instruction set", "arm64", "aarch64", 64),
            ("the 32-bit x86 instruction set", "i386", "i686", 32),
            ("that x86 set on Apple hardware", "x86_64_mac", "x86_64", 64),
            ("that Arm set on Apple hardware", "arm64_mac", "aarch64", 64),
            ("an architecture no member names", "riscv64", "riscv64", 64),
        ];
        for (case, architecture, expected, bits) in rows {
            assert_eq!(
                machine_name(architecture),
                expected,
                "case {case:?}: expected the machine {expected:?}, got {:?}",
                machine_name(architecture)
            );
            assert_eq!(
                word_size(architecture),
                bits,
                "case {case:?}: expected {bits} bits, got {}",
                word_size(architecture)
            );
            let programs = system_programs(&machine(architecture));
            let mut files = NoFiles;
            for (program, arguments, answer) in [
                (SYSTEM_NAME_PROGRAM, vec!["-m".to_string()], expected),
                (ARCHITECTURE_PROGRAM, Vec::new(), expected),
            ] {
                let outcome = programs
                    .run(program, &arguments, &mut files)
                    .unwrap_or_else(|| panic!("case {case:?}: expected {program} to run"));
                assert_eq!(
                    outcome.output,
                    vec![answer.to_string()],
                    "case {case:?}: expected {program} to write {answer:?}, got {:?}",
                    outcome.output
                );
            }
            let outcome = programs
                .run(
                    CONFIGURATION_PROGRAM,
                    &[WORD_SIZE_VARIABLE.to_string()],
                    &mut files,
                )
                .unwrap_or_else(|| panic!("case {case:?}: expected the word size to be read"));
            assert_eq!(
                outcome.output,
                vec![bits.to_string()],
                "case {case:?}: expected the word size {bits}, got {:?}",
                outcome.output
            );
        }
    }

    /// RULE: each option of `uname` selects the field it names, out of the machine the instance
    /// record holds, and an invocation selecting none writes the kernel name; an option no field
    /// is written for is a form this guest performs nothing of.
    #[test]
    fn each_option_selects_the_field_it_names() {
        let machine = machine("arm64");
        let programs = system_programs(&machine);
        let mut files = NoFiles;
        let run = |arguments: &[&str], files: &mut NoFiles| {
            let words: Vec<String> = arguments.iter().map(|word| (*word).to_string()).collect();
            programs
                .run(SYSTEM_NAME_PROGRAM, &words, files)
                .map(|outcome| outcome.output.join("\n"))
        };
        // (case, the options, what it writes)
        let rows: [(&str, &[&str], String); 7] = [
            ("no option at all", &[], KERNEL_NAME.to_string()),
            ("the kernel name", &["-s"], KERNEL_NAME.to_string()),
            (
                "the node name",
                &["-n"],
                machine.private_dns_name.clone(),
            ),
            (
                "the kernel release",
                &["-r"],
                machine.kernel_release.clone(),
            ),
            ("the kernel version", &["-v"], kernel_version(&machine)),
            (
                "several options in one word",
                &["-sm"],
                format!("{KERNEL_NAME} aarch64"),
            ),
            (
                "every field",
                &["-a"],
                format!(
                    "{KERNEL_NAME} {} {} {} aarch64 aarch64 aarch64 {OPERATING_SYSTEM}",
                    machine.private_dns_name,
                    machine.kernel_release,
                    kernel_version(&machine),
                ),
            ),
        ];
        for (case, options, expected) in rows {
            let written = run(options, &mut files);
            assert_eq!(
                written.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
        }
        for (case, options) in [
            ("an option no field is written for", &["-z"][..]),
            ("an operand rather than an option", &["now"][..]),
        ] {
            let written = run(options, &mut files);
            assert!(
                written.is_none(),
                "case {case:?}: expected a form this guest performs nothing of, got {written:?}"
            );
        }
    }
}
