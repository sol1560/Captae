// 工具栏面板用到的几个 chrome.* 接口。没装 @types/chrome（加 npm 包要先问），只声明用到的这几个。
// 桌面端（Tauri）里没有 chrome 这个全局变量：用之前一律先判断 typeof chrome。
declare namespace chrome {
  namespace runtime {
    const id: string | undefined;
    function sendMessage<T = unknown>(message: unknown): Promise<T>;
  }
  /** 按源申请主机权限（「我的 Captae 服务器」：用户把插件的网站访问权限收紧过时，连接前对着填的那个地址申请）。要在用户点按钮的那一下里调 */
  namespace permissions {
    function contains(p: { origins: string[] }): Promise<boolean>;
    function request(p: { origins: string[] }): Promise<boolean>;
  }
  namespace tabs {
    type Tab = { id?: number; url?: string; title?: string; favIconUrl?: string };
    function query(q: { active?: boolean; currentWindow?: boolean }): Promise<Tab[]>;
    function sendMessage(tabId: number, message: unknown): Promise<unknown>;
    function create(p: { url: string }): Promise<Tab>;
  }
}
