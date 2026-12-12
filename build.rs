//! Build script: embeds native Windows `.ico` icon, `PerMonitorV2` HiDPI manifest,
//! and `VS_VERSION_INFO` metadata into `cachyboost-rs.exe` with zero extra build-dependencies.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let ico_path = out_dir.join("cachyboost.ico");
    let manifest_path = out_dir.join("app.manifest");
    let rc_path = out_dir.join("app.rc");

    let png = render_icon_png(64);
    let ico = wrap_png_as_ico(&png, 64);
    if fs::write(&ico_path, ico).is_err() {
        return;
    }

    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.4.3.0" processorArchitecture="*" name="CachyBoost.RS" type="win32"/>
  <description>CachyBoost-RS Native Rust Performance Control Center</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;
    if fs::write(&manifest_path, manifest).is_err() {
        return;
    }

    let ico_rc = ico_path.to_string_lossy().replace('\\', "\\\\");
    let man_rc = manifest_path.to_string_lossy().replace('\\', "\\\\");
    let rc_body = format!(
        "1 ICON \"{ico}\"\n\
         1 24 \"{man}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION 0,4,3,0\n\
         PRODUCTVERSION 0,4,3,0\n\
         FILEFLAGSMASK 0x3fL\n\
         FILEFLAGS 0x0L\n\
         FILEOS 0x40004L\n\
         FILETYPE 0x1L\n\
         FILESUBTYPE 0x0L\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"CompanyName\", \"CachyBoost-RS\"\n\
               VALUE \"FileDescription\", \"CachyBoost-RS Performance Control Center\"\n\
               VALUE \"FileVersion\", \"0.4.3.0\"\n\
               VALUE \"InternalName\", \"cachyboost-rs\"\n\
               VALUE \"LegalCopyright\", \"MIT License\"\n\
               VALUE \"OriginalFilename\", \"cachyboost-rs.exe\"\n\
               VALUE \"ProductName\", \"CachyBoost-RS\"\n\
               VALUE \"ProductVersion\", \"0.4.3\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x409, 1200\n\
           END\n\
         END\n",
        ico = ico_rc,
        man = man_rc,
    );
    if fs::write(&rc_path, rc_body).is_err() {
        return;
    }

    let env_abi = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if env_abi == "msvc" {
        if let Some(rc_bin) = find_msvc_rc() {
            let res_path = out_dir.join("app.res");
            let ok = Command::new(rc_bin)
                .args(["/nologo", "/fo"])
                .arg(&res_path)
                .arg(&rc_path)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok && res_path.is_file() {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
        }
    } else if let Some(windres) = find_windres() {
        let obj_path = out_dir.join("app.o");
        let ok = Command::new(windres)
            .arg(&rc_path)
            .args(["-O", "coff", "-o"])
            .arg(&obj_path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && obj_path.is_file() {
            println!("cargo:rustc-link-arg-bins={}", obj_path.display());
        }
    }
}

fn find_msvc_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let rd = fs::read_dir(kits).ok()?;
    let mut versions: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    versions.sort();
    for ver in versions.into_iter().rev() {
        let cand = ver.join("x64").join("rc.exe");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn find_windres() -> Option<&'static str> {
    ["x86_64-w64-mingw32-windres", "llvm-windres", "windres"]
        .into_iter()
        .find(|&bin| Command::new(bin).arg("--version").output().is_ok())
}

/// Procedurally render a crisp 64×64 RGBA CachyBoost-RS lightning icon into a valid PNG.
fn render_icon_png(size: u32) -> Vec<u8> {
    let w = size as usize;
    let h = size as usize;
    let mut rgba = vec![0u8; w * h * 4];

    // 4×4 supersampling for razor-sharp anti-aliased edges
    let bolt: [(f32, f32); 6] = [
        (36.0, 11.0),
        (17.0, 35.0),
        (30.0, 35.0),
        (26.0, 53.0),
        (47.0, 28.0),
        (34.0, 28.0),
    ];

    for py in 0..h {
        for px in 0..w {
            let (mut ar, mut ag, mut ab, mut aa) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = px as f32 + (sx as f32 + 0.5) * 0.25;
                    let y = py as f32 + (sy as f32 + 0.5) * 0.25;
                    let d = sd_round_rect(x - 32.0, y - 32.0, 29.0, 29.0, 14.0);
                    if d > 0.0 {
                        continue;
                    }
                    let (r, g, b) = if point_in_poly(x, y, &bolt) {
                        let t = ((x - 17.0) / 30.0 * 0.5 + (y - 11.0) / 42.0 * 0.5).clamp(0.0, 1.0);
                        (
                            lerp(0x67 as f32, 0x00 as f32, t),
                            lerp(0xE8 as f32, 0xC4 as f32, t),
                            lerp(0xF9 as f32, 0xA7 as f32, t),
                        )
                    } else if d >= -2.6 {
                        (0x00 as f32, 0xC4 as f32, 0xA7 as f32)
                    } else {
                        let t = ((x + y) / 128.0).clamp(0.0, 1.0);
                        (
                            lerp(0x07 as f32, 0x0E as f32, t),
                            lerp(0x15 as f32, 0x2A as f32, t),
                            lerp(0x1E as f32, 0x38 as f32, t),
                        )
                    };
                    ar += r;
                    ag += g;
                    ab += b;
                    aa += 255.0;
                }
            }
            let idx = (py * w + px) * 4;
            if aa > 0.0 {
                let n = aa / 255.0;
                rgba[idx] = (ar / n).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (ag / n).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (ab / n).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = (aa / 16.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    encode_rgba_png(size, size, &rgba)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn sd_round_rect(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let Some(&(mut xj, mut yj)) = poly.last() else {
        return false;
    };
    let mut inside = false;
    for &(xi, yi) in poly {
        let intersect = ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
        if intersect {
            inside = !inside;
        }
        xj = xi;
        yj = yi;
    }
    inside
}

fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for row in rgba.chunks_exact(w as usize * 4) {
        raw.push(0); // filter type None
        raw.extend_from_slice(row);
    }

    // Standard zlib stream using uncompressed DEFLATE stored blocks (100% valid PNG, zero deps)
    let mut z = Vec::with_capacity(raw.len() + 64);
    z.push(0x78);
    z.push(0x01);
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_final = u8::from(offset + chunk_len >= raw.len());
        z.push(is_final);
        let len16 = chunk_len as u16;
        z.extend_from_slice(&len16.to_le_bytes());
        z.extend_from_slice(&(!len16).to_le_bytes());
        z.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(z.len() + 128);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_png_chunk(&mut png, *b"IHDR", &ihdr);
    push_png_chunk(&mut png, *b"IDAT", &z);
    push_png_chunk(&mut png, *b"IEND", &[]);
    png
}

fn push_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, &kind);
    crc = crc32_update(crc, data) ^ 0xFFFF_FFFF;
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in data {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}

fn wrap_png_as_ico(png: &[u8], size: u32) -> Vec<u8> {
    let mut ico = Vec::with_capacity(22 + png.len());
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // reserved, type=ICO, count=1
    let dim = if size >= 256 { 0u8 } else { size as u8 };
    ico.push(dim); // width
    ico.push(dim); // height
    ico.push(0); // color count
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
    ico.extend_from_slice(&(png.len() as u32).to_le_bytes()); // image bytes
    ico.extend_from_slice(&22u32.to_le_bytes()); // offset (6 + 16)
    ico.extend_from_slice(png);
    ico
}
