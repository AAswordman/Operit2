const element = id => document.getElementById(id);
let session = null;
let selectionVersion = 0;
let lastFrame = 0;
const labels = {navigate:'打开同站页面', click:'点击', type:'输入', key:'按键', snapshot:'读取页面', wait:'等待'};
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

function log(text) {
  const entry = document.createElement('li');
  entry.textContent = new Date().toLocaleTimeString() + '  ' + text;
  const list = element('events');
  list.prepend(entry);
  if (list.children.length > 12) list.lastChild.remove();
  element('activity').hidden = false;
}

function stop(reason = '') {
  selectionVersion++;
  const active = session;
  session = null;
  if (active) {
    clearTimeout(active.timeout);
    active.socket?.close();
    active.debugger.close();
    chrome.action.setBadgeText({tabId: active.tab.id, text: ''}).catch(() => {});
  }
  document.body.classList.remove('live');
  element('state').textContent = '未共享';
  element('title').textContent = '共享当前标签页';
  element('site').textContent = '';
  element('capture').hidden = true;
  element('preview').removeAttribute('src');
  element('captured').textContent = '';
  element('setup').hidden = false;
  element('stop').hidden = true;
  element('error').textContent = reason;
}

async function currentTab() {
  const [tab] = await chrome.tabs.query({active: true, windowId: panelWindow});
  if (!tab?.url || !/^https?:\/\//.test(tab.url) || tab.incognito) {
    throw new Error('请在普通网页上点击浏览器工具栏中的 MOSS 图标授权。');
  }
  return tab;
}

async function verify(active) {
  const tab = await currentTab();
  if (active !== session || tab.id !== active.tab.id || tab.windowId !== active.tab.windowId ||
      new URL(tab.url).origin !== active.origin || tab.pendingUrl) {
    throw new Error('标签页已变化。点击工具栏图标可连接当前页。');
  }
  return tab;
}

function debuggerConnection() {
  const port = chrome.runtime.connect({name:'moss-debugger'});
  const pending = new Map();
  let closed = false;
  let next = 0;
  function close(disconnected = false) {
    if (closed) return;
    closed = true;
    for (const {reject} of pending.values()) reject(new Error('Chrome 调试已断开'));
    pending.clear();
    if (!disconnected) port.disconnect();
  }
  const connection = {
    close,
    request(kind, fields = {}) {
      return new Promise((resolve, reject) => {
        if (closed) { reject(new Error('Chrome 调试已断开')); return; }
        const id = ++next;
        pending.set(id, {resolve, reject});
        try {
          port.postMessage({id, kind, ...fields});
        } catch (error) {
          pending.delete(id);
          reject(error);
        }
      });
    },
  };
  port.onDisconnect.addListener(() => {
    close(true);
    if (session?.debugger === connection) stop('Chrome 调试已断开');
  });
  port.onMessage.addListener(message => {
    if (message.kind === 'detached') {
      if (session?.debugger === connection) stop(message.reason === 'canceled_by_user'
        ? '已在 Chrome 中停止调试' : '标签页调试已结束');
      return;
    }
    const request = pending.get(message.id);
    if (!request) return;
    pending.delete(message.id);
    if (message.error) request.reject(new Error(message.error));
    else request.resolve(message.value);
  });
  return connection;
}

