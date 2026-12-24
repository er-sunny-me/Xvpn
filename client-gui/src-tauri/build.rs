fn main() {
    #[cfg(target_os = "windows")]
    {
        // Work around rust-lang/rust#165915 on Rust 1.100+:
        // Legacy windows_x86_64_msvc import libs (0.39/0.48/0.52) map
        // WaitOnAddress / WakeByAddress* to vertdll.dll (VBS enclave runtime),
        // causing 0xC0000005 in normal Win32 processes.
        // Force all three imports to resolve from api-ms-win-core-synch-l1-2-0.dll
        // via synchronization.lib ahead of dependency import libraries.
        println!("cargo:rustc-link-lib=dylib=synchronization");
        println!("cargo:rustc-link-arg-bins=/INCLUDE:__imp_WaitOnAddress");
        println!("cargo:rustc-link-arg-bins=/INCLUDE:__imp_WakeByAddressSingle");
        println!("cargo:rustc-link-arg-bins=/INCLUDE:__imp_WakeByAddressAll");
    }
    tauri_build::build();
}
