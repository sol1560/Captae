# 搜画面用的模型：SigLIP 2 base（patch16，224）

不在安装包里。用户在 Captae 里点「下载」（设置 › 搜索，或者第一次搜画面时）才从 Hugging Face 下载到这台电脑的数据目录（`models/vision/`），
只在本机用，画面不会发给任何服务。

| | |
|---|---|
| 模型 | SigLIP 2 base，patch size 16，224 px，多语言（`google/siglip2-base-patch16-224`） |
| 作者 | Google（SigLIP 2 / big_vision） |
| 论文 | Tschannen et al., “SigLIP 2: Multilingual Vision-Language Encoders with Improved Semantic Understanding, Localization, and Dense Features”, arXiv:2502.14786, 2025；Zhai et al., “Sigmoid Loss for Language Image Pre-Training”, arXiv:2303.15343, 2023 |
| 代码 | https://github.com/google-research/big_vision |
| 许可证 | Apache License 2.0（https://www.apache.org/licenses/LICENSE-2.0 ）。作者的说明（big_vision 的 `README_siglip2.md`）写的是「软件 Apache-2.0，其他材料 CC BY 4.0」（https://creativecommons.org/licenses/by/4.0/legalcode ），没有明说权重算哪一类；Hugging Face 上谷歌自己的模型页标的是 Apache-2.0。这里把作者、来源、许可证和做过的改动都列出来，两种许可证的署名要求都照顾到 |
| 下载的是哪一份 | ONNX 转换版 `onnx-community/siglip2-base-patch16-224-ONNX`，提交 `ba1f3b0843f24bc5417d38e19c37b287d719b2f4`：`onnx/vision_model_int8.onnx`、`onnx/text_model_int8.onnx`（int8 量化）、`tokenizer.json`。地址和 SHA-256 写在 `crates/captae-core/src/vision/manifest.json` |
| 改动 | 转成 ONNX 并量化成 int8 是 `onnx-community` 做的（不是原作者发布的，仓库页没有写许可证，也没有转换记录）。Captae 下载以后只把两个 .onnx 改存成「图 + 外部数据文件」，内容不变；向量算出来以后量化成 int8 存进素材库 |

背景词库（`crates/captae-core/src/vision/data/bank.txt`，60 对中英短语）和用它算出来的两个平均向量是 Captae 自己的。
