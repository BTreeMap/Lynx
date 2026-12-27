//! Builds `frontend/dist`, which `rust-embed` puts into binary.
//! `LYNX_SKIP_FRONTEND_BUILD=1`: takes `dist` as it is.

use std::path::Path;
use std::process::Command;

fn main() {
    let frontend = Path::new("frontend");
    let dist = frontend.join("dist");

    for path in [
        "frontend/src",
        "frontend/index.html",
        "frontend/package.json",
        "frontend/package-lock.json",
        "frontend/vite.config.ts",
        "frontend/tsconfig.json",
        "frontend/tsconfig.app.json",
        "frontend/tsconfig.node.json",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=LYNX_SKIP_FRONTEND_BUILD");
    // `sqlx::migrate!` embeds them, cargo does not see it.
    println!("cargo:rerun-if-changed=migrations");

    let skip = std::env::var_os("LYNX_SKIP_FRONTEND_BUILD").is_some();

    if skip {
        ensure_dist_exists(&dist);
        return;
    }

    if !frontend.join("package.json").exists() {
        warn("frontend/package.json not found; skipping frontend build");
        ensure_dist_exists(&dist);
        return;
    }

    match build_frontend(frontend) {
        Ok(()) => {}
        Err(message) => {
            warn(&format!("frontend build skipped: {message}"));
            ensure_dist_exists(&dist);
        }
    }
}

fn build_frontend(frontend: &Path) -> Result<(), String> {
    let npm = std::env::var("NPM").unwrap_or_else(|_| "npm".to_owned());

    if !frontend.join("node_modules").exists() {
        run(&npm, &["ci"], frontend).map_err(|e| format!("`npm ci` failed: {e}"))?;
    }

    run(&npm, &["run", "build"], frontend).map_err(|e| format!("`npm run build` failed: {e}"))?;
    Ok(())
}

fn run(program: &str, args: &[&str], dir: &Path) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .current_dir(dir)
        .status()
        .map_err(|e| format!("could not launch `{program}`: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program}` exited with {status}"))
    }
}

fn ensure_dist_exists(dist: &Path) {
    if dist.join("index.html").exists() {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(dist) {
        warn(&format!("could not create {}: {e}", dist.display()));
        return;
    }
    let placeholder = "<!doctype html><html lang=\"en\"><head><meta charset=\"UTF-8\">\
<title>Lynx</title></head><body><p>Frontend not built. Run \
<code>npm run build</code> in <code>frontend/</code>.</p></body></html>\n";
    if let Err(e) = std::fs::write(dist.join("index.html"), placeholder) {
        warn(&format!("could not write placeholder index.html: {e}"));
    }
}

fn warn(message: &str) {
    println!("cargo:warning={message}");
}
