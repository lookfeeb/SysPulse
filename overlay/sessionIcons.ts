import type { OverlayConfig } from "@/bindings";
import { codingIcons, taskStatus, type CodingTask } from "./coding";
import { el } from "./toolElements";
import { markProject, warning } from "./sessionInsights";

// Hold positions across timestamp updates and rotation. When full, the current
// session uses the last slot so its label always corresponds to a visible icon.
export function iconSlots(tasks: CodingTask[], selected: string, previous: string[], limit: number) {
  const byId = new Map(tasks.map(task => [task.id, task]));
  const ids = new Set(previous.filter(id => byId.has(id)).slice(0, limit));
  for (const task of tasks) {
    if (ids.size >= limit) break;
    ids.add(task.id);
  }
  const visible = [...ids];
  if (!ids.has(selected) && byId.has(selected)) visible[limit - 1] = selected;
  return visible.map(id => byId.get(id)!);
}

function createIcon() {
  const slot = el("span", "session-icon");
  const orbit = el("span", "task-orbit");
  const art = el("span", "activity-art");
  orbit.append(art);
  slot.append(orbit);
  return { slot, art };
}

export function sessionIcons() {
  const group = el("span", "session-icons");
  const more = el("span", "session-more");
  const first = createIcon();
  group.append(first.slot, more);
  more.hidden = true;
  const mounted = new Map<string, ReturnType<typeof createIcon>>();

  function clearPoint() {
    for (const {slot} of mounted.values()) {
      slot.removeAttribute("data-pointed");
      slot.style.removeProperty("--attract");
    }
  }

  // Measure the stationary slot, never its animated child. The strip retains
  // its native pointer capture, drag and click handling.
  function point(event: PointerEvent) {
    if (event.buttons || event.pointerType === "touch" || !mounted.size || !group.getClientRects().length) {
      clearPoint();
      return;
    }
    const vertical = document.body.classList.contains("vertical");
    const along = vertical ? event.clientY : event.clientX;
    const cross = vertical ? event.clientX : event.clientY;
    let nearest: string | undefined, best = Infinity;
    const positions = [...mounted].map(([id,{slot}]) => ({id,slot,rect:slot.getBoundingClientRect()}));
    for (const {id,slot,rect} of positions) {
      const {left,top,width,height} = rect;
      const center = vertical ? top + height/2 + 2 : left + width/2 + 2;
      const across = vertical ? left + width/2 : top + height/2;
      const d = Math.abs(along - center);
      const weight = Math.max(0, 1 - Math.hypot(d, cross - across)/44);
      const scale = (1 + .15 * weight * weight).toFixed(3);
      if (slot.style.getPropertyValue("--attract") !== scale) slot.style.setProperty("--attract",scale);
      if (d < best && d <= (vertical ? height : width)/2 + 2 && Math.abs(cross - across) <= 17) {
        nearest = id;
        best = d;
      }
    }
    for (const [id,{slot}] of mounted) slot.toggleAttribute("data-pointed",id === nearest);
    return nearest;
  }

  function update(tasks: CodingTask[], selected: string, limit: number, cfg?: OverlayConfig) {
    const visible = iconSlots(tasks, selected, [...mounted.keys()], limit);
    for (const [id, icon] of mounted) {
      if (visible.some(task => task.id === id)) continue;
      icon.slot.remove();
      mounted.delete(id);
    }
    const descriptions: string[] = [];
    for (const task of visible) {
      let icon = mounted.get(task.id);
      if (!icon) {
        icon = mounted.size ? createIcon() : first;
        icon.slot.removeAttribute("data-pointed");
        icon.slot.style.removeProperty("--attract");
        mounted.set(task.id, icon);
        group.insertBefore(icon.slot, more);
      }
      const { slot, art } = icon;
      markProject(slot,task,cfg);
      slot.toggleAttribute("data-warning",!!warning(task,cfg));
      if (art.dataset.source !== task.source) {
        art.dataset.source = task.source;
        const brand = codingIcons.get(task.source);
        art.textContent = "›_";
        if (brand) {
          const image = el("img");
          image.alt = "";
          image.onerror = () => image.remove();
          image.src = brand.src;
          art.append(image);
        }
      }
      const { text, phase } = taskStatus(task, task.state, cfg);
      const status = task.restored ? "restored" : task.state;
      const stage = status === "waiting" ? "waiting" : phase;
      if (slot.dataset.state !== status) slot.dataset.state = status;
      if (slot.dataset.phase !== stage) slot.dataset.phase = stage;
      slot.toggleAttribute("data-current", task.id === selected);
      if (task.id !== selected) descriptions.push(task.source + " " + text);
    }
    const remaining = tasks.length - visible.length;
    const extra = remaining ? "+" + remaining : "";
    if (more.textContent !== extra) {
      more.textContent = extra;
      more.hidden = !remaining;
    }
    if (remaining) descriptions.push("另有 " + remaining + " 个会话");
    return { slots: visible.length + Number(remaining > 0), descriptions };
  }
  return { group, update, point, clearPoint };
}
