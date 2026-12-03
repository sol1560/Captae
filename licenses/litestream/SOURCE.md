# Litestream 0.5.19

- 许可证：Apache-2.0，全文见 `LICENSE`（来自 https://github.com/benbjohnson/litestream/blob/v0.5.19/LICENSE）
- 只在 Cloudflare Containers 的服务器镜像里（`deploy/cloudflare/Dockerfile`），用官方发布的二进制，原样，没有改动。
  它是独立的程序：容器启动时把素材库取回来，运行时把库的改动持续复制到对象存储，退出时做最后一次同步。Captae 不链接它的代码

| 平台 | 官方文件 | SHA256 | 装好以后在 |
|---|---|---|---|
| Linux（x86_64，Cloudflare 上跑的） | `litestream-0.5.19-linux-x86_64.tar.gz` | `35d6df14ea5462e442a56f819318a6fd305ae7d9f8a5d9b71b27662124c2ec87` | `/opt/captae/litestream` |
| Linux（arm64，只给本机试的时候用） | `litestream-0.5.19-linux-arm64.tar.gz` | `031b0929c903a52b3a90177f16c168b837bd01978027237806fdca88bbd970f9` | `/opt/captae/litestream` |

- 校验和和官方 `checksums.txt` 里的一致（2026-12-03 核对），构建镜像时再核对一次（`ADD --checksum`）
- 上游源码和发布页：https://github.com/benbjohnson/litestream/releases/tag/v0.5.19
