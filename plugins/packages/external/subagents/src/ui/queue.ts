import type { ComposeDslContext, ComposeNode } from "../../../../../types/v200/compose-dsl.js";
import { queueKey, queuePath, type Pending, type Change } from "../delivery.js";
import { errorText } from "../model.js";

function control(self:string, change?:Change) {
  return ToolPkg.ipc.call<unknown,string|null>("subagents.capacity",{action:"queue",self,...(change ? {change} : {})},{targetRuntime:"main"});
}

export function queuePanel(ctx:ComposeDslContext, chatId:string): ComposeNode[] {
  const [rows,setRows]=ctx.useState<Pending[]>("mail.rows",[]);
  const [open,setOpen]=ctx.useState("mail.open",false);
  const [error,setError]=ctx.useState("mail.error","");
  const [draft,setDraft]=ctx.useState("mail.draft","");
  const [editing,setEditing]=ctx.useState("mail.editing","");
  const drag=ctx.useRef("mail.drag",0);
  const UI=ctx.UI;
  const [enabled,setEnabled]=ctx.useState("mail.enabled",false);
  ctx.useEffect("mail.settings",()=>{
    const controller=new AbortController();
    void (async()=>{
      const prefs=await Tools.Storage.dataStore.open({path:ToolPkg.getSpaceDataDir()+"/subagents.preferences.json"});
      try {
        for await(const snapshot of prefs.dataFlow({signal:controller.signal})) {
          if(controller.signal.aborted) break;
          setEnabled(snapshot.get<{messages?:boolean}>("behavior")?.messages===true);
        }
      } finally { await prefs.close(); }
    })().catch(e=>{ if(!controller.signal.aborted) setError(errorText(e)); });
    return ()=>controller.abort();
  },[]);
  ctx.useEffect("mail.watch",()=>{
    const controller=new AbortController();
    setRows([]); setEditing(""); setError("");
    if(chatId && enabled) void (async()=>{
      const root=await control(chatId);
      if(!root || controller.signal.aborted) return;
      const store=await Tools.Storage.dataStore.open({path:queuePath(root)});
      try {
        for await(const data of store.dataFlow({signal:controller.signal})) {
          if(controller.signal.aborted) break;
          setRows(data.get<Pending[]>(queueKey) ?? []);
        }
      } finally { await store.close(); }
    })().catch(e=>{ if(!controller.signal.aborted) setError(errorText(e)); });
    return ()=>controller.abort();
  },[chatId,enabled]);

  async function apply(r:Pending,op:Change["op"],offset=0) {
    setError("");
    try {
      const root=await control(chatId,{id:r.id,revision:r.revision,op,offset,text:draft});
      if(!root) throw new Error("代理通信已关闭");
      if(op==="edit"){ setDraft(r.text); setEditing(r.id); }
      else if(op!=="move") setEditing("");
    } catch(e){ setError(errorText(e)); }
  }

  const result:ComposeNode[]=[];
  if(error) result.push(UI.Text({text:error,color:"error"}));
  if(!enabled || !rows.length) return result;
  result.push(UI.TextButton({text:"代理待发 · "+rows.length+(open?"  收起":"  展开"),onClick:()=>setOpen(!open)}));
  if(!open) return result;
  const body:ComposeNode[]=[];
  for(const target of new Set(rows.map(r=>r.target))){
    const group=rows.filter(r=>r.target===target);
    body.push(UI.Text({text:"发送给 "+group[0].to,style:"titleSmall"}));
    for(const row of group){
      if(editing===row.id && row.state==="editing"){
        body.push(UI.Text({text:"代理原文 · "+row.original,style:"bodySmall"}),
          UI.TextField({key:"draft."+row.id,value:draft,onValueChange:setDraft,fillMaxWidth:true,minLines:2,maxLines:5}),
          UI.Row({spacing:8},[UI.TextButton({text:"保存",onClick:()=>apply(row,"save")}),
            UI.TextButton({text:"取消",onClick:()=>apply(row,"cancel")})]));
        continue;
      }
      body.push(UI.Row({key:row.id,fillMaxWidth:true,height:68,verticalAlignment:"center"},[
        UI.Box({contentAlignment:"center",width:40,height:60,modifier:ctx.Modifier.dragGestures({
          onDragStart:()=>{drag.current=0;},
          onDrag:e=>{drag.current+=e.deltaY;},
          onDragEnd:()=>{const offset=Math.round(drag.current/68); if(offset) return apply(row,"move",offset); return;},
          onDragCancel:()=>{drag.current=0;}
        })},[UI.Icon({name:"dragHandle",size:24})]),
        UI.Text({weight:1,style:"bodySmall",maxLines:3,overflow:"ellipsis",text:row.name+" · "+
          (row.mode==="interrupt"?"打断":"顺序")+" · "+({sending:"发送中",failed:"失败",editing:"暂停编辑",pending:"待发"})[row.state]+"\n"+row.text}),
        UI.TextButton({text:row.state==="sending"?"核对":"编辑",enabled:!editing,onClick:()=>apply(row,"edit")}),
        UI.IconButton({content:UI.Icon({name:"delete",size:18}),tooltip:"移除",onClick:()=>apply(row,"remove")})
      ]));
      if(row.error) body.push(UI.Text({text:row.error,color:"error"}));
    }
  }
  result.push(UI.ScrollArea({height:210,fillMaxWidth:true},UI.Column({fillMaxWidth:true},body)));
  return result;
}
