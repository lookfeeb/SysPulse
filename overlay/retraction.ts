// Resize the native hit region along with the strip so the surrounding
// desktop stays clickable. The full readings remain measured while hidden.
export function installRetraction(root: HTMLElement, refit: () => void, busy: () => boolean) {
  let enabled = false;
  let timer = 0;
  const blocked = () => busy() || root.matches(":hover, .files-over, .tray-hover, .menu-open, .returning")
    || document.body.classList.contains("expanded");
  function wake() {
    window.clearTimeout(timer);
    if (root.classList.contains("retracted")) {
      root.classList.remove("retracted");
      refit();
    }
  }
  function schedule() {
    window.clearTimeout(timer);
    if (!enabled || blocked()) return wake();
    if (root.classList.contains("retracted")) return;
    timer = window.setTimeout(() => {
      if (!enabled || blocked()) return;
      root.classList.add("retracted");
      refit();
    }, 4000);
  }
  const observer = new MutationObserver(schedule);
  root.addEventListener("pointerenter", wake);
  root.addEventListener("pointerdown", wake);
  root.addEventListener("pointerleave", schedule);
  function configure(active: boolean) {
    if (active === enabled) return;
    enabled = active;
    if (enabled) {
      for (const target of [root, document.body]) {
        observer.observe(target, { attributes:true, attributeFilter:["class"] });
      }
    } else observer.disconnect();
    schedule();
  }
  // The owner calls schedule after clearing the press, including lost capture.
  return { configure, schedule };
}
