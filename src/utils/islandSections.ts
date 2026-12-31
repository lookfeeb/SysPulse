export const sectionNames = {
  music: "音乐", coding: "编程任务", metrics: "系统概览", apps: "固定应用", unread: "未读消息",
};
export type Section = keyof typeof sectionNames;
export const defaultSections = Object.keys(sectionNames) as Section[];
export function overviewSections(configured?: string[]) {
  const sections = [...new Set(configured?.filter((key): key is Section => defaultSections.includes(key as Section)))];
  return sections.length ? sections : defaultSections;
}
