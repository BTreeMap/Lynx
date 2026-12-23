use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // `sqlx::migrate!` embeds them, cargo does not see it.
    println!("cargo:rerun-if-changed=migrations");

    let frontend_dir = PathBuf::from("frontend");
    if frontend_dir.exists() && frontend_dir.join("package.json").exists() {
        println!("cargo:rerun-if-changed=frontend/src");
        println!("cargo:rerun-if-changed=frontend/package.json");
        println!("cargo:rerun-if-changed=frontend/vite.config.ts");

        let npm_available = Command::new("npm").arg("--version").output().is_ok();

        if npm_available {
            println!("cargo:warning=Building frontend with npm...");

            let install_status = Command::new("npm")
                .arg("install")
                .current_dir(&frontend_dir)
                .status()
                .expect("Failed to run npm install");

            if !install_status.success() {
                panic!("npm install failed");
            }

            let build_status = Command::new("npm")
                .arg("run")
                .arg("build")
                .current_dir(&frontend_dir)
                .status()
                .expect("Failed to run npm build");

            if !build_status.success() {
                panic!("npm build failed");
            }

            println!("cargo:warning=Frontend built successfully");
        } else {
            println!("cargo:warning=npm not found, skipping frontend build. Static files will need to be provided separately.");
        }
    }
}
