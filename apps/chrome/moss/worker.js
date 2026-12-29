const selected = new Map();
const debugging = new Map();
const automaticTabs = new Map();
const automaticAlarm = 'operit-automatic-tabs';
const automaticKey = 'automaticTabsAllowed';
let automaticSocket;
let connecting;

async function automaticEnabled() {
  return (await chrome.storage.local.get(automaticKey))[automaticKey] === true;
}

function connectAutomatic() {
  if (automaticSocket?.readyState === WebSocket.OPEN) return Promise.resolve();
  return connecting ??= (async () => {
    if (!await automaticEnabled()) return;
    const response = await chrome.runtime.sendNativeMessage('app.operit.moss', {kind:'connect_automatic'});
    if (!await automaticEnabled()) return;
    const match = /^(\d{1,5})-([a-f0-9]{32})$/.exec(response?.ticket ?? '');
    if (!match || Number(match[1]) < 1 || Number(match[1]) > 65535) {
      throw new Error(response?.error || '请启动支持自动接管的 Windows Operit2');
    }
    await new Promise((resolve, reject) => {
      const socket = new WebSocket(`ws://127.0.0.1:${match[1]}/moss`);
      automaticSocket = socket;
      let ready = false;
      const deadline = setTimeout(() => socket.close(), 6000);
      // An authorized idle connection must stay available before the first tab.
      const keepAlive = setInterval(() => { void chrome.storage.local.get(automaticKey); }, 20_000);
      socket.onopen = () => socket.send(JSON.stringify({token:match[2], title:'Operit2'}));
      socket.onclose = () => {
        clearTimeout(deadline);
        clearInterval(keepAlive);
        if (!ready) reject(new Error('Chrome 扩展未能连接桌面端'));
        if (automaticSocket !== socket) return;
        automaticSocket = undefined;
        for (const active of automaticTabs.values()) void release(active);
        automaticTabs.clear();
      };
      socket.onmessage = async event => {
        if (automaticSocket !== socket) return;
        let message;
        try { message = JSON.parse(event.data); } catch { socket.close(); return; }
        if (!ready) {
          if (message.connected !== true || message.mode !== 'automatic') { socket.close(); return; }
          ready = true;
          clearTimeout(deadline);
          resolve();
          return;
        }
        try {
          const value = await automaticCommand(message.command, socket);
          if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify({id:message.id, ...value}));
        } catch (error) {
          if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify({id:message.id, error:error.message}));
        }
      };
    });
  })().finally(() => { connecting = undefined; });
}

chrome.alarms.onAlarm.addListener(alarm => {
  if (alarm.name === automaticAlarm) void connectAutomatic().catch(() => {});
});

async function restoreAutomaticConnection() {
  if (!await automaticEnabled()) return;
  await chrome.alarms.create(automaticAlarm, {periodInMinutes:1});
  await connectAutomatic();
}

chrome.runtime.onStartup.addListener(() => { void restoreAutomaticConnection().catch(() => {}); });
chrome.runtime.onInstalled.addListener(() => { void restoreAutomaticConnection().catch(() => {}); });

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (sender.url !== chrome.runtime.getURL('panel.html')) return;
  if (!['automatic-status', 'automatic-set'].includes(message.kind)) return;
  (async () => {
    if (message.kind === 'automatic-set') {
      await chrome.storage.local.set({[automaticKey]:message.enabled === true});
      if (message.enabled === true) {
        await restoreAutomaticConnection();
      } else {
        automaticSocket?.close();
        for (const active of automaticTabs.values()) void release(active);
        automaticTabs.clear();
        await chrome.alarms.clear(automaticAlarm);
      }
    }
    return {enabled:await automaticEnabled(), connected:automaticSocket?.readyState === WebSocket.OPEN};
  })().then(reply, async error => reply({error:error.message, enabled:await automaticEnabled()}));
  return true;
});

