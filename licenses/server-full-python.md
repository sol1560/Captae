# 服务器镜像 full 变体：语音转文字的 Python 环境

由 `deploy/docker/gen-full-licenses.py` 生成（不要手改；做法在那个脚本的开头）。
只在服务器镜像的 `full` 变体里：`/opt/captae/venv`（Python 3.11.2，Debian 12 的），照 `deploy/docker/requirements-full.txt` 装的 23 个包，
都是 PyPI 上现成的 wheel，没有改动。每个包自带的许可证文件随 wheel 一起在镜像里（`site-packages/<包>-<版本>.dist-info/`）。
Captae 只用子进程调用这个环境里的 `captae_whisper.py`，不链接这些代码。

| 包 | 版本 | 许可证 | 主页 |
|---|---|---|---|
| anyio | 4.16.0 | MIT | https://anyio.readthedocs.io/en/latest/ |
| av | 18.1.1 | BSD-3-Clause | https://pyav.basswood.io |
| click | 8.5.1 | BSD-3-Clause | https://github.com/pallets/click/ |
| ctranslate2 | 4.9.1 | MIT | https://opennmt.net |
| faster-whisper | 1.2.1 | MIT | https://github.com/SYSTRAN/faster-whisper |
| filelock | 4.3.2 | MIT | https://github.com/tox-dev/filelock |
| flatbuffers | 25.12.19 | Apache-2.0 | https://google.github.io/flatbuffers/ |
| fsspec | 2026.9.0 | BSD-3-Clause | https://github.com/fsspec/filesystem_spec |
| h11 | 0.16.0 | MIT | https://github.com/python-hyper/h11 |
| hf-xet | 1.8.0 | Apache-2.0 | https://github.com/huggingface/xet-core |
| httpcore2 | 2.17.0 | BSD-3-Clause | https://github.com/pydantic/httpx2 |
| httpx2 | 2.17.0 | BSD-3-Clause | https://github.com/pydantic/httpx2 |
| huggingface_hub | 2.5.0 | Apache-2.0 | https://github.com/huggingface/huggingface_hub |
| idna | 3.20 | BSD-3-Clause | https://github.com/kjd/idna |
| numpy | 2.4.6 | BSD-3-Clause AND 0BSD AND MIT AND Zlib AND CC0-1.0 | https://numpy.org |
| onnxruntime | 1.32.0 | MIT | https://onnxruntime.ai |
| packaging | 26.4 | Apache-2.0 OR BSD-2-Clause | https://github.com/pypa/packaging |
| protobuf | 7.36.2 | BSD-3-Clause | https://developers.google.com/protocol-buffers/ |
| PyYAML | 6.0.4 | MIT | https://pyyaml.org/ |
| tokenizers | 0.23.3 | Apache-2.0 | https://github.com/huggingface/tokenizers |
| tqdm | 4.70.1 | MPL-2.0 AND MIT | https://tqdm.github.io |
| truststore | 0.10.5 | MIT | https://github.com/sethmlarson/truststore |
| typing_extensions | 4.16.0 | PSF-2.0 | https://github.com/python/typing_extensions |

## wheel 里随带的动态库

下面这些不是 Python 代码，是 wheel 的作者编好放在 wheel 里的库（`site-packages/<包>.libs/`），各有各的许可证：

- **av**：`libSvtAv1Enc.so.4.3.0`、`libXau.so.6.0.0`、`libasound.so.2.0.0`、`libavcodec.so.62.28.103`、`libavdevice.so.62.3.103`、`libavfilter.so.11.14.103`、`libavformat.so.62.12.103`、`libavutil.so.60.26.103`、`libdav1d.so.7.0.0`、`libdrm.so.2.4.0`、`libgmp.so.10.5.0`、`libgnutls.so.30.42.0`、`libhogweed.so.7.0`、`libnettle.so.9.0`、`libopus.so.0.11.1`、`libsharpyuv.so.0.1.2`、`libswresample.so.6.3.103`、`libswscale.so.9.5.103`、`libunistring.so.5.2.2`、`libvmaf.so.3.2.0`、`libvpx.so.12.1.0`、`libwebp.so.7.2.0`、`libwebpmux.so.3.1.2`、`libx264.so.165`、`libx265.so.217`、`libxcb-shape.so.0.0.0`、`libxcb-shm.so.0.0.0`、`libxcb-xfixes.so.0.0.0`、`libxcb.so.1.1.0`；libvpl.so.2.17（只在 amd64）
- **ctranslate2**：`libctranslate2.so.4.9.1`、`libgomp.so.1.0.0`
- **numpy**：`libgfortran.so.5.0.0`、`libscipy_openblas64_.so`；libquadmath.so.0.0.0（只在 amd64）

要知道的三样：

- **av（PyAV）带着它自己的一份 FFmpeg**（`libavcodec.so.62` 这一组，FFmpeg 8.x），连同 x264、x265（GPL-2.0-or-later）、
  GnuTLS / Nettle / GMP（LGPL）、dav1d、libvpx、Opus、SVT-AV1、libwebp、libvmaf 等。启用了 x264、x265 的 FFmpeg 整体按 GPL 分发。
  构建脚本和每个库的源码地址：https://github.com/PyAV-Org/pyav-ffmpeg （wheel 里 `av-<版本>.dist-info/sboms/` 有清单）。
  它和镜像里 Captae 自己调用的那份 FFmpeg（`/opt/captae/ffmpeg-shared`，见 `ffmpeg/SOURCE.md`）是两份，互不相干：这一份只有 faster-whisper 读音频时用。
- **numpy 带着 OpenBLAS**（BSD-3-Clause）和 GCC 的运行库 libgfortran、libquadmath（GPL-3.0 带 GCC 运行库例外）；**ctranslate2 带着 libgomp**（同样是 GCC 运行库例外）。
- **onnxruntime 的 wheel 里也有一份 `libonnxruntime.so`**：和镜像里搜画面用的那一份（`/opt/captae/`，见 `onnxruntime/`）逐字节相同，构建镜像时换成了指过去的链接，只占一份。

源码：GPL / LGPL 的那几样（PyAV 带的 FFmpeg、x264、x265、GnuTLS、Nettle、GMP）和 `licenses/README.md` 里别的 GPL 程序一样，
三年内可以通过项目的 GitHub Issues 索取对应版本的完整源码。
