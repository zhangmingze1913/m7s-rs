//! Dynamic plugin loader (C ABI v1) for `.dll`/`.so` plugins.
//!
//! By default the library is loaded in-process. Set `M7S_PLUGIN_SANDBOX=1`
//! to run it behind the `m7s-plugin-runner` helper process instead: crashes
//! and hangs stay out of the server process, and the helper can be limited by
//! the OS. Set `M7S_PLUGIN_RUNNER` when the helper is not next to the server.

use std::ffi::CStr;
use std::io::{Read, Write};
use std::os::raw::{c_char, c_uchar};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use libloading::Library;

type Transform = unsafe extern "C" fn(*const c_uchar, usize, *mut c_uchar, usize) -> isize;

enum Backend {
    InProcess {
        _lib: Library,
        transform: Transform,
    },
    Process {
        child: Child,
        stdin: ChildStdin,
        stdout: ChildStdout,
    },
}

pub struct DynamicPlugin {
    backend: Mutex<Backend>,
    name: String,
}

unsafe impl Send for DynamicPlugin {}
unsafe impl Sync for DynamicPlugin {}

/// SHA-256 of a plugin binary as lowercase hex.
pub fn file_sha256(path: &str) -> Result<String> {
    let data = std::fs::read(path).with_context(|| format!("read {path}"))?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &data);
    Ok(digest.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

fn check_sha(path: &str) -> Result<()> {
    if let Ok(expected) = std::env::var("M7S_PLUGIN_SHA256")
        && !expected.trim().is_empty()
    {
        let actual = file_sha256(path)?;
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            bail!("plugin sha256 mismatch: expected {expected}, got {actual}");
        }
    }
    Ok(())
}

fn runner_path() -> Option<std::path::PathBuf> {
    if let Ok(path) = std::env::var("M7S_PLUGIN_RUNNER") {
        return Some(std::path::PathBuf::from(path));
    }
    let exe = std::env::current_exe().ok()?;
    let sibling = exe
        .parent()?
        .join(format!("m7s-plugin-runner{}", std::env::consts::EXE_SUFFIX));
    sibling.exists().then_some(sibling)
}

fn write_frame(out: &mut impl Write, data: &[u8]) -> std::io::Result<()> {
    out.write_all(&(data.len() as u32).to_le_bytes())?;
    out.write_all(data)?;
    out.flush()
}

fn read_frame(input: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    input.read_exact(&mut len)?;
    let mut data = vec![0u8; u32::from_le_bytes(len) as usize];
    input.read_exact(&mut data)?;
    Ok(data)
}

impl DynamicPlugin {
    pub fn load(path: &str) -> Result<Self> {
        check_sha(path)?;
        if std::env::var("M7S_PLUGIN_SANDBOX").ok().as_deref() == Some("1") {
            if let Some(runner) = runner_path() {
                return Self::load_process(&runner, path);
            }
            log::warn!("M7S_PLUGIN_SANDBOX=1 but m7s-plugin-runner was not found");
        }
        Self::load_in_process(path)
    }

    fn load_process(runner: &std::path::Path, path: &str) -> Result<Self> {
        let mut child = Command::new(runner)
            .arg(path)
            .env("M7S_PLUGIN_SANDBOX", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .with_context(|| format!("spawn plugin runner {}", runner.display()))?;
        let mut stdin = child.stdin.take().context("plugin runner stdin")?;
        let mut stdout = child.stdout.take().context("plugin runner stdout")?;
        let name = String::from_utf8_lossy(&read_frame(&mut stdout)?).to_string();
        // Probe the helper once so a broken plugin fails at load time.
        write_frame(&mut stdin, b"")?;
        let status = read_frame(&mut stdout)?;
        if status.len() != 4 || i32::from_le_bytes(status[..4].try_into().unwrap()) < 0 {
            let _ = child.kill();
            bail!("plugin runner rejected {path}");
        }
        Ok(Self {
            backend: Mutex::new(Backend::Process {
                child,
                stdin,
                stdout,
            }),
            name,
        })
    }

    pub fn load_in_process(path: &str) -> Result<Self> {
        unsafe {
            let lib = Library::new(path).with_context(|| format!("load {path}"))?;
            let abi: libloading::Symbol<unsafe extern "C" fn() -> u32> = lib
                .get(b"m7s_plugin_abi\0")
                .context("missing m7s_plugin_abi")?;
            if abi() != 1 {
                bail!("unsupported plugin ABI");
            }
            let name_fn: libloading::Symbol<unsafe extern "C" fn() -> *const c_char> = lib
                .get(b"m7s_plugin_name\0")
                .context("missing m7s_plugin_name")?;
            let name_ptr = name_fn();
            if name_ptr.is_null() {
                bail!("null plugin name");
            }
            let name = CStr::from_ptr(name_ptr).to_string_lossy().to_string();
            let transform = *lib
                .get::<Transform>(b"m7s_transform\0")
                .context("missing m7s_transform")?;
            Ok(Self {
                backend: Mutex::new(Backend::InProcess {
                    _lib: lib,
                    transform,
                }),
                name,
            })
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn transform(&self, input: &[u8]) -> Option<Vec<u8>> {
        let mut backend = self.backend.lock().unwrap_or_else(|e| e.into_inner());
        match &mut *backend {
            Backend::InProcess { transform, .. } => {
                let mut out = vec![0u8; input.len().max(1)];
                let n = unsafe {
                    (transform)(input.as_ptr(), input.len(), out.as_mut_ptr(), out.len())
                };
                if n < 0 {
                    return None;
                }
                out.truncate(n as usize);
                Some(out)
            }
            Backend::Process { stdin, stdout, .. } => {
                write_frame(stdin, input).ok()?;
                let status = read_frame(stdout).ok()?;
                if status.len() != 4 {
                    return None;
                }
                let code = i32::from_le_bytes(status[..4].try_into().ok()?);
                if code < 0 {
                    return None;
                }
                read_frame(stdout).ok()
            }
        }
    }
}

impl Drop for DynamicPlugin {
    fn drop(&mut self) {
        if let Ok(mut backend) = self.backend.lock()
            && let Backend::Process { child, .. } = &mut *backend
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

static PLUGIN: OnceLock<Option<DynamicPlugin>> = OnceLock::new();

fn plugin() -> &'static Option<DynamicPlugin> {
    PLUGIN.get_or_init(|| {
        let path = std::env::var("M7S_PLUGIN_PATH").ok()?;
        match DynamicPlugin::load(&path) {
            Ok(p) => {
                log::info!("dynamic plugin loaded: {} from {path}", p.name());
                Some(p)
            }
            Err(e) => {
                log::warn!("dynamic plugin load failed: {e:#}");
                None
            }
        }
    })
}

pub fn info() -> serde_json::Value {
    match plugin() {
        Some(p) => serde_json::json!({
            "loaded": true,
            "name": p.name(),
            "abi": 1,
            "sandboxed": matches!(
                &*p.backend.lock().unwrap_or_else(|e| e.into_inner()),
                Backend::Process { .. }
            ),
        }),
        None => serde_json::json!({"loaded": false}),
    }
}

pub fn echo(msg: &str) -> Option<String> {
    let p = plugin().as_ref()?;
    let out = p.transform(msg.as_bytes())?;
    Some(String::from_utf8_lossy(&out).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_value() {
        let path = std::env::temp_dir().join(format!("m7s_dyn_{}.bin", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let digest = file_sha256(path.to_str().unwrap()).unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_file(path);
    }
}
