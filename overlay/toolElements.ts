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
