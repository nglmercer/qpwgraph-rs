fn main() {
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        let assets = std::path::Path::new("../../apps/desktop/dist");
        assert!(
            assets.join("index.html").is_file(),
            "Missing WebView assets. Run bun install --frozen-lockfile and bun run build:web in apps/desktop first."
        );
        println!("cargo:rerun-if-changed={}", assets.display());
    }
}
