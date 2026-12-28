//! Icon and manifest of the Windows program. Without a resource compiler the
//! program still builds, only its settings window looks old-fashioned.
use std::{env, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=res");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("app.o");
    let gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let done = if gnu {
        ["x86_64-w64-mingw32-windres", "windres"].iter().any(|tool| {
            let run = Command::new(tool).args(["-I", "res", "res/app.rc", "-o"]).arg(&out).status();
            run.is_ok_and(|s| s.success())
        })
    } else {
        let out = out.with_extension("res");
        Command::new("rc").args(["/nologo", "/i", "res", "/fo"]).arg(&out).arg("res/app.rc").status().is_ok_and(|s| s.success())
    };
    if done {
        let file = if gnu { out } else { out.with_extension("res") };
        println!("cargo:rustc-link-arg-bins={}", file.display());
    } else {
        println!("cargo:warning=no resource compiler: building without icon and manifest");
    }
}
