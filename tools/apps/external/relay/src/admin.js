const element = id => document.getElementById(id)
let token = '', paused, busy = false
element('origin').textContent = `${location.host} · 每 10 秒更新`

// Keep the credential in memory and serialize updates with polling.
async function sync(change = false) {
  if (busy) return
  busy = element('submit').disabled = element('refresh').disabled = true
  element('toggle').disabled = true
  const credential = element('login').hidden ? token : element('key').value
  try {
    const response = await fetch(change ? `/admin/paused/${!paused}` : '/admin/status', {
      method: change ? 'PUT' : 'GET', headers: { Authorization: `Bearer ${credential}` },
      redirect: 'error', cache: 'no-store', signal: AbortSignal.timeout(8000),
    })
    if (response.status === 401) {
      element('login').hidden = false
      element('dashboard').hidden = true
      token = element('key').value = ''
      element('key').focus()
      throw new Error('管理密钥无效，请重新输入。')
    }
    if (!response.ok) throw new Error(`HTTP ${response.status}`)
    const data = await response.json()
    token = credential
    element('key').value = ''
    element('login').hidden = element('error').hidden = true
    element('dashboard').hidden = false
    for (const field of ['receivers', 'groups', 'sockets', 'pending']) element(field).textContent = data[field]
    for (const [field, limit] of [['groups', 'groupLimit'], ['sockets', 'socketLimit']]) {
      element(limit).textContent = `/ ${data[limit]}`
      const meter = element(limit).nextElementSibling
      meter.max = data[limit]
      meter.value = data[field]
    }
    paused = data.paused
    element('updated').textContent = `更新于 ${new Date().toLocaleTimeString('zh-CN', { hour12: false })}`
    element('state').className = `status ${paused ? 'amber' : 'green'}`
    element('state').textContent = paused ? '接入已暂停' : '开放接入'
    element('toggle').textContent = paused ? '恢复接入' : '暂停接入'
    element('toggle').disabled = false
  } catch (error) {
    element('state').className = 'status gray'
    element('state').textContent = '状态未更新'
    element('error').textContent = `请求失败：${error.message}`
    element('error').hidden = false
  } finally { busy = element('submit').disabled = element('refresh').disabled = false }
}

document.querySelector('form').onsubmit = event => { event.preventDefault(); sync() }
element('refresh').onclick = () => sync()
element('toggle').onclick = () => { if (confirm(`确认${element('toggle').textContent}？`)) sync(true) }
element('logout').onclick = () => location.reload()
if (!window.isSecureContext) {
  element('submit').disabled = element('key').disabled = true
  element('error').textContent = '请通过 HTTPS 或本机 localhost 访问中继管理。'
  element('error').hidden = false
}
setInterval(() => { if (token && !document.hidden) sync() }, 10000)
