//! ONNX Runtime 的动态库在哪（只有 Linux、Windows 用得上：macOS 是静态链接进来的，见 Cargo.toml）。
//!
//! 为什么运行时加载（`work/1.0/spikes/s2/RESULT.md` 第 12 节第 4 条）：`ort` 预编译的静态库要 glibc 2.38，Linux 的安装包是在
//! Ubuntu 22.04（2.35）上打的，链接不上；微软官方的动态库（manylinux，glibc 2.28 起）能用。Windows 的 System32 里有一个系统自带的
//! 旧版 `onnxruntime.dll`，按名字找会加载到它，所以一律按完整路径加载。
//!
//! 依次找：环境变量 `CAPTAE_ORT_DYLIB`（测试、自己装的）→ 程序旁边（安装包带的）→ 附带程序的目录（ffmpeg 所在的那个）→
//! 数据目录的 `models/vision/runtime/`。库本身是 MIT 的，用官方发布的 1.31 以上（`ort` 的 `api-31`；S2 用 1.32.0 验证的）。

use std::path::{Path, PathBuf};

/// 指定动态库位置的环境变量
pub const DYLIB_ENV: &str = "CAPTAE_ORT_DYLIB";

/// 这个文件名是不是 ONNX Runtime 的动态库
fn is_lib(name: &str) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case("onnxruntime.dll")
    } else if cfg!(target_os = "macos") {
        name.starts_with("libonnxruntime") && name.ends_with(".dylib")
    } else {
        // libonnxruntime.so、libonnxruntime.so.1、libonnxruntime.so.1.32.0
        name == "libonnxruntime.so" || name.starts_with("libonnxruntime.so.")
    }
}

/// 在一个目录里找（不往下一层找）。有几个时取名字最长的（带完整版本号的那个是真文件，别的常常是指向它的链接）
fn in_dir(dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(is_lib)).collect();
    found.sort_by_key(|p| std::cmp::Reverse(p.as_os_str().len()));
    found.into_iter().next()
}

/// 找动态库。`extra` 是调用方另外知道的目录（附带程序的目录、数据目录里的 runtime）。找不到回 None
pub fn find(extra: &[PathBuf]) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(DYLIB_ENV).map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        dirs.push(d.clone());
        dirs.push(d.join("lib"));
        // Linux 的安装包：程序在 /usr/bin，资源在 /usr/lib/<名字>/
        dirs.push(d.join("../lib/Captae"));
        dirs.push(d.join("../lib/captae"));
    }
    dirs.extend(extra.iter().cloned());
    dirs.iter().find_map(|d| in_dir(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_library_by_name_in_given_dirs() {
        let dir = tempfile::tempdir().unwrap();
        assert!(in_dir(dir.path()).is_none());
        let names: &[&str] = if cfg!(windows) { &["onnxruntime.dll"] } else if cfg!(target_os = "macos") { &["libonnxruntime.dylib", "libonnxruntime.1.32.0.dylib"] } else { &["libonnxruntime.so", "libonnxruntime.so.1.32.0"] };
        std::fs::write(dir.path().join("readme.txt"), b"x").unwrap();
        std::fs::write(dir.path().join("libonnxruntime_providers_shared.txt"), b"x").unwrap();
        for n in names {
            std::fs::write(dir.path().join(n), b"x").unwrap();
        }
        let got = in_dir(dir.path()).unwrap();
        assert_eq!(got.file_name().unwrap().to_str().unwrap(), *names.last().unwrap());
        assert!(is_lib(names[0]) && !is_lib("libonnxruntime_providers_shared.so") && !is_lib("onnxruntime.pdb"));
    }
}
