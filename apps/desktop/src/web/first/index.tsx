// 登录前的独立页面的入口：按服务器说的状态画其中一页。演示构建里用网址选：?mock&web=<页面>&st=<状态>。
//
//   claim            W1 输认领码                  st=wrong 输错了
//   passkey          W2 设通行密钥                st=wait 等系统窗口、st=failed 取消了或失败了
//   recovery         W2 存恢复码                  st=saved 勾了「存好了」
//   proxy            W3 填代理                    st=testing 测试中、ok 能用、bad 连不上代理、verify 连上了但 YouTube 还是要验证
//   done             W4 好了
//   login            W5 登录                      st=wait、failed
//   login-recovery   W5 用恢复码登录              st=wrong、locked
//   insecure         W6 局域网 IP 下（配合 &origin=http://192.168.1.9:8787）
//   loopback         W6 127.0.0.1 下（配合 &origin=http://127.0.0.1:8787）
//   password-setup   W6 设访问密码                st=short
//   password-login   W6 用访问密码登录            st=wrong
//   approve          X1 浏览器插件来连接          st=done 允许以后
//
// 点按钮会照真的顺序走到下一页（认领 → 通行密钥 → 恢复码 → 代理 → 好了 → 主界面），演示里「进入主界面」是换成 ?mock&web 重新打开。
//
// 换页的动效（Shell.tsx 开头有全部的数）：这几页共用一张卡片（Frame），换页时卡片不动，里面的内容带方向地交叉淡化。
// 旧的一页要留到淡出完，所以包一层 AnimatePresence；往后走还是往回走按下面 ORDER 里的先后算，经 custom 交给退场的那一页。
import { AnimatePresence, MotionConfig } from "motion/react";
import { useState, type ReactNode } from "react";
import { MOCK, passkeyEnv } from "../env";
import { setupPage } from "./api";
import { Approve, Approved, Insecure, Login, LoginRecovery, Loopback, PasswordLogin, PasswordSetup } from "./Login";
import { Claim, Done, Passkey, ProxyStep, Recovery } from "./Setup";
import { Frame } from "./Shell";

export type FirstPage =
  | "claim"
  | "passkey"
  | "recovery"
  | "proxy"
  | "done"
  | "login"
  | "login-recovery"
  | "insecure"
  | "loopback"
  | "password-setup"
  | "password-login"
  | "approve"
  | "approve-ok"
  | "approve-no"
  | "main";
export type Go = (page: FirstPage) => void;

const PAGES: Record<Exclude<FirstPage, "main">, (p: { go: Go }) => ReactNode> = {
  claim: Claim,
  passkey: Passkey,
  recovery: Recovery,
  proxy: ProxyStep,
  done: Done,
  login: Login,
  "login-recovery": LoginRecovery,
  insecure: Insecure,
  loopback: Loopback,
  "password-setup": PasswordSetup,
  "password-login": PasswordLogin,
  approve: Approve,
  // 点了「允许」「不允许」以后的那一页（从批准页走过来的；演示里 ?web=approve&st=done 是批准页自己直接画的）
  "approve-ok": () => <Approved ok />,
  "approve-no": () => <Approved />,
};

/** 各页的先后：换页时往后走（新的一页从右边来）还是往回走（从左边来）。同一步的几页（通行密钥和它用不了时的那几页）算一样 */
const ORDER: Record<FirstPage, number> = {
  claim: 0,
  passkey: 1,
  insecure: 1,
  loopback: 1,
  "password-setup": 1,
  recovery: 2,
  proxy: 3,
  done: 4,
  login: 0,
  "login-recovery": 1,
  "password-login": 1,
  approve: 0,
  "approve-ok": 1,
  "approve-no": 1,
  main: 9,
};

export const isFirstPage = (p: string): p is Exclude<FirstPage, "main"> => p in PAGES;

export function FirstRun({ page }: { page: Exclude<FirstPage, "main"> }) {
  const [cur, setCur] = useState<FirstPage>(page);
  const [dir, setDir] = useState(1);
  const show = (next: FirstPage) => {
    setDir(ORDER[next] < ORDER[cur] ? -1 : 1);
    setCur(next);
  };
  const go: Go = (next) => {
    if (next === "main" && !MOCK) {
      // 登录好了：整页重新打开，服务器这时才给主界面的文件。浏览器插件来连接的（/connect）回到原来的地址，接着问「允许吗」
      return location.pathname === "/connect" ? location.reload() : location.replace("/");
    }
    if (next === "main") {
      // 演示：换成 ?mock&web 重新打开
      const q = new URLSearchParams(location.search);
      q.set("web", "");
      q.delete("st");
      location.search = q.toString().replace(/web=(&|$)/, "web$1");
      return;
    }
    // 认领以后该设通行密钥了：这个地址下浏览器不给用的话，换成说明页
    if (next === "passkey") {
      if (!MOCK) return show(setupPage());
      const env = passkeyEnv();
      if (env !== "ok") return show(env);
    }
    show(next);
  };
  const Page = PAGES[cur === "main" ? "login" : cur];
  return (
    <MotionConfig reducedMotion="user">
      <Frame dir={dir}>
        <AnimatePresence initial={false} custom={dir}>
          <Page key={cur} go={go} />
        </AnimatePresence>
      </Frame>
    </MotionConfig>
  );
}
