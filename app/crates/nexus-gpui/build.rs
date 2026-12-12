//! Stubs de linkagem para distros runtime-only (Void, nesta máquina):
//! o GPUI linka `-lxcb`, `-lxkbcommon` e `-lxkbcommon-x11`, mas os symlinks
//! de desenvolvimento (`libxcb.so` etc.) só vêm nos pacotes `-devel`. As
//! libs versionadas (`libxcb.so.1`…) estão instaladas — então criamos
//! symlinks só-de-linkagem em `OUT_DIR` apontando para elas. Nada disto é
//! necessário onde os `-devel` existem; nesse caso o stub nem é criado.

use std::path::PathBuf;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let stub = out.join("stub-libs");
    let mut made_any = false;

    for (name, versioned) in [
        ("libxcb.so", "libxcb.so.1"),
        ("libxkbcommon.so", "libxkbcommon.so.0"),
        ("libxkbcommon-x11.so", "libxkbcommon-x11.so.0"),
    ] {
        for dir in ["/usr/lib", "/lib", "/usr/lib64"] {
            let link = PathBuf::from(dir).join(name);
            let target = PathBuf::from(dir).join(versioned);
            if link.exists() {
                break; // já há o symlink de desenvolvimento de verdade
            }
            if target.exists() {
                let _ = std::fs::create_dir_all(&stub);
                let dst = stub.join(name);
                let _ = std::fs::remove_file(&dst);
                #[cfg(unix)]
                {
                    if std::os::unix::fs::symlink(&target, &dst).is_ok() {
                        made_any = true;
                    }
                }
                break;
            }
        }
    }
    if made_any {
        println!("cargo:rustc-link-search=native={}", stub.display());
    }
}
