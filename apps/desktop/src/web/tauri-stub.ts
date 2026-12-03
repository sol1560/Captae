// 网页版的构建里顶替 @tauri-apps/api 的空实现（vite.web.config.ts 的 alias）。
// 界面里还有两处直接引用它（shell/DropZone.tsx、shell/WindowControls.tsx，都只在桌面端画），这样它们的代码不把 Tauri 的包带进网页版。
const never = () => new Promise<never>(() => undefined);
export const isTauri = () => false;
export const invoke = never;
export const convertFileSrc = (p: string) => p;
export const listen = async () => () => undefined;
export const getCurrentWebview = () => ({ onDragDropEvent: async () => () => undefined });
export const getCurrentWindow = () => ({ isMaximized: async () => false, onResized: async () => () => undefined });
