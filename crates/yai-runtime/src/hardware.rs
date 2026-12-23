//! Detects what the machine can run (`docs/plano/01-arquitetura.md` §5.1).
//!
//! GPUs are found through the vendors' own tools and the operating system, without
//! linking to any driver library.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    Apple,
    Nvidia,
    Amd,
    Intel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Metal,
    Cuda,
    Rocm,
    Vulkan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpu {
    pub vendor: Vendor,
    pub name: String,
    /// Memory the GPU can use; `None` when the system does not report it.
    pub vram_bytes: Option<u64>,
    pub backend: Backend,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hardware {
    pub cpu: String,
    pub physical_cores: usize,
    /// Vector instruction sets useful for inference.
    pub isa: Vec<&'static str>,
    pub ram_total_bytes: u64,
    pub ram_available_bytes: u64,
    pub gpus: Vec<Gpu>,
    /// CPU and GPU share the same memory (Apple Silicon).
    pub unified_memory: bool,
    /// Sequential read speed; what bounds token generation.
    pub memory_bandwidth_bytes_per_sec: u64,
}

/// [`detect`] once per process, for what only shows the machine.
pub fn detect_once() -> Result<&'static Hardware, sysinfo::Error> {
    static MACHINE: OnceLock<Hardware> = OnceLock::new();
    if let Some(known) = MACHINE.get() {
        return Ok(known);
    }
    let found = detect()?;
    Ok(MACHINE.get_or_init(|| found))
}

/// Inspects the machine. Takes about a second because of the bandwidth benchmark.
pub fn detect() -> Result<Hardware, sysinfo::Error> {
    let mut system = sysinfo::System::new()?;
    system.refresh_memory();
    system.refresh_cpu_all();
    let cpu = system
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_owned())
        .unwrap_or_default();
    let physical_cores = sysinfo::System::physical_core_count()
        .unwrap_or_else(|_| system.cpus().len())
        .max(1);
    // Inside a container the host's memory is not ours to use.
    let cgroup = system
        .cgroup_limits()
        .map(|limits| (limits.total_memory, limits.free_memory));
    let (ram_total_bytes, ram_available_bytes) =
        cap_memory((system.total_memory(), system.available_memory()), cgroup);
    let unified_memory = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let gpus = detect_gpus(&cpu, ram_total_bytes);
    let buffer = benchmark_buffer(ram_available_bytes);

    Ok(Hardware {
        cpu,
        physical_cores,
        isa: detect_isa(),
        ram_total_bytes,
        ram_available_bytes,
        gpus,
        unified_memory,
        memory_bandwidth_bytes_per_sec: memory_bandwidth(buffer, physical_cores),
    })
}

/// Applies a container's `(total, free)` limits to the host's `(total, available)`.
fn cap_memory(host: (u64, u64), limits: Option<(u64, u64)>) -> (u64, u64) {
    let (total, available) =
        limits.map_or(host, |(total, free)| (host.0.min(total), host.1.min(free)));
    (total, available.min(total))
}

/// Large enough to overflow CPU caches, small enough not to make a small machine swap.
fn benchmark_buffer(available_bytes: u64) -> u64 {
    (available_bytes / 4).clamp(64 * MIB, 256 * MIB)
}

fn detect_isa() -> Vec<&'static str> {
    #[allow(unused_mut)]
    let mut isa = Vec::new();
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            isa.push("AVX2");
        }
        if std::arch::is_x86_feature_detected!("avx512f") {
            isa.push("AVX-512");
        }
    }
    #[cfg(target_arch = "aarch64")]
    if std::arch::is_aarch64_feature_detected!("neon") {
        isa.push("NEON");
    }
    isa
}

fn detect_gpus(cpu: &str, ram_total_bytes: u64) -> Vec<Gpu> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return vec![Gpu {
            vendor: Vendor::Apple,
            name: format!("{cpu} GPU"),
            vram_bytes: Some(metal_budget(ram_total_bytes)),
            backend: Backend::Metal,
        }];
    }
    let mut gpus = run(
        &system_tool("nvidia-smi"),
        &[
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ],
    )
    .map(|out| parse_nvidia_smi(&out))
    .unwrap_or_default();
    let has_nvidia = !gpus.is_empty();

    let others = if cfg!(target_os = "linux") {
        linux_sysfs_gpus(Path::new("/sys/class/drm"), Path::new("/dev/kfd").exists())
    } else if cfg!(target_os = "windows") {
        const DISPLAY_CLASS: &str =
            r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
        run(&system_tool("reg"), &["query", DISPLAY_CLASS, "/s"])
            .map(|out| parse_reg_query(&out))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    gpus.extend(
        others
            .into_iter()
            .filter(|g| !(has_nvidia && g.vendor == Vendor::Nvidia)),
    );
    gpus
}

