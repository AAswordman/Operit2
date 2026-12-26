import { Repository } from "./storage.js";
import { errorText, requireText } from "./model.js";
import type { Storage } from "../../../../types/v200/storage.js";

export interface Pending {
  id:string; target:string; to:string; from:string; name:string; relation:string;
  original:string; text:string; mode:"interrupt"|"after"; revision:number;
  state:"pending"|"editing"|"sending"|"failed"; error?:string;
}
export interface Change { id:string; revision:number; op:"edit"|"save"|"cancel"|"move"|"remove"|"retry"; text?:string; offset?:number }
export const queuePath = (root:string) => ToolPkg.getSpaceDataDir() + "/team-" + encodeURIComponent(root) + ".preferences.json";
export const queueKey = "delivery.v1";
type Store = Storage.DataStore;
export type Deliver = (parent:string, target:string, message:string, source:string) => Promise<void>;
const workers = new Set<string>();
const again = new Set<string>();
const claims = new Set<string>();
const pause = (ms:number) => new Promise<void>(resolve => setTimeout(resolve, ms));

export async function enqueue(store:Store, input:Omit<Pending,"id"|"revision"|"state"|"original">) {
  const row:Pending = {...input, original:input.text, state:"pending", revision:1, id:Date.now()+"-"+Math.random().toString(36).slice(2)};
  await store.edit(edit => {
    const rows = [...(edit.get<Pending[]>(queueKey) ?? [])];
    if (rows.length >= 64) throw new Error("团队待发队列已满");
    if (row.mode === "interrupt") rows.unshift(row); else rows.push(row);
    edit.set(queueKey,rows);
  });
  return row.id;
}

export async function change(store:Store, cmd:Change) {
  await store.edit(edit => {
    const rows = [...(edit.get<Pending[]>(queueKey) ?? [])];
    const index = rows.findIndex(r => r.id === cmd.id);
    const row = rows[index];
    if (!row || row.revision !== cmd.revision || claims.has(row.id)) throw new Error("消息已更新或正在发送");
    const next = {...row, revision:row.revision+1};
    rows[index] = next;
    switch (cmd.op) {
      case "move": {
        const positions = rows.map((r,i) => r.target === row.target && r.state !== "sending" ? i : -1).filter(i=>i>=0);
        const start = positions.indexOf(index);
        if (start < 0 || !Number.isSafeInteger(cmd.offset)) throw new Error("Invalid move");
        const end = Math.max(0,Math.min(positions.length-1,start+cmd.offset!));
        const group = positions.map(i=>rows[i]);
        group.splice(start,1); group.splice(end,0,next);
        positions.forEach((pos,i)=>{ rows[pos]=group[i]; });
        break;
      }
      case "edit": next.state="editing"; break;
      case "save":
        next.text=requireText(cmd.text,"text");
        if (next.text.length>3000) throw new Error("消息不能超过 3000 字符");
        next.state="pending"; delete next.error; break;
      case "cancel": next.state=next.error ? "failed":"pending"; break;
      case "remove": rows.splice(index,1); break;
      case "retry": next.state="pending"; delete next.error; break;
      default: throw new Error("Invalid queue operation");
    }
    edit.set(queueKey,rows);
  });
}

// LCS over Unicode code points. Two score rows plus a packed direction table
// keep memory bounded even when both versions reach the 3000-character limit.
function render(row:Pending) {
  const source = JSON.stringify({from:row.from,name:row.name,relation:row.relation});
  if (row.text===row.original) return "[代理消息] "+source+"\n"+row.text;
  const a=Array.from(row.original), b=Array.from(row.text);
  let first=0,tail=0;
  while(first<a.length && first<b.length && a[first]===b[first]) first++;
  while(tail<a.length-first && tail<b.length-first && a[a.length-tail-1]===b[b.length-tail-1]) tail++;
  const n=a.length-first-tail,m=b.length-first-tail;
  const directions=new Uint8Array(Math.ceil(n*m/4));
  let prev=new Uint16Array(m+1), current=new Uint16Array(m+1);
  for(let i=n-1;i>=0;i--){
    for(let j=m-1;j>=0;j--){
      const match=a[first+i]===b[first+j];
      const remove=prev[j]>=current[j+1];
      current[j]=match ? prev[j+1]+1 : remove ? prev[j] : current[j+1];
      const pos=i*m+j;
      directions[pos>>2]|=(match?0:remove?1:2)<<((pos%4)*2);
    }
    const swap=prev; prev=current; current=swap;
  }
  const lines:string[]=[];
  let i=0,j=0;
  const step=()=> {
    if(i>=n) return 2;
    if(j>=m) return 1;
    const pos=i*m+j;
    return (directions[pos>>2]>>((pos%4)*2))&3;
  };
  while(i<n || j<m){
    if(step()===0){i++;j++;continue;}
    const start=i,dest=j;
    while((i<n || j<m) && step()!==0) { if(step()===1) i++; else j++; }
    lines.push("@@ -"+(first+start+1)+","+(i-start)+" +"+(first+dest+1)+","+(j-dest)+" @@");
    if(i>start) lines.push("- 代理 "+JSON.stringify(a.slice(first+start,first+i).join("")));
    if(j>dest) lines.push("+ 用户 "+JSON.stringify(b.slice(first+dest,first+j).join("")));
  }
  return "[代理消息，用户已编辑] "+source+"\n最终正文\n"+row.text+
    "\n差异（按字符定位，未修改部分来自代理，删除内容仅供对照）\n"+lines.join("\n");
}

