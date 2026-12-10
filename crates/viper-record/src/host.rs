//! The machine a run ran on, as far as the system tells it cheaply and
//! without a new dependency, and the environment fingerprint that keeps
//! histories of different environments apart. The caller can set every
//! field: what is not detected (the GPU, its driver) must be.

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema::digest;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub os_build: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub cpu: Option<String>,
    /// Physical cores.
    #[serde(default)]
    pub cores: Option<u32>,
    /// Logical processors this process may use.
    #[serde(default)]
    pub threads: Option<u32>,
    #[serde(default)]
    pub memory_bytes: Option<u64>,
    #[serde(default)]
    pub gpu: Option<String>,
    #[serde(default)]
    pub driver: Option<String>,
}

/// The fields `Host::set` knows.
pub const HOST_FIELDS: [&str; 9] = [
    "os",
    "os_build",
    "arch",
    "cpu",
    "cores",
    "threads",
    "memory_bytes",
    "gpu",
    "driver",
];

/// The keys of a run's `conditions` that enter its fingerprint; the others
/// (temperatures, background load, notes) are kept but do not split. `output`
/// marks a run whose output differs from what it is compared with (a replay's
/// `output=differs`): never in a series with the runs that keep it.
pub const FINGERPRINTED: [&str; 6] = [
    "cache",
    "pipelines",
    "power",
    "clocks",
    "settings",
    "output",
];

impl Host {
    pub fn detect() -> Host {
        let threads = std::thread::available_parallelism().ok();
        Host {
            os: Some(std::env::consts::OS.to_owned()),
            os_build: os::build(),
            arch: Some(std::env::consts::ARCH.to_owned()),
            cpu: os::cpu(),
            cores: os::cores(),
            threads: threads.and_then(|n| u32::try_from(n.get()).ok()),
            memory_bytes: os::memory(),
            gpu: None,
            driver: None,
        }
    }

    /// Sets the field `key` ([`HOST_FIELDS`]) from text; an empty value
    /// clears it.
    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        let text = (!value.is_empty()).then(|| value.to_owned());
        match key {
            "os" => self.os = text,
            "os_build" => self.os_build = text,
            "arch" => self.arch = text,
            "cpu" => self.cpu = text,
            "gpu" => self.gpu = text,
            "driver" => self.driver = text,
            "cores" => self.cores = text.map(|v| v.parse()).transpose()?,
            "threads" => self.threads = text.map(|v| v.parse()).transpose()?,
            "memory_bytes" => self.memory_bytes = text.map(|v| v.parse()).transpose()?,
            _ => bail!("no host field {key:?}: one of {}", HOST_FIELDS.join(", ")),
        }
        Ok(())
    }
}

/// The digest of the host, the toolchain and the [`FINGERPRINTED`]
/// conditions: runs with different fingerprints are never in one series.
pub fn fingerprint(
    host: &Host,
    toolchain: &BTreeMap<String, String>,
    conditions: &BTreeMap<String, Value>,
) -> String {
    let kept: BTreeMap<&String, &Value> = conditions
        .iter()
        .filter(|(key, _)| FINGERPRINTED.contains(&key.as_str()))
        .collect();
    let text = serde_json::to_string(&(host, toolchain, kept)).expect("plain data is JSON");
    digest(&text)
}

#[cfg(any(target_os = "macos", windows))]
fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim();
    (out.status.success() && !text.is_empty()).then(|| text.to_owned())
}

#[cfg(target_os = "macos")]
mod os {
    use super::output;

    fn sysctl(name: &str) -> Option<String> {
        output("sysctl", &["-n", name])
    }

    pub fn cpu() -> Option<String> {
        sysctl("machdep.cpu.brand_string")
    }

    pub fn cores() -> Option<u32> {
        sysctl("hw.physicalcpu")?.parse().ok()
    }

    pub fn memory() -> Option<u64> {
        sysctl("hw.memsize")?.parse().ok()
    }

    pub fn build() -> Option<String> {
        let version = output("sw_vers", &["-productVersion"])?;
        let build = output("sw_vers", &["-buildVersion"])?;
        Some(format!("{version} ({build})"))
    }
}

#[cfg(target_os = "linux")]
mod os {
    fn field(path: &str, name: &str) -> Option<String> {
        let text = std::fs::read_to_string(path).ok()?;
        let line = text.lines().find(|line| line.starts_with(name))?;
        Some(line.split_once(':')?.1.trim().to_owned())
    }

