import { dbName, request, storage, type Stored } from "./reminderStorage";
import { el,button } from "./toolElements";
import type { Notice } from "./noticePreferences";
type Ticket = { id:string; at:number; notice:Notice };
export function reminderPicker(save:(minutes:number)=>void,refit:()=>void) {
  const wrap=el("span","reminder-picker");
  const select=el("select");
  select.ariaLabel="稍后提醒";
  for(const [label,n] of [["稍后提醒",""],["5 分钟","5"],["15 分钟","15"],["1 小时","60"],["自定义","custom"]])select.add(new Option(label,n));
  const input=el("input");input.type="number";input.min="1";input.max="525600";input.placeholder="分钟";input.ariaLabel="自定义分钟";
  const ok=button("确认",()=>{if(input.checkValidity()&&input.valueAsNumber>0)save(input.valueAsNumber);});
  select.onchange=()=>{
    const n=select.value;select.value="";
    if(n==="custom"){wrap.append(input,ok);refit();input.focus();}
    else if(n)save(Number(n));
  };
  wrap.append(select);
  return wrap;
}
// One WebView claims each due record in a transaction. Persist no plaintext message fields.
export function reminders(fire:(n:Notice)=>void,refit:()=>void,primary:boolean){
  const box=el("div","reminders");
  let cache:ReturnType<typeof storage>|undefined;
  let timer=0,active=false,version=0, suspended=false;
  const channel=new BroadcastChannel(dbName);
  const get=()=>cache??=storage();
  const error=()=>{void cache?.then(c=>c.db.close()).catch(()=>{});cache=undefined;box.textContent="稍后提醒存储不可用";if(box.isConnected)refit();};
  async function change(id:string,expected:number|undefined,value?:Stored) {
    const {db}=await get();
    const tx=db.transaction("queue","readwrite");
    const store=tx.objectStore("queue");
    const old:Stored|undefined=await request(store.get(id));
    if(!active || suspended || expected!==old?.at) return false;
    if(value)store.put(value);else store.delete(id);
    await new Promise<void>((resolve,reject)=>{tx.oncomplete=()=>resolve();tx.onabort=()=>reject(tx.error);});
    channel.postMessage("changed");
    return true;
  }
  async function schedule(n:Notice,minutes:number,old?:Ticket) {
    if(!active || !Number.isInteger(minutes) || minutes<1 || minutes>525600)throw Error();
    const {key}=await get();
    const id=old?.id??crypto.randomUUID();
    const at=Date.now()+minutes*60000;
    const iv=crypto.getRandomValues(new Uint8Array(12));
    // Explicit allowlist: never serialize the live Codex reply, paired notices or logo bytes.
    const {kind, source, title, body, session, toast}=n;
    const message=JSON.stringify({kind, source, title, body, session, toast, at:n.at});
    const data=await crypto.subtle.encrypt({name:"AES-GCM",iv,additionalData:new TextEncoder().encode(id+at)},key,new TextEncoder().encode(message));
    if(!await change(id,old?.at,{id,at,iv,data}))throw Error();
    sync();
  }
  async function load(seq:number) {
    const {key,db}=await get();
    if(seq!==version)return;
    const items:Stored[]=await request(db.transaction("queue").objectStore("queue").getAll());
    if(seq!==version)return;
    const fragment=document.createDocumentFragment();
    let next=Infinity;
    for(const item of items.sort((a,b)=>a.at-b.at)){
      const {at,id,iv}=item;
      let notice:Notice;
      try{
        const data=await crypto.subtle.decrypt({name:"AES-GCM",iv,additionalData:new TextEncoder().encode(id+at)},key,item.data);
        notice=JSON.parse(new TextDecoder().decode(data));
      }catch{notice={kind:"local",title:"原消息不可用",source:"稍后提醒",at,body:""};}
      if(seq!==version)return;
      if(at<=Date.now() && primary){
        if(await change(id,at) && active && !suspended)fire(notice);
        if(seq!==version)return;
        continue;
      }
      next=Math.min(next,at);
      const row=el("section","",notice.source+" · "+new Date(at).toLocaleString());
      row.append(reminderPicker(n=>void schedule(notice,n,{id,at,notice}).catch(error),refit),
        button("取消提醒",()=>void change(id,at).then(sync).catch(error)));
      fragment.append(row);
    }
    if(seq!==version)return;
    box.replaceChildren(fragment);
    if(box.isConnected)refit();
    if(primary && Number.isFinite(next))timer=window.setTimeout(sync,Math.max(0,Math.min(60000,next-Date.now())));
  }
  function sync(){
    clearTimeout(timer);version++;
    const seq=version;
    if(active && !suspended)void load(seq).catch(()=>{if(seq===version)error();});
    else box.replaceChildren();
  }
  channel.onmessage=sync;
  window.addEventListener("pageshow",()=>{suspended=false;sync();});
  document.addEventListener("visibilitychange",sync);
  window.addEventListener("pagehide",event=>{
    suspended=true;
    sync();
    if(!event.persisted)channel.close();
    void cache?.then(c=>c.db.close()).catch(()=>{});
    cache=undefined;
  });
  return {box,schedule,configure(on:boolean){if(active!==on){active=on;sync();}}};
}
