"""Run against the isolated Vite fixture on port 5186. Uses an ephemeral Chromium profile."""
from playwright.sync_api import sync_playwright

with sync_playwright() as playwright:
    browser = playwright.chromium.launch()
    page = browser.new_page()
    page.goto("http://127.0.0.1:5186/tests/ui/index.html")
    assert page.evaluate("""async () => {
        const {storage, request, dbName} = await import("/overlay/reminderStorage.ts");
        const {readStoredStringList} = await import("/src/utils/storageList.ts");
        if(dbName !== "sysora-reminders")return false;
        const key = await crypto.subtle.generateKey({name:"AES-GCM",length:256},false,["encrypt","decrypt"]);
        const iv = crypto.getRandomValues(new Uint8Array(12));
        const id = "fixture", at = Date.now() + 60000;
        const algorithm = {name:"AES-GCM",iv,additionalData:new TextEncoder().encode(id+at)};
        const data = await crypto.subtle.encrypt(algorithm,key,new TextEncoder().encode("reminder"));
        const open = indexedDB.open("syspulse-reminders",1);
        open.onupgradeneeded = () => {
            open.result.createObjectStore("queue",{keyPath:"id"});
            open.result.createObjectStore("keys");
        };
        const old = await request(open);
        const tx = old.transaction(["queue","keys"],"readwrite");
        tx.objectStore("keys").add(key,"local");
        await request(tx.objectStore("queue").add({id,at,iv,data}));
        const views = await Promise.all([storage(),storage(),storage()]);
        for(const view of views) {
            const items = await request(view.db.transaction("queue").objectStore("queue").getAll());
            if(items.length !== 1 || view.key.extractable)return false;
            const plain = await crypto.subtle.decrypt(algorithm,view.key,items[0].data);
            if(new TextDecoder().decode(plain)!=="reminder")return false;
        }
        await request(views[0].db.transaction("queue","readwrite").objectStore("queue").delete(id));
        views.forEach(v=>v.db.close());
        const reopened = await storage();
        if(await request(reopened.db.transaction("queue").objectStore("queue").count()))return false;
        if(await request(old.transaction("queue").objectStore("queue").count())!==1)return false;
        old.close();
        reopened.db.close();
        for(const suffix of ["excludedPaths.v1","selectedCategories.v4","projectRoots.v1"]) {
            const name = "sysora.cleanup."+suffix;
            localStorage.setItem("syspulse.cleanup."+suffix,JSON.stringify(["old"]));
            if(readStoredStringList(name)[0]!=="old" || !localStorage.getItem(name))return false;
            localStorage.setItem(name,JSON.stringify(["new"]));
            if(readStoredStringList(name)[0]!=="new")return false;
        }
        return true;
    }""")
    browser.close()
    print("Concurrent encrypted import, cancellation, reopen, old data and cleanup preferences OK")
