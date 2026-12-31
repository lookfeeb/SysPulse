export function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = "") {
  const node = document.createElement(tag);
  node.className = cls;
  node.textContent = text;
  return node;
}

export function button(label: string, click: () => void, cls = "") {
  const node = el("button", cls, label);
  node.type = "button";
  node.onclick = click;
  return node;
}

export function autoHideScrollbar(list: HTMLElement) {
  let timeout = 0;
  function reveal() {
    list.classList.add("scrolling");
    window.clearTimeout(timeout);
    timeout = window.setTimeout(() => list.classList.remove("scrolling"), 700);
  }
  list.classList.add("auto-scrollbar");
  list.addEventListener("scroll", reveal);
  return () => {
    window.clearTimeout(timeout);
    list.removeEventListener("scroll", reveal);
  };
}
