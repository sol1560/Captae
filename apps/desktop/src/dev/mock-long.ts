// 演示数据 · 长标题（网址带 &long）：看下载列表、素材库卡片、详情、上传卡遇到很长的标题会不会被挤坏。
// 一条很长的中文标题、一条很长的英文文件名（没有空格，最容易撑破版面的那种）。
export const LONG = new URLSearchParams(location.search).has("long");
export const LONG_ZH = "【4K 修复版】Sintel 完整版短片：Blender 基金会第三部开放电影，中英双语字幕，附导演评论音轨和四十分钟的制作花絮（2010 年阿姆斯特丹首映场录像）";
export const LONG_EN = "Tears.of.Steel.2012.Blender.Foundation.Mango.Open.Movie.2160p.UHD.HDR10.HEVC.10bit.DTS-HD.MA.5.1.Directors.Commentary.Remastered-OPENMOVIE.mkv";
