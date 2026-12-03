# ONNX Runtime

搜画面（`crates/captae-core/src/vision/`）用它在本机算图、文向量。微软的开源项目，MIT 许可证（`LICENSE`），它自己带的第三方组件见 `ThirdPartyNotices.txt`
（取自官方 1.32.0 发布包，原样；和 PyPI 上 `onnxruntime` 1.32.0 的 wheel 里 `onnxruntime/LICENSE`、`onnxruntime/ThirdPartyNotices.txt` 逐字节一样）。源码：https://github.com/microsoft/onnxruntime

| 平台 | 用的是哪一份 | 怎么进安装包 |
|---|---|---|
| macOS | 1.31.0，`ort`（Rust 封装，pyke.io）预编译的静态库：`https://cdn.pyke.io/0/pyke:ort-rs/ms@1.31.0/aarch64-apple-darwin+coreml.tar.lzma2`，SHA-256 `4033efca0e6c1606bd2ec3870d4cb19d0dba0ad0160dbfb616e66cae969ed68c`（地址和校验和写在 `ort-sys` 2.0.0-rc.15 的 `build/download/dist.tsv` 里，编译时下载、核对） | 静态链接进 Captae 的程序 |
| Linux | 官方 1.32.0 的动态库 `libonnxruntime.so.1.32.0`（1.31 以上都行），原样不改。Captae 运行时按完整路径加载，找的顺序见 `vision/runtime.rs` | `scripts/fetch-sidecars-linux.sh` 取，deb 和 AppImage 里都在 `/usr/lib/Captae/libonnxruntime.so.1.32.0`（和别的附带程序平铺在一起） |
| Windows | 官方 1.32.0 的 `onnxruntime.dll`（带微软的签名），原样不改 | `scripts/fetch-sidecars-windows.ps1` 取，在安装目录的 `lib\onnxruntime.dll` |

## 各平台算哪种精度的模型（2026-12-03）

同一份 int8 量化的模型，上表里 macOS 的那一份（静态 1.31.0，和官方 1.32.0 的 Python 包）算得对，Linux（arm64、x86_64）和 Windows 的官方 1.32.0 算不对
（图片向量对 fp32 的余弦只有 0.64–0.91；Linux arm64 上 1.31.1 也一样），不报错。原因没有查到底，出在运行库算量化算子的那一步。
所以 Captae 在 macOS 上用 int8 的模型，在 Linux、Windows 上用 fp16 的；模型下好以后先自检（`vision/selfcheck.rs`），记录里带着运行库自己报的版本和编译信息，
**换了这里的库（升版本、换来源）以后自检会重做**。量到的数和表在 `docs/DESIGN.md` 6.3。升级 ONNX Runtime 时值得重新量一次 int8：哪天它在别的平台上也对了，下载量能小一半。

## Linux、Windows 的动态库从哪取、怎么核对（2026-12-03）

取自微软发在 PyPI 上的 `onnxruntime` 1.32.0（发布者 Microsoft Corporation，2026-11-13 上传）。wheel 就是一个 zip，只留 `onnxruntime/capi/` 里那一个库文件。
脚本里写死两层 SHA-256：wheel 的（PyPI 公布的值，准备时再问一次 `https://pypi.org/pypi/onnxruntime/1.32.0/json` 对照）和库文件自己的（2026-12-03 下载后算的）。

| 平台 | wheel | wheel 的 SHA-256 | 库文件 | 库文件的 SHA-256 | 大小 |
|---|---|---|---|---|---|
| Linux x86_64 | `onnxruntime-1.32.0-cp312-cp312-manylinux_2_28_x86_64.whl` | `99e1074c4b2197accd5073052a465361be17b89c093b8ffb6e6bd8f986c52df8` | `libonnxruntime.so.1.32.0` | `6c1585d1bbf45b0712ea4a21b705c5fcb4ba04ff2e30f1fbf81a49faf658638f` | 34.8 MB |
| Linux aarch64（只用来在 Apple Silicon 的 Docker 里验证脚本） | `onnxruntime-1.32.0-cp312-cp312-manylinux_2_28_aarch64.whl` | `e36c187006e7a7c8b8d6d57f1a209dd63f52430dca6c282b177718ad6b841054` | `libonnxruntime.so.1.32.0` | `49852228a93995158b2a813d4df487d47a1b76b0eaa894507ef49e91b6d7954a` | 27.2 MB |
| Windows x64 | `onnxruntime-1.32.0-cp312-cp312-win_amd64.whl` | `efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40` | `onnxruntime.dll` | `443c0065fcdba17618ddef05050308f4b471893c5c7da0337d6957c9073ad8a7` | 22.7 MB |

- Linux 的两个库只依赖 glibc（最高要 2.28）、libstdc++（最高要 GLIBCXX_3.4.22）、libgcc_s，wheel 里就是带完整版本号的真文件，没有那一串链接。
  aarch64 的 cp312、cp313 两个 wheel 里这个库是同一份（校验值一样）。
- Windows 的 DLL 版本资源是 `1.32.0.20261112.6.fab30a4`，带微软的 Authenticode 签名。各个 Python 版本的 wheel 里这个 DLL **不是同一份**
  （cp312 和 cp313 的链接时间戳、签名都不一样，去掉签名以后内容也不一样），所以脚本钉死 cp312 这一个。
  它依赖微软 VC++ 运行库（`MSVCP140.dll`、`MSVCP140_1.dll`、`VCRUNTIME140.dll`、`VCRUNTIME140_1.dll`），安装包不带。
- **没有用 GitHub 发布页的包**（`onnxruntime-linux-x64-1.32.0.tgz` 这些）：2026-12-03 这一天 `github.com/microsoft/onnxruntime` 整个仓库打不开
  （网页、发布页、接口、`git ls-remote` 都是 404；同一时间微软别的仓库、GitHub 状态页都正常），没法下载、也没法拿它的摘要来对照。
  所以「GitHub 发布页的那一份和 PyPI 的是同一份」这句话这次没能核对；仓库恢复以后想换来源，要重新算校验值。
