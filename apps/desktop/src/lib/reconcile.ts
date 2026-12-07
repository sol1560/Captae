// 拿启动快照里「还在跑的后台任务」对一遍页面记着的（lib/store.ts 的 resync 用）。
// 任务状态平时只靠 task 事件；事件连接没连着的那阵子里（网页版：标签页看不见时故意断开）做完的任务，「做完了」那一条再也收不到，
// 页面上会一直是「进行中」。重连以后服务器的快照（boot 的 tasks，core tasks.rs 的 tasks_now）说现在还有哪些在跑，照它对：
//   - 快照里有的：换成快照里的；
//   - 页面记着还在跑、快照里已经没有的：结束了，结果不知道，去掉（gone）；
//   - 已经结束的（ok / err / cancel）记录：照旧留着（下载页的字幕任务、弹窗里的结果还要用）。
// 这个文件不引用别的东西（类型只是标注），所以能在 Node 里直接测：node --test apps/desktop/src/lib/reconcile.test.mjs
import type { TaskStatus } from "./types";

export function reconcileTasks(mine: Record<number, TaskStatus>, snapshot: TaskStatus[] | null | undefined): { tasks: Record<number, TaskStatus>; gone: TaskStatus[] } {
  const tasks: Record<number, TaskStatus> = {};
  const gone: TaskStatus[] = [];
  // 旧后端的快照里没有这一项时当空（界面和后端是一起发的，正常碰不到；真碰到了，记着在跑的先去掉，它的下一条进度事件来了再回来）
  const list = snapshot ?? [];
  const live = new Set(list.map((x) => x.id));
  for (const x of Object.values(mine)) {
    if (x.st !== "run") tasks[x.id] = x;
    else if (!live.has(x.id)) gone.push(x);
  }
  for (const x of list) tasks[x.id] = x;
  return { tasks, gone };
}
