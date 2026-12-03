// 复制按钮：登录前的几页和主界面的设置、浏览器插件页共用。
// 单独一个文件：原来写在 first/Setup.tsx 里，主界面引它的时候会把登录前那几页连同它们的头图一起带进来
// （桌面端的安装包里因此多出两张用不到的图，check-bundle 第 4 项不过）。
import { Copy01Icon, Tick02Icon } from "@hugeicons/core-free-icons";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { Icon } from "@/parts";

/** 复制一段文字：按钮上的字换成「已复制」两秒 */
export function CopyButton({ text, label }: { text: string; label?: string }) {
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const id = setTimeout(() => setDone(false), 2000);
    return () => clearTimeout(id);
  }, [done]);
  return (
    <Button
      type="button"
      variant="ghost"
      size="sm"
      icon={<Icon icon={done ? Tick02Icon : Copy01Icon} size={14} />}
      onClick={() => {
        // 剪贴板接口也要安全环境：用不了时（http 的局域网地址）什么都不做，文字本身可以手选
        navigator.clipboard?.writeText(text).then(
          () => setDone(true),
          () => undefined,
        );
      }}
    >
      {done ? t("已复制") : (label ?? t("复制"))}
    </Button>
  );
}
