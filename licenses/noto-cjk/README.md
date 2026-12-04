# Noto Sans CJK（服务器镜像里的中日韩字体）

- 是什么：`NotoSansCJK-Regular.ttc`（思源黑体的 Google 发行版，常规体一个文件，里面有简体、繁体、香港、日文、韩文五种字形），
  19,484,784 字节，SHA256 `b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a`
- 在哪：只在服务器镜像（`deploy/docker/`）里，`/usr/share/fonts/opentype/noto/`。桌面端的安装包不带（用系统的字体）
- 用来做什么：烧录字幕时画中日韩文字（`crates/captae-core/src/ffmpeg.rs` 按文字指定 Noto Sans CJK SC / JP / KR）
- 许可证：SIL Open Font License 1.1，全文和版权行见旁边的 `copyright.txt`
  （Debian 包 `fonts-noto-cjk` 1:20220127+repack1-1 的版权文件原样；镜像里另有一份在 `/usr/share/doc/fonts-noto-cjk/copyright`）
- 来源：Debian 12 的 `fonts-noto-cjk` 包，构建镜像时用 `apt-get download` 取、只拿这一个字体文件和包里的字体配置
  （`70-fonts-noto-cjk.conf`），文件没有改动。上游：https://github.com/googlefonts/noto-cjk （Sans 2.004）
- 字体名没有改，也没有单独拿出来卖：OFL 的「保留名称」和「不得单独出售」两条不受影响