/// The tool by its full path, never by name alone: a search would try folders
/// where anyone could have planted one (on Windows, the one `yai.exe` sits in).
pub(crate) fn system_tool(name: &str) -> PathBuf {
    if cfg!(windows) {
        return match std::env::var_os("SystemRoot") {
            Some(root) => PathBuf::from(root)
                .join("System32")
                .join(format!("{name}.exe")),
            None => PathBuf::from(name),
        };
    }
    let usual = [Path::new("/usr/bin"), Path::new("/bin")];
    let path = std::env::var_os("PATH").unwrap_or_default();
    usual
        .into_iter()
        .map(Path::to_path_buf)
        .chain(std::env::split_paths(&path).filter(|folder| folder.is_absolute()))
        .map(|folder| folder.join(name))
        .find(|tool| tool.is_file())
        // Not there: a full path that fails, not a search.
        .unwrap_or_else(|| usual[0].join(name))
}

/// Runs a system tool, giving up after a few seconds so a stuck driver cannot hang us.
fn run(program: &Path, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args).stdin(std::process::Stdio::null());
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || sender.send(command.output()));
    let output = receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .ok()?
        .ok()?;
    // `reg query /s` fails on a protected subkey after printing everything else,
    // and the parsers ignore anything that is not an entry.
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Share of unified memory Metal lets the GPU wire by default.
fn metal_budget(ram_total_bytes: u64) -> u64 {
    if ram_total_bytes <= 36 * GIB {
        ram_total_bytes / 3 * 2
    } else {
        ram_total_bytes / 4 * 3
    }
}

/// Parses `name, memory in MiB` lines.
fn parse_nvidia_smi(output: &str) -> Vec<Gpu> {
    output
        .lines()
        .filter_map(|line| line.rsplit_once(','))
        .map(|(name, mib)| Gpu {
            vendor: Vendor::Nvidia,
            name: name.trim().to_owned(),
            vram_bytes: mib.trim().parse::<u64>().ok().map(|m| m * MIB),
            backend: Backend::Cuda,
        })
        .collect()
}

fn vendor_from_name(name: &str) -> Option<Vendor> {
    let name = name.to_ascii_lowercase();
    if name.contains("nvidia") {
        Some(Vendor::Nvidia)
    } else if name.contains("amd") || name.contains("radeon") {
        Some(Vendor::Amd)
    } else if name.contains("intel") {
        Some(Vendor::Intel)
    } else {
        None
    }
}

