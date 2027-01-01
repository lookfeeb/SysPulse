// Only injected by the opt-in desktop test, with a private WebView2 profile.
window.addEventListener("DOMContentLoaded", async () => {
  const report = s => document.title = "probe=" + s;
  const find = selector => document.querySelector(selector);
  const wait = (ready, limit = 10000) => new Promise((resolve, reject) => {
    const observer = new MutationObserver(check);
    const timer = setTimeout(() => {
      observer.disconnect();
      reject(new Error("hidden=" + document.hidden + " " + document.body.innerText.slice(0, 420)));
    }, limit);
    function check() {
      if (!ready()) return;
      clearTimeout(timer);
      observer.disconnect();
      resolve();
    }
    observer.observe(document.body, { subtree: true, childList: true, characterData: true });
    check();
  });
  const menu = i => document.querySelectorAll(".ant-menu-item")[i].click();
  const has = expected => find(".traffic-history-summary")?.textContent.includes(expected);
  try {
    await wait(() => document.querySelectorAll(".ant-menu-item").length === 7);
    menu(3);
    await wait(() => has("1.0 KB"));
    report("initial");
    await wait(() => has("3.0 KB"));
    report("pushed");
    await new Promise(resolve => setTimeout(resolve, 2200));
    localStorage.setItem("sysora.cleanup.theme", "dark");
    menu(4);
    await wait(() => find(".cl-top"));
    const actions = [...document.querySelectorAll(".cl-top nav button")];
    if (actions.length !== 2 || getComputedStyle(find(".cl-card")).backgroundColor !== "rgb(255, 255, 255)") {
      throw Error("Expected light cleanup cards and two toolbar actions");
    }
    actions.find(button => button.textContent.includes("项目目录")).click();
    await wait(() => find(".project-scope-input"));
    find(".cleanup-modal-close").click();
    actions.find(button => button.textContent.includes("大文件")).click();
    await wait(() => find(".cl-thresholds"));
    report("dialogs");
    menu(3);
    await wait(() => has("3.0 KB"));
    menu(6);
    await wait(() => find(".about-update-actions button"));
    find(".about-update-actions button").click();
    await wait(() => /已是最新|有新版本|检查失败/.test(document.body.innerText), 68000);
    if (document.body.innerText.includes("检查失败")) throw Error(document.body.innerText.slice(0, 460));
    report("end");
  } catch (error) {
    report("failed " + error.message);
  }
});