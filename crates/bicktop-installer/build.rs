use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;

const COMPRESS_ALGORITHM_LZMS: u32 = 5;
const LZMS_PAYLOAD_MAGIC: &[u8; 4] = b"BLZM";
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;

#[link(name = "cabinet")]
unsafe extern "system" {
    fn CreateCompressor(
        algorithm: u32,
        allocation_routines: *const core::ffi::c_void,
        compressor_handle: *mut isize,
    ) -> i32;
    fn Compress(
        compressor_handle: isize,
        uncompressed_data: *const u8,
        uncompressed_data_size: usize,
        compressed_buffer: *mut u8,
        compressed_buffer_size: usize,
        compressed_data_size: *mut usize,
    ) -> i32;
    fn CloseCompressor(compressor_handle: isize) -> i32;
}

struct CompressorGuard(isize);

impl Drop for CompressorGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = CloseCompressor(self.0);
            }
        }
    }
}

fn compress_lzms_payload(raw: &[u8]) -> Vec<u8> {
    let mut handle = 0_isize;
    let created = unsafe { CreateCompressor(COMPRESS_ALGORITHM_LZMS, ptr::null(), &mut handle) };
    if created == 0 || handle == 0 {
        panic!("CreateCompressor(LZMS) failed: {}", io::Error::last_os_error());
    }
    let guard = CompressorGuard(handle);

    let mut needed = 0_usize;
    let probe = unsafe {
        Compress(
            guard.0,
            raw.as_ptr(),
            raw.len(),
            ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    let last_err = io::Error::last_os_error();
    if probe == 0 && last_err.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER) {
        panic!("Compress size query failed: {last_err}");
    }
    assert!(needed > 0, "Compress size query returned 0 bytes");

    let mut out = vec![0_u8; LZMS_PAYLOAD_MAGIC.len() + needed];
    out[..LZMS_PAYLOAD_MAGIC.len()].copy_from_slice(LZMS_PAYLOAD_MAGIC);
    let mut actual = 0_usize;
    let ok = unsafe {
        Compress(
            guard.0,
            raw.as_ptr(),
            raw.len(),
            out[LZMS_PAYLOAD_MAGIC.len()..].as_mut_ptr(),
            needed,
            &mut actual,
        )
    };
    if ok == 0 {
        panic!("Compress(LZMS) failed: {}", io::Error::last_os_error());
    }
    out.truncate(LZMS_PAYLOAD_MAGIC.len() + actual);
    out
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(output) = Command::new("where.exe").arg("rc.exe").output()
        && output.status.success()
        && let Some(line) = String::from_utf8_lossy(&output.stdout).lines().next()
    {
        let p = PathBuf::from(line.trim());
        if p.exists() {
            return Some(p);
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = fs::read_dir(kits).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(r"x64\rc.exe"))
        .filter(|path| path.exists())
        .collect();
    candidates.sort();
    candidates.pop()
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());

    // Embed release bicktop.exe when BICKTOP_EMBED_EXE points to an existing file.
    println!("cargo:rerun-if-env-changed=BICKTOP_EMBED_EXE");
    let embedded_dst = out_dir.join("embedded_bicktop.bin");
    let embed_source = env::var_os("BICKTOP_EMBED_EXE").map(PathBuf::from);
    if let Some(src) = embed_source
        && src.is_file()
    {
        println!("cargo:rerun-if-changed={}", src.display());
        let raw = fs::read(&src).expect("read BICKTOP_EMBED_EXE");
        let packed = compress_lzms_payload(&raw);
        fs::write(&embedded_dst, &packed).expect("write compressed embedded_bicktop.bin");
    } else {
        fs::write(&embedded_dst, []).expect("write empty embedded_bicktop.bin placeholder");
    }

    // Embed release bicktop_tap.dll when BICKTOP_EMBED_TAP_DLL points to an existing file.
    println!("cargo:rerun-if-env-changed=BICKTOP_EMBED_TAP_DLL");
    let embedded_tap_dst = out_dir.join("embedded_bicktop_tap.bin");
    let tap_source = env::var_os("BICKTOP_EMBED_TAP_DLL").map(PathBuf::from);
    if let Some(src) = tap_source
        && src.is_file()
    {
        println!("cargo:rerun-if-changed={}", src.display());
        let raw = fs::read(&src).expect("read BICKTOP_EMBED_TAP_DLL");
        let packed = compress_lzms_payload(&raw);
        fs::write(&embedded_tap_dst, &packed)
            .expect("write compressed embedded_bicktop_tap.bin");
    } else {
        fs::write(&embedded_tap_dst, []).expect("write empty embedded_bicktop_tap.bin placeholder");
    }

    // Embed Bicktop icon and application manifest into bicktop-setup.exe.
    let rc_path = manifest_dir.join(r"..\bicktop\assets\bicktop.rc");
    let ico_path = manifest_dir.join(r"..\bicktop\assets\bicktop.ico");
    println!("cargo:rerun-if-changed={}", rc_path.display());
    println!("cargo:rerun-if-changed={}", ico_path.display());
    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping installer resources");
        return;
    };

    let manifest_path = out_dir.join("installer.manifest");
    let manifest_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Bicktop.Setup" version="4.0.0.1" processorArchitecture="*"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;
    if fs::write(&manifest_path, manifest_xml).is_err() {
        println!("cargo:warning=failed to write installer.manifest; skipping installer resources");
        return;
    }

    // Write a local .rc referencing absolute paths so rc.exe resolves them reliably.
    let local_rc = out_dir.join("installer.rc");
    let mut rc_content = String::new();
    if ico_path.exists() {
        let ico_escaped = ico_path.display().to_string().replace('\\', "\\\\");
        rc_content.push_str(&format!("1 ICON \"{ico_escaped}\"\r\n"));
    }
    let manifest_escaped = manifest_path.display().to_string().replace('\\', "\\\\");
    rc_content.push_str(&format!("1 24 \"{manifest_escaped}\"\r\n"));
    if fs::write(&local_rc, rc_content).is_err() {
        return;
    }
    let res_path = out_dir.join("installer.res");
    let status = Command::new(rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&local_rc)
        .status();
    if status.is_ok_and(|s| s.success()) && res_path.exists() {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    } else {
        println!("cargo:warning=failed to compile installer.rc; skipping installer resources");
    }
}
