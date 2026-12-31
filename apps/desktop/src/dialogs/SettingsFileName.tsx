// 设置 › 下载：「文件名」和「把标题和封面写进文件」。桌面端和网页版都用（Settings.tsx、web/Settings.tsx）。
// 文件名选现成的几种，或者自己写一行模板；下面那句小字是照现在的写法算出来的例子（lib/fileName.ts，和核心库同一个规则）。
import { useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { TextField } from "@/components/ui/text-field";
import { N_, t } from "@/i18n";
import { NAME_KEYS, renderName } from "@/lib/fileName";
import { setSettings } from "@/lib/store";
import type { Settings } from "@/lib/types";
import { Collapse } from "@/parts";
import "./settings-filename.css";

const CUSTOM = "custom";

/** 现成的几种。空 = 只有标题（默认） */
const PRESETS = [
  { value: "", label: N_("标题§文件名") },
  { value: "{author} - {title}", label: N_("作者 - 标题§文件名") },
  { value: "{date} {title}", label: N_("日期 标题§文件名") },
  { value: "{part}", label: N_("只要分集名§文件名") },
  { value: "{author}/{title}", label: N_("按作者分文件夹") },
  { value: "{site}/{title}", label: N_("按网站分文件夹") },
];

const KEY_NAMES = {
  title: N_("标题§文件名"),
  author: N_("作者§文件名"),
  date: N_("日期§文件名"),
  site: N_("网站§文件名"),
  id: N_("编号§文件名"),
  quality: N_("清晰度§文件名"),
  part: N_("分集名§文件名"),
};

export function FileNameSettings({ s }: { s: Settings }) {
  const saved = s.nameTemplate ?? "";
  const known = PRESETS.some((p) => p.value === saved);
  // 选了「自定义」、还没改成别的写法时，存的那份可能正好是现成的某一种：记着是他自己选的
  const [own, setOwn] = useState(!known);
  const [draft, setDraft] = useState(saved || "{title}");
  const input = useRef<HTMLInputElement>(null);
  const custom = own || !known;
  const save = (v: string) => {
    const next = v.trim() === "{title}" ? "" : v.trim();
    if (next !== saved) setSettings({ nameTemplate: next });
  };
  const sample = { title: t("雨后的第一个早晨§文件名例子里的视频标题"), author: t("小林§文件名例子里的作者"), date: "2026-12-30", site: "YouTube", id: "aqz-KE-bpKQ", quality: "1080p" };
  const sampled = { ...sample, part: `p02 ${sample.title}` };
  const example = `${renderName(custom ? draft : saved, sampled).join(" › ")}.mp4`;

  // 插在光标那里，插完光标停在后面
  const insert = (key: string) => {
    const el = input.current;
    const [a, b] = [el?.selectionStart ?? draft.length, el?.selectionEnd ?? draft.length];
    const next = `${draft.slice(0, a)}{${key}}${draft.slice(b)}`;
    setDraft(next);
    save(next);
    const at = a + key.length + 2;
    requestAnimationFrame(() => {
      el?.focus();
      el?.setSelectionRange(at, at);
    });
  };

  return (
    <>
      <div id="set-name">
        <div className="cp-set-row">
          <div>
            <b>{t("文件名")}</b>
            <small className="cp-name-eg">{t("例：{name}", { name: example })}</small>
          </div>
          <Select
            size="sm"
            aria-label={t("文件名")}
            className="cp-set-select"
            value={custom ? CUSTOM : saved}
            onChange={(v) => {
              setOwn(v === CUSTOM);
              if (v === CUSTOM) setDraft(saved || "{title}");
              else setSettings({ nameTemplate: v });
            }}
            options={[...PRESETS.map((p) => ({ value: p.value, label: t(p.label) })), { value: CUSTOM, label: t("自定义§文件名") }]}
          />
        </div>
        <Collapse open={custom}>
          <div className="cp-name-own">
            <TextField
              ref={input}
              size="sm"
              aria-label={t("文件名的写法")}
              value={draft}
              inputClassName="mono"
              spellCheck={false}
              autoComplete="off"
              hint={t("用 / 分出子文件夹。没有作者、日期的视频会自动去掉那一项")}
              onChange={(e) => setDraft(e.target.value)}
              onBlur={() => save(draft)}
              onKeyDown={(e) => e.key === "Enter" && save(draft)}
            />
            <div className="cp-name-keys" role="group" aria-label={t("插入")}>
              {NAME_KEYS.map((k) => (
                <Button key={k} variant="secondary" size="sm" className="cp-pill" onMouseDown={(e) => e.preventDefault()} onClick={() => insert(k)}>
                  {t(KEY_NAMES[k])}
                </Button>
              ))}
            </div>
          </div>
        </Collapse>
      </div>
      <div className="cp-set-sw">
        <Switch
          placement="end"
          label={t("把标题和封面写进文件")}
          description={t("作者、日期、章节也一起写，在别的播放器和媒体库里能看到。画面和声音不变")}
          checked={s.embedInfo ?? true}
          onChange={(e) => setSettings({ embedInfo: e.target.checked })}
        />
      </div>
    </>
  );
}