chrome.action.onClicked.addListener(tab => {
  const request = {tabId:tab.id, windowId:tab.windowId, url:tab.url, expiresAt:Date.now() + 6000};
  selected.set(tab.windowId, request);
  chrome.sidePanel.open({windowId:tab.windowId}).then(() => {
    chrome.runtime.sendMessage({kind:'moss-tab-selected', ...request}).catch(() => {});
  }).catch(() => { if (selected.get(tab.windowId) === request) selected.delete(tab.windowId); });
});

chrome.tabs.onActivated.addListener(info => {
  if (selected.get(info.windowId)?.tabId !== info.tabId) selected.delete(info.windowId);
});
chrome.windows.onRemoved.addListener(id => selected.delete(id));

// The port binds the toolbar gesture and the debugger to the same panel.
// Keep ownership until attach/detach settles before admitting the next panel.
chrome.runtime.onConnect.addListener(port => {
  if (port.name !== 'moss-debugger' || port.sender?.url !== chrome.runtime.getURL('panel.html')) return;
  let selection;
  let active;
  let closed = false;
  port.onDisconnect.addListener(() => {
    closed = true;
    if (active) void release(active);
  });
  port.onMessage.addListener(async message => {
    try {
      let value;
      switch (message.kind) {
        case 'select': {
          if (selection) throw new Error('当前连接已有标签页');
          const request = selected.get(message.windowId);
          selected.delete(message.windowId);
          selection = request?.expiresAt > Date.now() ? request : null;
          value = selection;
          break;
        }
        case 'attach': {
          if (active || !selection || Date.now() > selection.expiresAt) {
            throw new Error('请点击工具栏图标重新选择标签页');
          }
          await debugging.get(selection.tabId)?.releasing;
          const tab = await chrome.tabs.get(selection.tabId);
          if (closed || active || Date.now() > selection.expiresAt || !tab.active || tab.incognito ||
              tab.pendingUrl || tab.url !== selection.url ||
              tab.windowId !== selection.windowId || !/^https?:\/\//.test(tab.url)) {
            throw new Error('标签页已变化，请重新选择');
          }
          if (debugging.has(tab.id)) throw new Error('该标签页正在调试，请结束原会话后重试');
          active = {target:{tabId:tab.id}, windowId:tab.windowId,
            origin:new URL(tab.url).origin, port, detached:false};
          debugging.set(tab.id, active);
          active.attaching = chrome.debugger.attach(active.target, '1.3');
          try {
            await active.attaching;
          } catch (error) {
            await release(active);
            throw error;
          }
          if (closed || active.detached || active.releasing) throw new Error('调试会话已结束');
          value = true;
          break;
        }
        case 'act':
          value = await run(active, message.step);
          break;
        case 'frame':
          value = (await send(active, 'Page.captureScreenshot', {
            format:'jpeg', quality:82, captureBeyondViewport:false,
          })).data;
          break;
        default:
          throw new Error('无效的浏览器操作');
      }
      if (!closed) port.postMessage({id:message.id, value});
    } catch (error) {
      if (!closed) port.postMessage({id:message.id, error:error.message});
    }
  });
});

function release(active) {
  return active.releasing ??= (async () => {
    try {
      await active.attaching;
      if (!active.detached) await chrome.debugger.detach(active.target);
    } catch {
      // Chrome already closed the target or never granted the attachment.
    } finally {
      if (debugging.get(active.target.tabId) === active) debugging.delete(active.target.tabId);
    }
  })();
}

chrome.debugger.onDetach.addListener((target, reason) => {
  const active = debugging.get(target.tabId);
  if (!active) return;
  active.detached = true;
  if (active.id) automaticTabs.delete(active.id);
  if (!active.releasing && active.port) {
    try {
      active.port.postMessage({kind:'detached', reason});
    } catch {
      // The panel may close at the same time as Chrome detaches.
    }
  }
  void release(active);
});

