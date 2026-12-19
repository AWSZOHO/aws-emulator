// SPDX-License-Identifier: CC0-1.0

//! The MACHINE a container's process runs on, as that process itself reads it: the instruction
//! set of the capacity its task was placed on, and the two programs a program inside the
//! container asks for it with.
//!
//! # The rule this module implements
//!
//! `RuntimePlatform$cpuArchitecture` is "the CPU architecture" a task definition's containers
//! run on, and a placement resolves it once for the task it places
//! ([`task_cpu_architecture`], reported as that task's `ecs.cpu-architecture` attribute). A
//! container of such a task runs ON that architecture, so the process inside it reads it the way
//! every process reads the machine it is on — `uname -m`, and the `arch` that is that field
//! alone — and what the kernel names there is the KERNEL's own name for the instruction set
//! rather than the API's: the model's `ARM64` is `aarch64` to a kernel, which is exactly the
//! difference a program inside the container reads. That naming is this workspace's one reading
//! of it ([`::service_com_amazonaws_ec2_amazonec2::state::guest_uname::machine_name`], which
//! names the machine of every architecture an emulated guest runs on), and the reading of the
//! command line itself — which field each option selects, and the order the selected ones are
//! written in — is the workspace's one reading of that utility
//! ([`::service_common::posix_shell_system_identity`]).
//!
//! Every value is read off the TASK's own record, so a client's `DescribeTasks` and the program
//! inside the container cannot disagree about the architecture it got.
//!
//! # What such a container does NOT report
//!
//! A container shares the KERNEL of the capacity its task runs on, and this emulator holds no
//! kernel: so the release and the version fields of that utility carry no value here, and an
//! invocation selecting one of them — `uname -r`, `uname -v`, the `uname -a` that selects every
//! field — is a command this session did not run rather than a release nothing stands behind
//! (the fail-closed default [`super::container_shell`] states). The kernel NAME and the
//! operating system are the ones every Linux container of this emulator runs
//! ([`KERNEL_NAME`], [`OPERATING_SYSTEM`]); a task whose platform family names Windows runs no
//! such kernel, so its containers provide neither program at all.

use ::service_common::posix_shell_system_identity::{self, SystemField};

use super::*;

/// The KERNEL a Linux container of this emulator runs on, which is the `uname -s` of every
/// Amazon ECS container of a task on the Linux platform family.
pub const KERNEL_NAME: &str = "Linux";

/// The operating system such a container reports (`uname -o`), which is the one a Linux kernel
/// with the GNU userland reports.
pub const OPERATING_SYSTEM: &str = "GNU/Linux";

/// How the `platformFamily` of a task that runs on WINDOWS begins
/// (`OSFamily`: `WINDOWS_SERVER_2019_FULL` and the rest of that family), which is the one
/// platform whose containers run no Linux kernel.
const WINDOWS_PLATFORM_FAMILY_PREFIX: &str = "WINDOWS";

/// The machine ONE container's process runs on, as the task's placement resolved it.
///
/// Held beside the other facts about that process ([`ContainerProcess`]) rather than in the
/// session's variables: it is what the machine IS, not environment a program can change.
#[derive(Debug, Default, Clone)]
pub struct ContainerMachine {
    /// The `CPUArchitecture` the task's placement resolved
    /// ([`TaskRecord::cpu_architecture`]) — empty for a session built from no task at all,
    /// which reports no machine.
    cpu_architecture: String,
    /// Whether the task runs on the WINDOWS platform family, whose containers run no Linux
    /// kernel and so provide neither of these programs.
    windows: bool,
}

impl ContainerMachine {
    /// The machine the containers of `task` run on: the architecture its placement resolved,
    /// and whether that placement is on the Windows platform family.
    pub(super) fn of(task: &TaskRecord) -> Self {
        Self {
            cpu_architecture: task.cpu_architecture.clone(),
            windows: task
                .platform_family
                .as_deref()
                .is_some_and(|family| {
                    family
                        .to_ascii_uppercase()
                        .starts_with(WINDOWS_PLATFORM_FAMILY_PREFIX)
                }),
        }
    }

    /// The machine name the KERNEL inside such a container gives that architecture, and `None`
    /// for a session this store resolved no architecture for.
    fn machine(&self) -> Option<String> {
        if self.cpu_architecture.is_empty() {
            return None;
        }
        // The kernel's naming of the architecture, taken through the one reading of it this
        // workspace keeps: the API spells the value in upper case (`ARM64`) and an emulated
        // guest's architecture in lower (`arm64`), which is the spelling that reading names.
        Some(
            ::service_com_amazonaws_ec2_amazonec2::state::guest_uname::machine_name(
                &cpu_architecture_display(&self.cpu_architecture),
            )
            .to_string(),
        )
    }

    /// What this container's process reports in ONE field of what `uname` writes, and `None`
    /// for a field it holds no value for (see the module docs).
    ///
    /// `node_name` is the name the container answers to — the hostname its runtime gave it
    /// ([`super::container_runtime::HOSTNAME_VARIABLE`]) — and `None` for a container nothing
    /// gave one, whose node name is then no value of this emulator's either.
    fn field(&self, field: SystemField, node_name: Option<&str>) -> Option<String> {
        match field {
            SystemField::KernelName => Some(KERNEL_NAME.to_string()),
            SystemField::OperatingSystem => Some(OPERATING_SYSTEM.to_string()),
            SystemField::NodeName => node_name.map(str::to_string),
            // The processor type and the hardware platform are the machine's instruction set,
            // which is what a Linux userland reports for them.
            SystemField::Machine | SystemField::Processor | SystemField::Platform => self.machine(),
            // The kernel is the capacity's, and this emulator holds no kernel.
            SystemField::KernelRelease | SystemField::KernelVersion => None,
        }
    }

