export type Stored = { id:string; at:number; iv:Uint8Array<ArrayBuffer>; data:ArrayBuffer };
export const dbName="sysora-reminders";
const previous="syspulse-reminders";
export const request=<T>(r:IDBRequest<T>)=>new Promise<T>((resolve,reject)=>{
  r.onsuccess=()=>resolve(r.result);
  r.onerror=()=>reject(r.error);
});

function complete(tx: IDBTransaction) {
  return new Promise<void>((resolve,reject)=>{
    tx.oncomplete=()=>resolve();
    tx.onabort=()=>reject(tx.error ?? new Error("提醒迁移已中止"));
  });
}

async function legacySnapshot() {
  if (indexedDB.databases && !(await indexedDB.databases()).some(d=>d.name===previous)) return;
  const open=indexedDB.open(previous);
  // Older WebViews may lack databases(). Abort creation of a missing database.
  let missing=false;
  open.onupgradeneeded=()=>{missing=true;open.transaction?.abort();};
  const db=await request(open).catch(error=>{if(!missing)throw error;});
  if(!db)return;
  try {
    const tx=db.transaction(["keys","queue"]);
    const [key,items]=await Promise.all([
      request<CryptoKey | undefined>(tx.objectStore("keys").get("local")),
      request<Stored[]>(tx.objectStore("queue").getAll())
    ]);
    if(items.length && !key)throw new Error("原提醒缺少本地密钥");
    return {key,items};
  } finally { db.close(); }
}

// Copy the non-exportable CryptoKey and ciphertext together. Concurrent WebViews
// serialize on the destination transaction and recheck the winning key.
export async function storage(){
  const open=indexedDB.open(dbName,1);
  open.onupgradeneeded=()=>{
    open.result.createObjectStore("queue",{keyPath:"id"});
    open.result.createObjectStore("keys");
  };
  const db=await request(open);
  db.onversionchange=()=>db.close();
  try {
    const current:CryptoKey|undefined=await request(db.transaction("keys").objectStore("keys").get("local"));
    if(current)return {db,key:current};
    const old=await legacySnapshot();
    const candidate=old?.key ?? await crypto.subtle.generateKey({name:"AES-GCM",length:256},false,["encrypt","decrypt"]);
    const tx=db.transaction(["keys","queue"],"readwrite");
    const keys=tx.objectStore("keys");
    const queue=tx.objectStore("queue");
    const [existing,count]=await Promise.all([request<CryptoKey|undefined>(keys.get("local")),request(queue.count())]);
    if(existing)return {db,key:existing};
    if(count)throw new Error("已有提醒缺少密钥，停止迁移");
    // The key itself is the durable marker, even after the last reminder is cancelled.
    try {
      for(const item of old?.items ?? [])queue.add(item);
      keys.add(candidate,"local");
    } catch(error) { tx.abort(); throw error; }
    await complete(tx);
    return {db,key:candidate};
  } catch(error) { db.close(); throw error; }
}