async function settle(store:Store,row:Pending,error?:string) {
  await store.edit(edit=>{
    const rows=edit.get<Pending[]>(queueKey) ?? [];
    edit.set(queueKey,error ? rows.map(r=>r.id===row.id ? {...r,state:"failed",error,revision:r.revision+1}:r) : rows.filter(r=>r.id!==row.id));
  });
}

async function deliver(root:string,row:Pending,send:Deliver) {
  const store=await Tools.Storage.dataStore.open({path:queuePath(root)});
  try {
    try {
      const repo=new Repository();
      if (!(await repo.loadSettings()).messages) throw new Error("代理通信已关闭");
      const agents=await repo.load();
      const parents=new Map(agents.map(a=>[a.id,a.parentChatId] as const));
      for(let id of [row.from,row.target]) {
        for(let n=0;id!==root;n++) {
          if(n>=parents.size || !parents.has(id)) throw new Error("任务树已变更");
          id=parents.get(id)!;
        }
      }
      const target=agents.find(a=>a.id===row.target);
      if (target?.status==="closing") throw new Error("接收方正在关闭");
      if (target?.status==="closed" && !(await Tools.Chat.agentStatus(row.target)).isProcessing) {
        const latest=(await Tools.Chat.getMessages(row.target,{order:"desc",limit:1})).messages[0];
        if(!latest || latest.timestamp<=target.updatedAt) throw new Error("接收方已关闭且没有新的会话活动");
      }
      if (row.mode==="interrupt" && (await Tools.Chat.agentStatus(row.target)).isProcessing) {
        const result=await Tools.Chat.cancel(row.target);
        if(!result.cancelRequested && (await Tools.Chat.agentStatus(row.target)).isProcessing) throw new Error("当前轮次无法打断");
        for(let n=0;(await Tools.Chat.agentStatus(row.target)).isProcessing;n++) {
          if(n>=100) throw new Error("等待停止超时，请确认后重试");
          await pause(100);
        }
      }
      const text=render(row);
      if(target && target.status!=="closed") {
        await send(target.parentChatId,row.target,text,row.from);
      } else {
        const receipt=await Tools.Chat.sendMessage({kind:"submit",chatId:row.target,runtime:"main",notifyReply:false,
          input:{text,attachments:[],replyToMessageTimestamp:null},turn:{kind:"execute"}});
        if(receipt.outcome.type==="committed" && receipt.outcome.userMessageTimestamp!==undefined) {
          const key="origin/"+encodeURIComponent(row.target)+"/"+receipt.outcome.userMessageTimestamp;
          await store.edit(edit=>{ edit.set(key,row.from); });
        }
        if(receipt.outcome.type==="blocked" || receipt.outcome.type==="consumed") throw new Error("消息被输入钩子拦截");
      }
    } catch(e) { await settle(store,row,errorText(e)); return; }
    await settle(store,row);
  } finally { claims.delete(row.id); await store.close(); }
}

// Workers exist only while a destination has pending work. Never replay an uncertain send.
export function wake(root:string,target:string,send:Deliver) {
  const token=JSON.stringify([root,target]);
  if(workers.has(token)) { again.add(token); return; }
  workers.add(token);
  void (async()=>{
    const store=await Tools.Storage.dataStore.open({path:queuePath(root)});
    try {
      for (;;) {
        const rows=(await store.data()).get<Pending[]>(queueKey) ?? [];
        const row=rows.find(r=>r.target===target && r.state!=="sending");
        if(!row || row.state!=="pending") break;
        if(!(await new Repository().loadSettings()).messages) break;
        if(row.mode==="after" && rows.some(r=>r.target===target && r.state==="sending" && !claims.has(r.id))) break;
        if(row.mode==="after" && (rows.some(r=>r.target===target && r.state==="sending") ||
          (await Tools.Chat.agentStatus(target)).isProcessing)) { await pause(1000); continue; }
        let claimed=false;
        await store.edit(edit=>{
          const list=edit.get<Pending[]>(queueKey) ?? [];
          const head=list.find(r=>r.target===target && r.state!=="sending");
          if(head?.id!==row.id || head.revision!==row.revision) return;
          edit.set(queueKey,list.map(r=>r.id===row.id ? {...r,state:"sending",revision:r.revision+1}:r));
          claimed=true;
        });
        if(!claimed) continue;
        claims.add(row.id);
        void deliver(root,row,send).catch(e=>{claims.delete(row.id); console.error("[delivery]",e);});
        await pause(350);
      }
    } finally { await store.close(); }
  })().catch(e=>console.error("[queue]",e)).finally(()=>{ workers.delete(token); if(again.delete(token)) wake(root,target,send); });
}