    /// The LINE the program `name` writes inside this container, or `None` for an invocation it
    /// performs nothing of — one naming a field this machine holds no value for, an option no
    /// field is written for, or either program in a container that runs no Linux kernel.
    ///
    /// `uname` writes the fields its options select and `arch` "is equivalent to `uname -m`",
    /// so the second answers the machine field alone and takes no argument.
    pub(super) fn written(
        &self,
        name: &str,
        arguments: &[String],
        node_name: Option<&str>,
    ) -> Option<String> {
        if self.windows {
            return None;
        }
        match name {
            posix_shell_system_identity::SYSTEM_NAME_PROGRAM => {
                posix_shell_system_identity::written_fields(arguments, &|field| {
                    self.field(field, node_name)
                })
            }
            posix_shell_system_identity::ARCHITECTURE_PROGRAM => {
                arguments.is_empty().then(|| self.machine())?
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The machine of a task placed on `architecture`, on the platform family `family`.
    fn machine(architecture: &str, family: Option<&str>) -> ContainerMachine {
        ContainerMachine {
            cpu_architecture: architecture.to_string(),
            windows: family.is_some_and(|family| family.starts_with(WINDOWS_PLATFORM_FAMILY_PREFIX)),
        }
    }

    /// RULE: the machine a container's own process reads is the KERNEL's name for the
    /// `CPUArchitecture` its task was placed on — over every member of that enum — and the same
    /// value is what the program that writes the machine field alone writes.
    #[test]
    fn the_machine_a_container_reports_is_its_tasks_architecture() {
        // Every member of `CPUArchitecture` (`smithy_query(query="shape",
        // shape="CPUArchitecture")` = ARM64 | X86_64), and a value no member names.
        // (case, the architecture, the machine its process reads)
        let rows = [
            ("the 64-bit Arm architecture", "ARM64", Some("aarch64")),
            ("the x86 64-bit architecture", "X86_64", Some("x86_64")),
            ("an architecture no member names", "RISCV64", Some("riscv64")),
            ("a task this store resolved none for", "", None),
        ];
        for (case, architecture, expected) in rows {
            let held = machine(architecture, None);
            for program in [
                posix_shell_system_identity::SYSTEM_NAME_PROGRAM,
                posix_shell_system_identity::ARCHITECTURE_PROGRAM,
            ] {
                let arguments: Vec<String> =
                    if program == posix_shell_system_identity::SYSTEM_NAME_PROGRAM {
                        vec!["-m".to_string()]
                    } else {
                        Vec::new()
                    };
                let written = held.written(program, &arguments, None);
                assert_eq!(
                    written.as_deref(),
                    expected,
                    "case {case:?}: expected {program} to write {expected:?}, got {written:?}"
                );
            }
        }
    }

    /// RULE: the fields such a container holds a value for are the kernel name, the operating
    /// system, its own node name and the three that carry the instruction set; a field that
    /// would be the capacity's kernel, and either program in a container of a Windows-platform
    /// task, is an invocation this session performs nothing of.
    #[test]
    fn only_the_fields_a_container_holds_a_value_for_are_written() {
        let held = machine("ARM64", None);
        // (case, the options, what the container's process reads)
        let rows: [(&str, &[&str], Option<&str>); 7] = [
            ("no option at all", &[], Some(KERNEL_NAME)),
            ("the kernel name", &["-s"], Some(KERNEL_NAME)),
            ("the operating system", &["-o"], Some(OPERATING_SYSTEM)),
            ("the node name", &["-n"], Some("ip-10-0-0-5")),
            ("the processor type", &["-p"], Some("aarch64")),
            ("the kernel release", &["-r"], None),
            ("every field", &["-a"], None),
        ];
        for (case, options, expected) in rows {
            let words: Vec<String> = options.iter().map(|word| (*word).to_string()).collect();
            let written = held.written(
                posix_shell_system_identity::SYSTEM_NAME_PROGRAM,
                &words,
                Some("ip-10-0-0-5"),
            );
            assert_eq!(
                written.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
        }
        // A container nothing gave a hostname reports no node name either.
        let nameless = held.written(
            posix_shell_system_identity::SYSTEM_NAME_PROGRAM,
            &["-n".to_string()],
            None,
        );
        assert!(
            nameless.is_none(),
            "expected a container with no hostname to report no node name, got {nameless:?}"
        );
        // A container of a task on the Windows platform family runs no Linux kernel, so it
        // provides neither program.
        let windows = machine("X86_64", Some("WINDOWS_SERVER_2019_CORE"));
        for (program, arguments) in [
            (
                posix_shell_system_identity::SYSTEM_NAME_PROGRAM,
                vec!["-m".to_string()],
            ),
            (
                posix_shell_system_identity::ARCHITECTURE_PROGRAM,
                Vec::new(),
            ),
        ] {
            let written = windows.written(program, &arguments, None);
            assert!(
                written.is_none(),
                "expected {program} to be performed by nothing in a Windows container, got \
                 {written:?}"
            );
        }
    }
}
