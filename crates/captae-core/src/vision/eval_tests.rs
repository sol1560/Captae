//! 用 S2 的测试集（498 帧、56 条查询，`work/1.0/spikes/s2/`）在正式实现上重算命中率和两道门的表现，和 S2 的结果对。
//! 走的是正式的那条路：图片塔 → 量化成 int8（存库的那种）→ 文字塔 → 减平均向量 → 整数点积打分 → 过门。
//! 要真模型和测试集：设 `CAPTAE_TEST_VISION_MODELS`（见 `model::testkit`），没设就跳过。498 帧要算半分钟左右。

use super::model::testkit::*;
use super::model::Embedder;
use super::search::{self, Lang};
use super::store::Loaded;
use super::{quant, DIM};
use serde_json::Value;
use std::path::Path;

struct Q {
    group: String,
    lang: Lang,
    text: String,
    rel: Vec<usize>,
    ok: Vec<usize>,
}

fn pct(n: usize, d: usize) -> f64 {
    100.0 * n as f64 / d.max(1) as f64
}

#[test]
fn s2_test_set_hit_rates_and_gates() {
    let Some(m) = s2_models("s2_test_set_hit_rates_and_gates") else { return };
    let data = s2_data(&m);
    let frames = lines(&data.join("frames.txt"));
    assert_eq!(frames.len(), 498);
    let qs: Vec<Q> = serde_json::from_slice::<Vec<Value>>(&std::fs::read(data.join("queries.json")).unwrap())
        .unwrap()
        .iter()
        .map(|q| {
            let ids = |k: &str| q[k].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect::<Vec<_>>();
            Q { group: q["group"].as_str().unwrap().into(), lang: if q["lang"] == "zh" { Lang::Zh } else { Lang::En }, text: q["text"].as_str().unwrap().into(), rel: ids("rel"), ok: ids("ok") }
        })
        .collect();
    assert_eq!(qs.len(), 56);
    // 语言是按「有没有汉字」认的：和标注的语言要一致
    assert!(qs.iter().all(|q| search::lang_of(&q.text) == q.lang));

    let e = Embedder::new(int8(&m), vec![]);
    let t = std::time::Instant::now();
    let mut loaded = Loaded::default();
    for (i, f) in frames.iter().enumerate() {
        let v = e.image(Path::new(f)).unwrap();
        // 存库再读回来的那种：772 字节
        let b = quant::pack(&v);
        let (scale, q8) = quant::unpack(&b).unwrap();
        loaded.asset.push(i as i64);
        loaded.at_ms.push(0);
        loaded.scale.push(scale);
        loaded.data.extend_from_slice(q8);
    }
    eprintln!("498 帧算完：{:.1} 秒（含解码、缩放；调试版）", t.elapsed().as_secs_f64());
    assert_eq!(loaded.data.len(), 498 * DIM);

    let t = std::time::Instant::now();
    let scores: Vec<Vec<f32>> = qs
        .iter()
        .map(|q| {
            let mut v = e.text(&q.text).unwrap();
            search::debias(&mut v, q.lang);
            search::scores(&loaded, &v)
        })
        .collect();
    eprintln!("56 条查询算完：{:.2} 秒", t.elapsed().as_secs_f64());

    // ---- 命中率：前 k 里有标了算对的（严格口径，只认 rel）
    let hit = |i: usize, k: usize| search::top_k(&scores[i], k).iter().any(|(f, _)| qs[i].rel.contains(f));
    let rate = |groups: &[&str], lang: Lang, k: usize| {
        let idx: Vec<usize> = (0..qs.len()).filter(|i| groups.contains(&qs[*i].group.as_str()) && qs[*i].lang == lang).collect();
        (idx.iter().filter(|i| hit(**i, k)).count(), idx.len())
    };
    let (z1, zn) = rate(&["main"], Lang::Zh, 1);
    let (z5, _) = rate(&["main"], Lang::Zh, 5);
    let (e1, en) = rate(&["main"], Lang::En, 1);
    let (e5, _) = rate(&["main"], Lang::En, 5);
    eprintln!("主集 15 对：中文 前 1 {z1}/{zn}（{:.0}%）前 5 {z5}/{zn}（{:.0}%）；英文 前 1 {e1}/{en}（{:.0}%）前 5 {e5}/{en}（{:.0}%）", pct(z1, zn), pct(z5, zn), pct(e1, en), pct(e5, en));
    eprintln!("S2 的数（base-224 int8，α = 0.5）：中文 80 / 87，英文 93 / 100");
    let all = ["main", "extra"];
    let (az1, azn) = rate(&all, Lang::Zh, 1);
    let (az5, _) = rate(&all, Lang::Zh, 5);
    let (ae1, aen) = rate(&all, Lang::En, 1);
    let (ae5, _) = rate(&all, Lang::En, 5);
    eprintln!("全部 20 对：中文 前 1 {az1}/{azn} 前 5 {az5}/{azn}；英文 前 1 {ae1}/{aen} 前 5 {ae5}/{aen}（S2：中文 85 / 90，英文 90 / 100）");
    for q in (0..qs.len()).filter(|i| qs[*i].group != "neg" && !hit(*i, 5)) {
        let first = search::top_k(&scores[q], 498).iter().position(|(f, _)| qs[q].rel.contains(f)).map(|p| p + 1);
        eprintln!("  没进前 5：「{}」，第一个对的排第 {first:?}", qs[q].text);
    }
    assert_eq!((zn, en, azn, aen), (15, 15, 20, 20));
    // 允许差一条查询（S2：中文前 5 是 13/15，英文前 5 是 15/15；前 1 是 12/15、14/15）
    assert!(z5 >= 12, "中文前 5 {z5}/15");
    assert!(e5 >= 14, "英文前 5 {e5}/15");
    assert!(z1 >= 11 && e1 >= 13, "前 1：中文 {z1}/15，英文 {e1}/15");

    // ---- 两道门（S2 第 8 节）
    for lang in [Lang::Zh, Lang::En] {
        let name = if lang == Lang::Zh { "中文" } else { "英文" };
        let pos: Vec<usize> = (0..qs.len()).filter(|i| qs[*i].group != "neg" && qs[*i].lang == lang).collect();
        let neg: Vec<usize> = (0..qs.len()).filter(|i| qs[*i].group == "neg" && qs[*i].lang == lang).collect();
        assert_eq!((pos.len(), neg.len()), (20, 8));
        // 库里没有的 8 条：过了门还出东西的有几条
        let leaked: Vec<(&str, f32)> = neg.iter().filter_map(|i| search::gate(&scores[*i], lang).first().map(|h| (qs[*i].text.as_str(), h.1))).collect();
        // 有答案的 20 条：只看下限，还出得了对的有几条；两道门都过，还出得了对的有几条、平均显示几张、显示的里面对的（rel 和 ok）占多少
        let floor_keeps = pos.iter().filter(|i| qs[**i].rel.iter().any(|f| scores[**i][*f] >= lang.floor())).count();
        let (mut keeps, mut shown, mut good) = (0, 0, 0);
        for i in &pos {
            let g = search::gate(&scores[*i], lang);
            keeps += g.iter().any(|(f, _)| qs[*i].rel.contains(f)) as usize;
            shown += g.len();
            good += g.iter().filter(|(f, _)| qs[*i].rel.contains(f) || qs[*i].ok.contains(f)).count();
        }
        eprintln!(
            "{name}的两道门：没答案的 8 条挡掉 {} 条{}；有答案的 20 条里只看下限留下 {floor_keeps} 条，两道门都过还出得了对的 {keeps} 条，平均显示 {:.1} 张，对的占 {:.0}%",
            8 - leaked.len(),
            if leaked.is_empty() { String::new() } else { format!("（漏过去的：{leaked:?}）") },
            shown as f64 / 20.0,
            pct(good, shown)
        );
        match lang {
            // S2：下限 0.12 挡掉 7/8（漏「滑雪的人」），留下 19/20；加分差以后 18/20、平均 9.2 张、对的 54%
            Lang::Zh => {
                eprintln!("  S2：挡掉 7 条（漏「滑雪的人」0.147），只看下限留下 19 条，两道门 18 条、平均 9.2 张、对的 54%");
                assert!(leaked.len() <= 2, "中文漏过去 {leaked:?}");
                assert!(floor_keeps >= 18 && keeps >= 17, "中文留下 {floor_keeps} / {keeps}");
            }
            // S2：下限 0.165 挡掉 8/8，留下 20/20；加分差以后 20/20、平均 4.2 张、对的 98%
            Lang::En => {
                eprintln!("  S2：挡掉 8 条，只看下限留下 20 条，两道门 20 条、平均 4.2 张、对的 98%");
                assert!(leaked.len() <= 1, "英文漏过去 {leaked:?}");
                assert!(floor_keeps >= 19 && keeps >= 19, "英文留下 {floor_keeps} / {keeps}");
            }
        }
    }

    // ---- 量化前后的分数误差（S2 第 7 节：0.0053 / 0.0056）：拿没量化的图片向量再算一遍对照
    let mut worst = 0f32;
    for (i, f) in frames.iter().enumerate().step_by(7) {
        let v = e.image(Path::new(f)).unwrap();
        for (qi, q) in qs.iter().enumerate().step_by(5) {
            let mut t = e.text(&q.text).unwrap();
            search::debias(&mut t, q.lang);
            worst = worst.max((quant::dot_f32(&t, &v) - scores[qi][i]).abs());
        }
    }
    eprintln!("量化（图片向量和查询都量化成 int8）前后分数最大差 {worst:.4}（S2：0.0056）");
    assert!(worst < 0.01);

    // ---- 一次查询多久：打分 + 过门，498 帧和一千帧
    let v = {
        let mut v = e.text("a rocket launch").unwrap();
        search::debias(&mut v, Lang::En);
        v
    };
    let mut big = Loaded::default();
    for _ in 0..3 {
        big.asset.extend_from_slice(&loaded.asset);
        big.at_ms.extend_from_slice(&loaded.at_ms);
        big.scale.extend_from_slice(&loaded.scale);
        big.data.extend_from_slice(&loaded.data);
    }
    for l in [&loaded, &big] {
        let t = std::time::Instant::now();
        for _ in 0..50 {
            std::hint::black_box(search::gate(&search::scores(l, &v), Lang::En));
        }
        eprintln!("{} 帧：打分加过门一次 {:.3} 毫秒", l.len(), t.elapsed().as_secs_f64() * 1000.0 / 50.0);
    }
    let t = std::time::Instant::now();
    for _ in 0..20 {
        std::hint::black_box(e.text("a rocket launch").unwrap());
    }
    eprintln!("文字塔算一条查询 {:.1} 毫秒", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
}
