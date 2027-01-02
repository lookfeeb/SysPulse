import type { OverlayConfig } from "@/bindings";
export const features = {
  fusion:"液态融合", adaptive:"自适应材质", edgeGlow:"边缘呼吸光",
  dynamic:"智能宽度", dual:"双活动分区", spin:"唱片旋转", vinyl:"黑胶与光晕", glass:"玻璃材质",
  phase:"任务阶段", taskMotion:"编程任务动效", changes:"本轮代码变更", tokens:"Token 用量", context:"上下文占用", builds:"构建状态", errors:"异常提醒", git:"Git 状态",
  dots:"运行指示点", bounce:"新消息弹跳", copy:"资源管理器传输", usb:"USB 存储设备",
  groups:"按来源分组", priority:"智能信息优先级", launch:"打开来源应用", snooze:"稍后提醒",
  jobs:"扫描、清理与更新进度", idleAlert:"长时间无活动提醒", eco:"降低采样频率", music:"收起时显示音乐"
};
export function wechatEnabled(config: OverlayConfig) {
  const choice = config.islandOptions?.wechat;
  return choice == null ? !!config.windowsNotifications : choice === "1";
}

export type Feature = keyof typeof features;
export function enabled(cfg: OverlayConfig | undefined, key: Feature) {
  const value = cfg?.islandOptions?.[key];
  return value == null ? !["copy","usb","eco"].includes(key) : value === "1";
}