async function frame(active, preview) {
  await delay(Math.max(0, lastFrame + 550 - Date.now()));
  await verify(active);
  lastFrame = Date.now();
  const data = await active.debugger.request('frame');
  await verify(active);
  const image = new Image();
  image.src = 'data:image/jpeg;base64,' + data;
  await image.decode();
  const scale = Math.min(1, (preview ? 768 : 1280) / image.width, 4096 / image.height);
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(image.width * scale);
  canvas.height = Math.round(image.height * scale);
  canvas.getContext('2d').drawImage(image, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL('image/jpeg', preview ? 0.66 : 0.82).split(',')[1];
}

async function execute(active, command) {
  if (command.window_id !== active.windowId || !['preview','run'].includes(command.kind) ||
      !Array.isArray(command.steps) || command.steps.length > 16) throw new Error('无效的标签页指令');
  const preview = command.kind === 'preview';
  if (preview && command.steps.length) throw new Error('预览只能查看页面');
  let last = null;
  for (const step of command.steps) {
    const tab = await verify(active);
    if (!Object.hasOwn(labels, step.kind)) throw new Error('不支持此操作');
    log(labels[step.kind]);
    if (step.kind === 'navigate') {
      if (new URL(step.url).origin !== active.origin) throw new Error('跨站导航需要重新授权');
      await chrome.tabs.update(tab.id, {url:step.url});
      let complete = false;
      for (let i = 0; i < 40 && session === active; i++) {
        await delay(150);
        if ((await chrome.tabs.get(tab.id)).status === 'complete') {
          complete = true;
          break;
        }
      }
      if (!complete) throw new Error('页面仍在加载，请确认页面状态。');
      await verify(active);
    } else if (step.kind === 'wait') {
      await delay(Math.min(5000, step.ms));
    } else {
      last = await active.debugger.request('act', {step});
    }
  }
  const result = {completedSteps:command.steps.length, last};
  if (command.capture || preview) {
    result.jpeg = await frame(active, preview);
    if (!preview) log('截取当前页面');
  }
  result.title = (await verify(active)).title;
  return result;
}

async function connect(selection, debuggerPort) {
  stop();
  const version = selectionVersion;
  let tab;
  try {
    tab = await currentTab();
  } catch (error) {
    debuggerPort.close();
    if (version === selectionVersion) stop(error.message);
    return;
  }
  if (version !== selectionVersion) { debuggerPort.close(); return; }
  if (tab.id !== selection.tabId || tab.windowId !== selection.windowId ||
      tab.pendingUrl || tab.url !== selection.url) {
    debuggerPort.close();
    stop('点击工具栏图标时选择的页面已变化。');
    return;
  }
  const active = {tab, origin:new URL(tab.url).origin, debugger:debuggerPort};
  session = active;
  element('events').replaceChildren();
  element('activity').hidden = true;
  element('title').textContent = tab.title;
  element('site').textContent = active.origin;
  element('state').textContent = '正在连接';
  element('error').textContent = '';
  element('setup').hidden = true;
  element('stop').hidden = false;
  active.timeout = setTimeout(() => {
    if (session === active) stop('连接超时。请确认桌面端 MOSS 已打开，再点击工具栏图标。');
  }, 6000);
  let response;
  try {
    response = await chrome.runtime.sendNativeMessage('app.operit.moss', {kind:'connect'});
    if (session !== active) return;
    if (response?.error) throw new Error(response.error);
    await verify(active);
  } catch (error) {
    if (session === active) stop(error.message);
    return;
  }
  if (session !== active) return;
  const match = /^(\d{1,5})-([a-f0-9]{32})$/.exec(response?.ticket ?? '');
  if (!match || Number(match[1]) < 1 || Number(match[1]) > 65535) {
    stop('桌面端响应无效，请更新并重新打开 Operit。');
    return;
  }
  try {
    await active.debugger.request('attach');
    await verify(active);
  } catch (error) {
    if (session === active) stop(error.message);
    return;
  }
  const socket = new WebSocket('ws://127.0.0.1:' + match[1] + '/moss');
  active.socket = socket;
  socket.onopen = () => socket.send(JSON.stringify({token:match[2],title:tab.title || ''}));
  socket.onclose = () => { if (session === active) stop('连接已关闭'); };
  socket.onmessage = async event => {
    if (active !== session) return;
    let message;
    try {
      message = JSON.parse(event.data);
      if (!active.windowId) {
        if (!message.connected || !/^shared-[a-f0-9]{32}$/.test(message.windowId)) throw new Error('连接失败');
        await verify(active);
        clearTimeout(active.timeout);
        active.windowId = message.windowId;
        element('events').replaceChildren();
        element('state').textContent = '正在共享';
        document.body.classList.add('live');
        element('setup').hidden = true;
        element('stop').hidden = false;
        await chrome.action.setBadgeText({tabId:tab.id,text:'ON'});
        log('已共享此标签页');
        return;
      }
      const result = await execute(active, message.command);
      if (session !== active) return;
      socket.send(JSON.stringify({...result,id:message.id}));
      if (message.command.capture === 'deliver' && result.jpeg) {
        element('preview').src = 'data:image/jpeg;base64,' + result.jpeg;
        element('captured').textContent = new Date().toLocaleTimeString() + ' · ' + result.title;
        element('capture').hidden = false;
      }
    } catch (error) {
      if (session === active) {
        const id = message?.id;
        if (id && socket.readyState === WebSocket.OPEN) {
          socket.send(JSON.stringify({id,error:error.message}));
        }
        stop(error.message);
      }
    }
  };
}
element('stop').onclick = () => stop();
const panelWindow = (await chrome.windows.getCurrent()).id;

if (/Windows/.test(navigator.userAgent)) {
  let enabled = false;
  async function updateAutomatic(message) {
    const button = element('automatic-toggle');
    button.disabled = true;
    try {
      const status = await chrome.runtime.sendMessage(message);
      enabled = status.enabled === true;
      element('automatic-state').textContent = status.error || (enabled
        ? status.connected ? '已连接。MOSS 新建的标签页自动进入调试。' : '已授权，等待桌面端连接。'
        : '只接管 MOSS 新建的标签页，可随时关闭。');
    } catch (error) {
      element('automatic-state').textContent = error.message;
    } finally {
      button.textContent = enabled ? '关闭自动接管' : '允许自动接管';
      button.disabled = false;
    }
  }
  element('automatic').hidden = false;
  element('automatic-toggle').onclick = () => updateAutomatic({kind:'automatic-set', enabled:!enabled});
  void updateAutomatic({kind:'automatic-status'});
}

async function takeSelection() {
  const connection = debuggerConnection();
  try {
    const selection = await connection.request('select', {windowId:panelWindow});
    if (selection) await connect(selection, connection);
    else connection.close();
  } catch (error) {
    connection.close();
    if (session === null) stop(error.message);
  }
}

chrome.runtime.onMessage.addListener(message => {
  if (message.kind === 'moss-tab-selected' && message.windowId === panelWindow) {
    void takeSelection();
  }
});
void takeSelection();
chrome.tabs.onActivated.addListener(info => {
  if (session && info.windowId === session.tab.windowId && info.tabId !== session.tab.id) stop();
});
chrome.tabs.onRemoved.addListener(id => { if (session?.tab.id === id) stop(); });
chrome.tabs.onDetached.addListener(id => { if (session?.tab.id === id) stop(); });
chrome.tabs.onUpdated.addListener((id, change, tab) => {
  if (session?.tab.id !== id) return;
  if ((change.url && new URL(change.url).origin !== session.origin) ||
      (change.status === 'complete' && (!tab.url || new URL(tab.url).origin !== session.origin))) stop();
});
window.addEventListener('pagehide', () => stop());
