use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    let manifest_bytes = fs::read("app.manifest").expect("Failed to read app.manifest");
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let res_path = out_dir.join("app_manifest.res");

    let mut res: Vec<u8> = Vec::with_capacity(64 + manifest_bytes.len() + 4);
    // Win32 32-bit .res header record (empty resource 0,0)
    res.extend_from_slice(&0u32.to_le_bytes()); // DataSize = 0
    res.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize = 32
    res.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00]); // Type = ordinal 0
    res.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00]); // Name = ordinal 0
    res.extend_from_slice(&[0u8; 16]); // DataVersion, MemoryFlags, LanguageId, Version, Characteristics

    // RT_MANIFEST (24), resource ID 1 (CREATEPROCESS_MANIFEST_RESOURCE_ID)
    res.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF]);
    res.extend_from_slice(&24u16.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF]);
    res.extend_from_slice(&1u16.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&0x0030u16.to_le_bytes()); // MemoryFlags
    res.extend_from_slice(&0x0409u16.to_le_bytes()); // LanguageId (en-US)
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(&manifest_bytes);
    while res.len() % 4 != 0 {
        res.push(0);
    }

    fs::write(&res_path, &res).expect("Failed to write app_manifest.res");
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
    println!("cargo:rustc-link-arg={}", res_path.display());
}
