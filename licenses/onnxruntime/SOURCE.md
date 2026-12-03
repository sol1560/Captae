# ONNX Runtime

搜画面（`crates/captae-core/src/vision/`）用它在本机算图、文向量。微软的开源项目，MIT 许可证（`LICENSE`），它自己带的第三方组件见 `ThirdPartyNotices.txt`
（取自官方 1.32.0 发布包，原样）。源码：https://github.com/microsoft/onnxruntime

| 平台 | 用的是哪一份 | 怎么进安装包 |
|---|---|---|
| macOS | 1.31.0，`ort`（Rust 封装，pyke.io）预编译的静态库：`https://cdn.pyke.io/0/pyke:ort-rs/ms@1.31.0/aarch64-apple-darwin+coreml.tar.lzma2`，SHA-256 `4033efca0e6c1606bd2ec3870d4cb19d0dba0ad0160dbfb616e66cae969ed68c`（地址和校验和写在 `ort-sys` 2.0.0-rc.15 的 `build/download/dist.tsv` 里，编译时下载、核对） | 静态链接进 Captae 的程序 |
| Linux | 官方发布的动态库 `libonnxruntime.so.1.32.0`（1.31 以上都行）。Captae 运行时按完整路径加载，找的顺序见 `vision/runtime.rs` | 打包时放在程序旁边（第 2 阶段还没接进 `scripts/build-release-linux.sh`，见 `docs/DESIGN.md` 6.3） |
| Windows | 官方发布的 `onnxruntime.dll` 1.32.0 | 同上，放在程序旁边（还没接进 `scripts/build-release-windows.ps1`） |

官方的动态库在 GitHub 发布页（https://github.com/microsoft/onnxruntime/releases ）和 PyPI 的 `onnxruntime` 包里（`onnxruntime/capi/`）都有，两处是同一份。
