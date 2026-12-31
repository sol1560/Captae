// 只有一行的标题。分 P 视频放不下时截整套的标题，留住「p19 课本解读」（lib/partTitle.ts）；别的视频照旧从后面截。
import { splitPart } from "@/lib/partTitle";
import "./part-title.css";

export function PartTitle({ title, urls }: { title: string; urls: (string | null | undefined)[] }) {
  const s = splitPart(title, ...urls);
  if (!s) return <>{title}</>;
  return (
    <span className="cp-ptitle">
      <span className="h">{s[0]}</span>
      <span className="p">{` ${s[1]}`}</span>
    </span>
  );
}
