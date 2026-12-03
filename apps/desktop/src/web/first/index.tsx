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
import { MotionConfig } from "motion/react";
import { useState, type ReactNode } from "react";
import { MOCK, passkeyEnv } from "../env";
import { setupPage } from "./api";
import { Approve, Insecure, Login, LoginRecovery, Loopback, PasswordLogin, PasswordSetup } from "./Login";
import { Claim, Done, Passkey, ProxyStep, Recovery } from "./Setup";

export type FirstPage = "claim" | "passkey" | "recovery" | "proxy" | "done" | "login" | "login-recovery" | "insecure" | "loopback" | "password-setup" | "password-login" | "approve" | "main";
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
};

export const isFirstPage = (p: string): p is Exclude<FirstPage, "main"> => p in PAGES;

export function FirstRun({ page }: { page: Exclude<FirstPage, "main"> }) {
  const [cur, setCur] = useState<FirstPage>(page);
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
      if (!MOCK) return setCur(setupPage());
      const env = passkeyEnv();
      if (env !== "ok") return setCur(env);
    }
    setCur(next);
  };
  const Page = PAGES[cur === "main" ? "login" : cur];
  return (
    <MotionConfig reducedMotion="user">
      <Page key={cur} go={go} />
    </MotionConfig>
  );
}
