fn main() {
    // Common-Controls v6 is required by the native folder picker (TaskDialogIndirect)
    // and gives the modern visual style; PerMonitorV2 DPI awareness keeps physical
    // pixel coordinates consistent on mixed-DPI multi-monitor setups.
    let windows = tauri_build::WindowsAttributes::new()
        .app_manifest(include_str!("windows-app-manifest.xml"));
    let attributes = tauri_build::Attributes::new().windows_attributes(windows);
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
