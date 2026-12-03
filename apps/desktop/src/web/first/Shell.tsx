// 登录前那几页共用的外壳：一张和桌面端上手引导一样的卡片（剧照 + 界面片段、标题、导语、内容、底栏），居中放在侧栏那种灰底上。
// 蓝本：项目自己的上手引导卡片（dialogs/onboarding/Tour.tsx）；分步的结构（一步只问一件事、步骤点、底栏右边一个主按钮、最后一页是结果）
// 照 affectUI 的 Stepper Form 和 Onboarding / Website 两个付费模板的版式，只看版式，没有拷代码。
// 卡片的基础样式用 theme.css 和 onboarding.css 里现成的 .cp-ob*，这里只多一层页面（.wb）和手机上的排法，见 ../web.css。
//
// 这几页是独立的页面：不取启动快照、不挂主界面，服务器在没登录时只给这一份。
// 动效（这一步不加，将来照 docs/MOTION.md 配方 i）：卡片进场 200ms（.98 起）；一步换下一步用上手引导翻页的 300ms 模糊交叉淡化；
// 状态行里的内容互换用 parts 的 Swap（弹簧 0.3s）；输错时文本框自带一次轻晃（affectUI TextField）。
import { AlertCircleIcon, CheckmarkCircle02Icon } from "@hugeicons/core-free-icons";
import { type ReactNode, useId } from "react";
import "@/dialogs/onboarding/onboarding.css";
import { t } from "@/i18n";
import { CaptaeLogo, Icon, type HugeIcon } from "@/parts";
import { serverHost } from "../env";
import "../web.css";
import type { Art } from "./scenes";

/** 第一次打开一共几步：认领、通行密钥（含恢复码）、代理、好了 */
export const SETUP_STEPS = 4;

export type ShellProps = {
  art: Art;
  /** 头图上的界面片段要跟着这一页的状态变时传进来（代理测没测、通行密钥创建没有）；不传就用 art 自己的 */
  scene?: ReactNode;
  /** 第一次打开的第几步（从 0 数）；登录页这类不是分步的不传，底栏中间就不画步骤点 */
  step?: number;
  title: string;
  lead?: ReactNode;
  children?: ReactNode;
  /** 底栏左边（返回、先跳过）和右边（主按钮） */
  back?: ReactNode;
  next?: ReactNode;
  /** 内容多的页面：头图压矮，把地方让给内容 */
  low?: boolean;
  /** 提交整张卡片（回车） */
  onSubmit?: () => void;
};

export function Shell({ art, scene, step, title, lead, children, back, next, low, onSubmit }: ShellProps) {
  const id = useId();
  return (
    <div className="cp wb">
      <header className="wb-top">
        <span className="wb-brand">
          <CaptaeLogo size={22} />
          Captae
        </span>
      </header>
      <form
        className="cp-ob wb-card"
        data-art={low ? "low" : undefined}
        aria-labelledby={id}
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          onSubmit?.();
        }}
      >
        <div className="cp-ob-art">
          <img src={art.image} alt="" draggable={false} data-on style={art.at ? { objectPosition: art.at } : undefined} />
          <div className="cp-ob-scene" aria-hidden data-on>
            {scene ?? <art.Scene />}
          </div>
        </div>
        <div className="cp-ob-body wb-body">
          <h1 id={id}>{title}</h1>
          {lead && <p className="lead">{lead}</p>}
          {children}
        </div>
        <div className="cp-ob-foot">
          <span className="cp-ob-back">{back}</span>
          {step != null ? (
            <div className="cp-dots" role="img" aria-label={t("第{n}步，共{total}步", { n: step + 1, total: SETUP_STEPS })}>
              {Array.from({ length: SETUP_STEPS }, (_, i) => (
                <i key={i} data-on={i === step || undefined} />
              ))}
            </div>
          ) : (
            <span />
          )}
          <div className="end">{next}</div>
        </div>
      </form>
      <footer className="wb-bottom">
        <span className="mono">{serverHost()}</span>
      </footer>
    </div>
  );
}

/** 状态行（docs/design/README.md 规矩 4）：浅灰凹面 + 上了色的小图标 + 右边一个下一步按钮。
 *  和上手引导的「一行操作」是同一块（onboarding.css 的 .cp-ob-do）：左边的方块是这一行讲的东西，状态色只上在说明前面的小图标上 */
export function StatusRow({ icon, title, sub, tone, end }: { icon: HugeIcon; title: ReactNode; sub?: ReactNode; tone?: "ok" | "warn" | "err"; end?: ReactNode }) {
  return (
    <div className="cp-ob-do wb-status" role="status">
      <span className="tile">
        <Icon icon={icon} size={18} />
      </span>
      <div className="txt">
        <b>{title}</b>
        {sub && (
          <div className="sub" data-tone={tone}>
            {tone && <Icon icon={tone === "ok" ? CheckmarkCircle02Icon : AlertCircleIcon} size={14} />}
            <span className="line">{sub}</span>
          </div>
        )}
      </div>
      <div className="end">
        <div className="acts">{end}</div>
      </div>
    </div>
  );
}

/** 要点（和上手引导每页的三条要点同一个样子，.cp-ob-item）。d 里可以带代码、链接 */
export function Points({ items }: { items: { icon: HugeIcon; name: string; d: ReactNode }[] }) {
  return (
    <div className="cp-ob-list">
      {items.map((it) => (
        <div className="cp-ob-item" key={it.name}>
          <span className="tile">
            <Icon icon={it.icon} size={19} />
          </span>
          <div>
            <strong>{it.name}</strong>
            <span>{it.d}</span>
          </div>
        </div>
      ))}
    </div>
  );
}

/** 卡片里的注脚（和上手引导每页最下面那句同一个样子） */
export function Note({ children }: { children: ReactNode }) {
  return <p className="cp-ob-note">{children}</p>;
}