/// Parses `reg query` output for the display adapter class, one key per adapter.
fn parse_reg_query(output: &str) -> Vec<Gpu> {
    let mut adapters: Vec<(Option<String>, Option<u64>)> = Vec::new();
    for line in output.lines() {
        if line.starts_with("HKEY_") {
            adapters.push((None, None));
            continue;
        }
        let Some(adapter) = adapters.last_mut() else {
            continue;
        };
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("DriverDesc") {
            adapter.0 = rest
                .trim()
                .strip_prefix("REG_SZ")
                .map(|v| v.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("HardwareInformation.qwMemorySize") {
            adapter.1 = rest
                .trim()
                .strip_prefix("REG_QWORD")
                .and_then(|v| v.trim().strip_prefix("0x"))
                .and_then(|hex| u64::from_str_radix(hex, 16).ok());
        }
    }
    adapters
        .into_iter()
        .filter_map(|(name, vram_bytes)| {
            let name = name?;
            Some(Gpu {
                vendor: vendor_from_name(&name)?,
                backend: Backend::Vulkan,
                name,
                vram_bytes,
            })
        })
        .collect()
}

/// Reads AMD and Intel GPUs from `/sys/class/drm`. NVIDIA comes from `nvidia-smi`.
fn linux_sysfs_gpus(drm: &Path, has_kfd: bool) -> Vec<Gpu> {
    let Ok(entries) = std::fs::read_dir(drm) else {
        return Vec::new();
    };
    let mut cards: Vec<_> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.strip_prefix("card")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|entry| entry.path().join("device"))
        .collect();
    cards.sort();
    cards
        .iter()
        .filter_map(|device| {
            let read = |file: &str| std::fs::read_to_string(device.join(file)).ok();
            let (vendor, name, backend) = match read("vendor")?.trim() {
                "0x1002" if has_kfd => (Vendor::Amd, "AMD GPU", Backend::Rocm),
                "0x1002" => (Vendor::Amd, "AMD GPU", Backend::Vulkan),
                "0x8086" => (Vendor::Intel, "Intel GPU", Backend::Vulkan),
                _ => return None,
            };
            Some(Gpu {
                vendor,
                name: name.to_owned(),
                vram_bytes: read("mem_info_vram_total").and_then(|v| v.trim().parse().ok()),
                backend,
            })
        })
        .collect()
}

/// Reads a buffer of `bytes` on `threads` threads and returns the best rate of a few passes.
fn memory_bandwidth(bytes: u64, threads: usize) -> u64 {
    let words = usize::try_from(bytes / 8).unwrap_or(usize::MAX).max(1);
    // Non-zero so every page is really allocated, not mapped to the shared zero page.
    let buffer = vec![1u64; words];
    // Small blocks handed out on demand, so fast cores are not left waiting for slow ones.
    let block = (MIB as usize / 8).min(words);
    let best = (0..5)
        .map(|_| {
            let next = AtomicUsize::new(0);
            let start = std::time::Instant::now();
            std::thread::scope(|scope| {
                for _ in 0..threads.max(1) {
                    scope.spawn(|| {
                        let mut sum = 0u64;
                        while let Some(part) = buffer
                            .get(next.fetch_add(block, Ordering::Relaxed)..)
                            .filter(|rest| !rest.is_empty())
                        {
                            let part = std::hint::black_box(&part[..block.min(part.len())]);
                            sum = part.iter().fold(sum, |a, &b| a.wrapping_add(b));
                        }
                        std::hint::black_box(sum);
                    });
                }
            });
            start.elapsed()
        })
        .min()
        .unwrap_or_default();
    ((words * 8) as f64 / best.as_secs_f64().max(1e-9)) as u64
}

/// Human-readable report, in Portuguese until the UI has i18n.
impl std::fmt::Display for Hardware {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let gib = |bytes: u64| format!("{:.1} GiB", bytes as f64 / GIB as f64);
        writeln!(f, "CPU:            {}", self.cpu)?;
        writeln!(f, "Núcleos:        {} físicos", self.physical_cores)?;
        writeln!(f, "Instruções:     {}", self.isa.join(", "))?;
        writeln!(
            f,
            "RAM:            {} ({} livres)",
            gib(self.ram_total_bytes),
            gib(self.ram_available_bytes)
        )?;
        if self.gpus.is_empty() {
            writeln!(f, "GPU:            nenhuma detectada")?;
        }
        for gpu in &self.gpus {
            let vram = gpu.vram_bytes.map_or("memória não informada".into(), gib);
            writeln!(
                f,
                "GPU:            {} ({:?}, {vram})",
                gpu.name, gpu.backend
            )?;
        }
        if self.unified_memory {
            writeln!(f, "Memória:        unificada (a GPU usa parte da RAM)")?;
        }
        write!(
            f,
            "Banda de RAM:   {:.1} GB/s",
            self.memory_bandwidth_bytes_per_sec as f64 / 1e9
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi() {
        let gpus = parse_nvidia_smi("NVIDIA GeForce RTX 4070, 12282\nTesla T4, [N/A]\n\n");
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].name, "NVIDIA GeForce RTX 4070");
        assert_eq!(gpus[0].vram_bytes, Some(12282 * MIB));
        assert_eq!(gpus[0].backend, Backend::Cuda);
        assert_eq!(gpus[1].vram_bytes, None);
    }

    #[test]
    fn parses_windows_registry() {
        let out = "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\X\\0000\r\n    DriverDesc    REG_SZ    AMD Radeon RX 7800 XT\r\n    HardwareInformation.qwMemorySize    REG_QWORD    0x3ff000000\r\n\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\X\\0001\r\n    DriverDesc    REG_SZ    Intel(R) UHD Graphics\r\n\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\X\\0002\r\n    DriverDesc    REG_SZ    Microsoft Basic Display Adapter\r\n";
        let gpus = parse_reg_query(out);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].vendor, Vendor::Amd);
        assert_eq!(gpus[0].vram_bytes, Some(0x3_ff00_0000));
        assert_eq!(gpus[0].backend, Backend::Vulkan);
        assert_eq!(gpus[1].vendor, Vendor::Intel);
        assert_eq!(gpus[1].vram_bytes, None);
    }

    #[test]
    fn reads_linux_sysfs() {
        let root = std::env::temp_dir().join(format!("yai-sysfs-{}", std::process::id()));
        let card = |name: &str, files: &[(&str, &str)]| {
            let dir = root.join(name).join("device");
            std::fs::create_dir_all(&dir).expect("create");
            for (file, content) in files {
                std::fs::write(dir.join(file), content).expect("write");
            }
        };
        card(
            "card0",
            &[
                ("vendor", "0x1002\n"),
                ("mem_info_vram_total", "17163091968\n"),
            ],
        );
        card("card1", &[("vendor", "0x8086\n")]);
        card("card1-DP-1", &[("vendor", "0x1002\n")]); // a connector, not a GPU
        card("card2", &[("vendor", "0x10de\n")]); // left to nvidia-smi

        let with_rocm = linux_sysfs_gpus(&root, true);
        let without = linux_sysfs_gpus(&root, false);
        std::fs::remove_dir_all(&root).expect("clean up");

        assert_eq!(with_rocm.len(), 2);
        assert_eq!(with_rocm[0].backend, Backend::Rocm);
        assert_eq!(with_rocm[0].vram_bytes, Some(17_163_091_968));
        assert_eq!(with_rocm[1].vendor, Vendor::Intel);
        assert_eq!(with_rocm[1].backend, Backend::Vulkan);
        assert_eq!(without[0].backend, Backend::Vulkan);
    }

    #[test]
    fn unified_memory_leaves_room_for_the_system() {
        assert_eq!(metal_budget(16 * GIB), 16 * GIB / 3 * 2);
        assert_eq!(metal_budget(64 * GIB), 64 * GIB / 4 * 3);
    }

    #[test]
    fn container_limits_cap_the_host_memory() {
        let host = (64 * GIB, 40 * GIB);
        assert_eq!(cap_memory(host, None), host);
        assert_eq!(
            cap_memory(host, Some((8 * GIB, 6 * GIB))),
            (8 * GIB, 6 * GIB)
        );
        assert_eq!(cap_memory(host, Some((128 * GIB, 100 * GIB))), host);
    }

    #[test]
    fn benchmark_buffer_never_fits_in_cache() {
        assert_eq!(benchmark_buffer(0), 64 * MIB);
        assert_eq!(benchmark_buffer(GIB), 256 * MIB);
        assert_eq!(benchmark_buffer(512 * MIB), 128 * MIB);
    }

    #[test]
    fn bandwidth_benchmark_reports_something_plausible() {
        let bytes_per_second = memory_bandwidth(8 * MIB, 2);
        assert!(bytes_per_second > 100 * MIB, "{bytes_per_second}");
    }

    #[test]
    fn detects_this_machine() {
        let hw = detect().expect("supported platform");
        assert!(hw.ram_total_bytes >= GIB);
        assert!(hw.ram_available_bytes <= hw.ram_total_bytes);
        assert!(hw.physical_cores >= 1);
    }

    #[test]
    fn report_is_readable() {
        let hw = Hardware {
            cpu: "Test CPU".into(),
            physical_cores: 8,
            isa: vec!["AVX2"],
            ram_total_bytes: 32 * GIB,
            ram_available_bytes: 20 * GIB,
            gpus: vec![],
            unified_memory: false,
            memory_bandwidth_bytes_per_sec: 50_000_000_000,
        };
        let text = hw.to_string();
        for expected in [
            "Test CPU",
            "8",
            "AVX2",
            "32.0 GiB",
            "20.0 GiB",
            "nenhuma",
            "50.0 GB/s",
        ] {
            assert!(text.contains(expected), "missing {expected} in {text}");
        }
    }

    #[test]
    fn the_machine_is_inspected_once_for_the_screens() {
        let first = detect_once().expect("hardware");
        assert!(std::ptr::eq(first, detect_once().expect("hardware")));
    }
}