async function send(active, method, params = {}) {
  if (!active || active.detached || active.releasing) throw new Error('MOSS_BROWSER_TAB_CLOSED: 调试会话已结束');
  await active.attaching;
  const tab = await chrome.tabs.get(active.target.tabId);
  if (active.detached || active.releasing) throw new Error('MOSS_BROWSER_TAB_CLOSED: 调试会话已结束');
  if (tab.incognito || (active.port && (!tab.active || tab.windowId !== active.windowId ||
      tab.pendingUrl || !tab.url || new URL(tab.url).origin !== active.origin))) {
    throw new Error('当前标签页已变化');
  }
  return chrome.debugger.sendCommand(active.target, method, params);
}

function webUrl(raw) {
  const url = new URL(raw);
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) {
    throw new Error('请选择普通的 HTTP 或 HTTPS 网页');
  }
  return url.href;
}

async function tabInfo(active) {
  const tab = await chrome.tabs.get(active.target.tabId);
  const {result:{value}} = await send(active, 'Runtime.evaluate', {
    expression:'({title:document.title,url:location.href})', returnByValue:true,
  });
  return {windowId:active.id, title:String(value?.title || '').slice(0, 100), active:tab.active,
    ...(value?.url && /^https?:\/\//.test(value.url) ? {url:value.url} : {})};
}

async function automaticCommand(message, socket) {
  if (message.kind === 'list') {
    const tabs = [];
    for (const active of automaticTabs.values()) {
      try { tabs.push(await tabInfo(active)); }
      catch { automaticTabs.delete(active.id); void release(active); }
    }
    return {tabs};
  }
  const id = message.windowId;
  const command = message.command;
  if (!/^extension-[a-f0-9]{32}$/.test(id) || !Array.isArray(command?.steps) ||
      command.steps.length > 16 || !['run','preview'].includes(command.kind) ||
      (command.kind === 'preview' && command.steps.length)) throw new Error('无效的浏览器操作');
  if (message.kind === 'call') {
    const active = automaticTabs.get(id);
    if (!active || command.window_id !== id) throw new Error('MOSS_BROWSER_TAB_CLOSED: 调试会话已结束');
    return automaticSteps(active, command);
  }
  if (message.kind !== 'open' || automaticTabs.has(id) || command.window_id != null ||
      !['navigate','open'].includes(command.steps[0]?.kind)) throw new Error('无效的新建标签页请求');
  if (command.steps[0].kind === 'navigate') webUrl(command.steps[0].url);
  const tab = await chrome.tabs.create({url:'about:blank', active:true});
  if (automaticSocket !== socket || tab.incognito || !Number.isInteger(tab.id)) {
    if (Number.isInteger(tab.id)) await chrome.tabs.remove(tab.id);
    throw new Error('Chrome 扩展连接已变化');
  }
  const active = {id, target:{tabId:tab.id}, detached:false};
  automaticTabs.set(id, active);
  debugging.set(tab.id, active);
  active.attaching = chrome.debugger.attach(active.target, '1.3');
  try {
    await active.attaching;
    return await automaticSteps(active, command);
  } catch (error) {
    automaticTabs.delete(id);
    await release(active);
    throw error;
  }
}

async function automaticSteps(active, command) {
  let last = null;
  for (const step of command.steps) {
    switch (step.kind) {
      case 'open': {
        await send(active, 'Page.bringToFront');
        const tab = await chrome.tabs.update(active.target.tabId, {active:true});
        await chrome.windows.update(tab.windowId, {focused:true});
        break;
      }
      case 'navigate': {
        const url = webUrl(step.url);
        const reply = await send(active, 'Page.navigate', {url});
        if (reply.errorText) throw new Error(reply.errorText);
        for (let i = 0; i < 40; i++) {
          await new Promise(resolve => setTimeout(resolve, 150));
          const tab = await chrome.tabs.get(active.target.tabId);
          const {frameTree} = await send(active, 'Page.getFrameTree');
          const page = frameTree.frame;
          if (tab.status === 'complete' && (reply.loaderId
            ? page.loaderId === reply.loaderId : page.url.split('#')[0] === url.split('#')[0])) break;
          if (i === 39) throw new Error('页面仍在加载，请确认页面状态。');
        }
        break;
      }
      case 'wait': await new Promise(resolve => setTimeout(resolve, Math.min(step.ms, 5000))); break;
      case 'click': {
        const {cssVisualViewport: viewport} = await send(active, 'Page.getLayoutMetrics');
        const x = viewport.clientWidth * step.x;
        const y = viewport.clientHeight * step.y;
        for (const type of ['mousePressed', 'mouseReleased']) {
          await send(active, 'Input.dispatchMouseEvent', {type, x, y, button:'left', clickCount:1});
        }
        last = true;
        break;
      }
      case 'key':
        if (step.key === 'tab') {
          for (const type of ['keyDown', 'keyUp']) {
            await send(active, 'Input.dispatchKeyEvent', {type, key:'Tab', code:'Tab', windowsVirtualKeyCode:9});
          }
          last = true;
        } else {
          last = await run(active, step);
        }
        break;
      case 'snapshot': case 'type':
        last = await run(active, step);
        break;
      default: throw new Error('不支持此操作');
    }
  }
  const result = {...await tabInfo(active), completedSteps:command.steps.length, last};
  if (command.capture || command.kind === 'preview') {
    const {cssVisualViewport: viewport} = await send(active, 'Page.getLayoutMetrics');
    const {result:{value:dpr}} = await send(active, 'Runtime.evaluate', {
      expression:'window.devicePixelRatio', returnByValue:true,
    });
    const preview = command.kind === 'preview';
    const width = Math.max(1, viewport.clientWidth);
    const height = Math.max(1, viewport.clientHeight);
    const scale = Math.min(1, (preview ? 768 : 1280) / (width * dpr), 4096 / (height * dpr));
    const {data} = await send(active, 'Page.captureScreenshot', {
      format:'jpeg', quality:preview ? 66 : 82, captureBeyondViewport:false,
      clip:{x:viewport.pageX, y:viewport.pageY, width, height, scale},
    });
    result.jpeg = data;
  }
  return result;
}

async function run(active, step) {
  const {frameTree} = await send(active, 'Page.getFrameTree');
  const {executionContextId} = await send(active, 'Page.createIsolatedWorld', {
    frameId:frameTree.frame.id, worldName:'operit-moss',
  });
  const {result, exceptionDetails} = await send(active, 'Runtime.evaluate', {
    contextId:executionContextId, returnByValue:true,
    expression:`(${operate})(${JSON.stringify(step)},${JSON.stringify(active.origin)})`,
  });
  if (exceptionDetails || result?.value == null) throw new Error('当前页面无法完成此操作');
  return result.value;
}

// Runs in the selected page's isolated world. The protocol accepts typed
// interactions, so neither the agent nor the page supplies JavaScript.
function operate(action, origin) {
  if (!/^https?:$/.test(location.protocol) ||
      (origin && (location.origin !== origin || document.visibilityState !== 'visible'))) {
    throw new Error('当前标签页已变化');
  }
  if (action.kind === 'snapshot') return document.body.innerText.slice(0, 6000);
  if (action.kind === 'click') {
    const target = document.elementFromPoint(innerWidth * action.x, innerHeight * action.y);
    if (!target) throw new Error('目标不在可见区域');
    target.focus();
    target.click();
    return true;
  }
  const field = document.activeElement;
  const editable = field instanceof HTMLTextAreaElement ||
    (field instanceof HTMLInputElement && ['text','search','url','email','tel'].includes(field.type));
  if (!editable || field.readOnly || field.disabled || field.autocomplete === 'one-time-code') {
    throw new Error('请先聚焦普通文本输入框');
  }
  if (action.kind === 'type') {
    field.select();
    if (!document.execCommand('insertText', false, action.text)) throw new Error('无法输入文字');
    return true;
  }
  if (action.kind === 'key') {
    if (action.key === 'select_all') field.select();
    else if (action.key === 'backspace') document.execCommand('delete');
    else if (action.key === 'enter' && field.form) field.form.requestSubmit();
    else if (action.key === 'escape') field.blur();
    else throw new Error('当前输入框不支持该按键');
    return true;
  }
  throw new Error('不支持此操作');
}