    pub fn cpu() -> Option<String> {
        field("/proc/cpuinfo", "model name")
    }

    pub fn cores() -> Option<u32> {
        None
    }

    pub fn memory() -> Option<u64> {
        let kib: u64 = field("/proc/meminfo", "MemTotal")?
            .trim_end_matches(" kB")
            .parse()
            .ok()?;
        Some(kib * 1024)
    }

    pub fn build() -> Option<String> {
        let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok()?;
        Some(release.trim().to_owned())
    }
}

#[cfg(windows)]
mod os {
    use super::output;

    #[cfg(target_arch = "x86_64")]
    pub fn cpu() -> Option<String> {
        use std::arch::x86_64::__cpuid;
        if __cpuid(0x8000_0000).eax < 0x8000_0004 {
            return None;
        }
        let bytes: Vec<u8> = (0x8000_0002..=0x8000_0004u32)
            .map(__cpuid)
            .flat_map(|r| [r.eax, r.ebx, r.ecx, r.edx])
            .flat_map(u32::to_le_bytes)
            .collect();
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        (!text.is_empty()).then(|| text.to_owned())
    }

    #[cfg(not(target_arch = "x86_64"))]
    pub fn cpu() -> Option<String> {
        None
    }

    pub fn cores() -> Option<u32> {
        None
    }

    pub fn memory() -> Option<u64> {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: MEMORYSTATUSEX is plain data; the call fills the
        // structure whose length it is given.
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullTotalPhys)
    }

    /// `ver` says `Microsoft Windows [Version 10.0.26200.7462]`, the word
    /// in the language of the system.
    pub fn build() -> Option<String> {
        let text = output("cmd", &["/c", "ver"])?;
        let inside = text.split_once('[')?.1.split_once(']')?.0;
        Some(inside.rsplit(' ').next()?.to_owned())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod os {
    pub fn cpu() -> Option<String> {
        None
    }

    pub fn cores() -> Option<u32> {
        None
    }

    pub fn memory() -> Option<u64> {
        None
    }

    pub fn build() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_fills_what_every_system_has() {
        let host = Host::detect();
        assert_eq!(host.os.as_deref(), Some(std::env::consts::OS));
        assert_eq!(host.arch.as_deref(), Some(std::env::consts::ARCH));
        assert!(host.threads.is_some_and(|n| n > 0));
        assert!(host.gpu.is_none() && host.driver.is_none());
    }

    #[test]
    fn every_field_can_be_set_and_cleared() {
        let mut host = Host::detect();
        host.set("gpu", "AMD Radeon RX 6700 XT").unwrap();
        host.set("cores", "6").unwrap();
        host.set("memory_bytes", "17085472768").unwrap();
        host.set("cpu", "").unwrap();
        assert_eq!(host.gpu.as_deref(), Some("AMD Radeon RX 6700 XT"));
        assert_eq!(host.cores, Some(6));
        assert_eq!(host.memory_bytes, Some(17_085_472_768));
        assert_eq!(host.cpu, None);
        assert!(host.set("colour", "red").is_err());
        assert!(host.set("cores", "six").is_err());
    }

    #[test]
    fn the_fingerprint_follows_host_toolchain_and_kept_conditions_only() {
        let host = Host {
            gpu: Some("gfx1031".to_owned()),
            ..Host::default()
        };
        let toolchain = BTreeMap::from([("rustc".to_owned(), "1.98.1".to_owned())]);
        let conditions = |cache: &str, note: &str| {
            BTreeMap::from([
                ("cache".to_owned(), Value::from(cache)),
                ("note".to_owned(), Value::from(note)),
            ])
        };
        let warm = fingerprint(&host, &toolchain, &conditions("warm", "a"));
        assert_eq!(
            warm,
            fingerprint(&host, &toolchain, &conditions("warm", "b"))
        );
        assert_ne!(
            warm,
            fingerprint(&host, &toolchain, &conditions("cold", "a"))
        );
        let mut differs = conditions("warm", "a");
        differs.insert("output".to_owned(), Value::from("differs"));
        assert_ne!(warm, fingerprint(&host, &toolchain, &differs));
        let other_driver = Host {
            driver: Some("32.0.21045.29003".to_owned()),
            ..host.clone()
        };
        assert_ne!(
            warm,
            fingerprint(&other_driver, &toolchain, &conditions("warm", "a"))
        );
        assert_eq!(warm.len(), 16);
    }
}
