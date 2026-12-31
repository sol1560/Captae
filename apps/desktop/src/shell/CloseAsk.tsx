// 第一次点关闭时问一句：留在后台，还是退出（src-tauri/src/tray.rs，docs/DESIGN.md 14.9）。选了默认记住，以后在「设置 › 通用」里改。
// 弹窗、按钮、勾选框是 affectUI 的（MIT）。动效只用弹窗自带的进退场（docs/MOTION.md 第 1.4 节「偶尔」）。
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog } from "@/components/ui/dialog";
import { t } from "@/i18n";
import { errText, invoke, platform } from "@/lib/bridge";
import { notify } from "@/lib/notify";
import { onEvent } from "@/lib/store";
import { pause } from "@/pages/library/player/engine";

type Choice = "background" | "quit" | "cancel";

export function CloseAskHost() {
  const [open, setOpen] = useState(false);
  /** 这个桌面有没有托盘（只有 Linux 上可能没有） */
  const [tray, setTray] = useState(true);
  const [remember, setRemember] = useState(true);
  useEffect(
    () =>
      onEvent("close_ask", (ev) => {
        setTray(ev.tray);
        setRemember(true);
        setOpen(true);
      }),
    [],
  );
  // 窗口藏起来了：正在放的停下，不然看不见窗口、声音还在响。素材详情里的小预览自己停（library/Detail.tsx 的 LegacyPreview）
  useEffect(() => onEvent("window_hidden", pause), []);

  const choose = (choice: Choice) => {
    setOpen(false);
    invoke("close_choice", { choice, remember }).catch((e) => notify(choice === "quit" ? t("没能退出 Captae") : t("没有关上窗口"), errText(e)));
  };
  return (
    <Dialog
      className="cp"
      open={open}
      onOpenChange={(o) => !o && open && choose("cancel")}
      size="sm"
      title={t("关闭窗口后，让 Captae 留在后台吗？")}
      description={
        platform === "mac"
          ? t("留在后台时下载不会停，点程序坞里的图标就能回来。退出的话，没下完的下次打开可以接着下。")
          : tray
            ? t("留在后台时下载不会停，点托盘里的图标就能回来。退出的话，没下完的下次打开可以接着下。")
            : t("留在后台时下载不会停。这个桌面没有托盘，窗口会最小化。退出的话，没下完的下次打开可以接着下。")
      }
      closeLabel={t("取消")}
      footer={
        <>
          <Button variant="secondary" className="cp-pill" onClick={() => choose("quit")}>
            {t("退出 Captae")}
          </Button>
          <Button className="cp-pill" data-autofocus onClick={() => choose("background")}>
            {t("留在后台")}
          </Button>
        </>
      }
    >
      <Checkbox label={t("以后都这样，不再问")} description={t("可以在「设置 › 通用」里改")} checked={remember} onChange={(e) => setRemember(e.target.checked)} />
    </Dialog>
  );
}
